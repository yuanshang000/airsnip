// SPDX-License-Identifier: GPL-3.0-only
//! OCR 组件生命周期管理（ADR 0070 / CMP-01..CMP-09）。
//!
//! 本层只做本地状态读取与用户显式操作：打开设置或启动不联网、不加载 DLL；
//! OCR 请求进行中禁止组件变更；任何失败保持旧版本与 `current` 指针可用。

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, atomic::AtomicUsize};

use super::{ComponentError, ComponentManifest, ComponentStore, DownloadToken, ModelEntry};
use crate::ocr::OcrConfig;

/// 活动组件状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComponentStatus {
    NotInstalled,
    Installed { version: String },
    Damaged,
}

/// 许可证信息（来自活动组件清单）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentLicenseInfo {
    pub version: String,
    pub engine: String,
    pub models: Vec<ModelEntry>,
    /// 落盘清单的签名是否通过内置公钥验证。
    pub signature_valid: bool,
}

/// 组件清单与安装包的显式网络来源；测试注入假实现以验证不自动联网、取消与失败清理。
pub trait ComponentTransport: Send + Sync {
    fn fetch_manifest(&self, url: &str) -> Result<Vec<u8>, ComponentError>;
    fn download_package(
        &self,
        url: &str,
        token: &DownloadToken,
        on_progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<Vec<u8>, ComponentError>;
}

/// OCR 组件管理器。
pub struct ComponentManager {
    store: ComponentStore,
    busy: Arc<AtomicBool>,
    transport: Option<Arc<dyn ComponentTransport>>,
    network_requests: Arc<AtomicUsize>,
    release_hook: Option<Arc<dyn Fn() + Send + Sync>>,
    active_manifest: Mutex<Option<ComponentManifest>>,
}

impl ComponentManager {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            store: ComponentStore::new(root),
            busy: Arc::new(AtomicBool::new(false)),
            transport: None,
            network_requests: Arc::new(AtomicUsize::new(0)),
            release_hook: None,
            active_manifest: Mutex::new(None),
        }
    }

    /// 使用外部共享的 OCR 忙标志（由 OCR 服务在任务排队/执行期间置位）。
    pub fn with_busy_flag(root: impl Into<PathBuf>, busy: Arc<AtomicBool>) -> Self {
        let mut manager = Self::new(root);
        manager.busy = busy;
        manager
    }

    /// 注入网络来源；构造本身不发起任何请求。
    pub fn with_transport(root: impl Into<PathBuf>, transport: Arc<dyn ComponentTransport>) -> Self {
        let mut manager = Self::new(root);
        manager.transport = Some(transport);
        manager
    }

    /// 为现有管理器注入共享网络来源（不重置忙标志）。
    pub fn with_shared_transport(mut self, transport: Arc<dyn ComponentTransport>) -> Self {
        self.transport = Some(transport);
        self
    }

    /// 注入切换活动版本前释放空闲 OCR 引擎的回调。
    pub fn with_release_hook(mut self, hook: Arc<dyn Fn() + Send + Sync>) -> Self {
        self.release_hook = Some(hook);
        self
    }

    pub fn set_busy(&self, busy: bool) {
        self.busy.store(busy, Ordering::Release);
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    fn required_files_present(current: &std::path::Path) -> bool {
        ["rapidocrlite.dll", "det.onnx", "rec.onnx", "dict.txt"]
            .iter()
            .all(|f| current.join(f).is_file())
            || [
                "bin/rapidocrlite.dll",
                "models/det.onnx",
                "models/rec.onnx",
                "models/dict.txt",
            ]
            .iter()
            .all(|f| current.join(f).is_file())
    }

    /// 读取本地组件状态；不联网、不加载 DLL。
    pub fn status(&self) -> ComponentStatus {
        let pointer = self.store.root_dir().join("current");
        if !pointer.exists() {
            return ComponentStatus::NotInstalled;
        }
        let Some(version) = self.store.current_version() else {
            return ComponentStatus::Damaged;
        };
        let current = self.store.root_dir().join(&version);
        if current.is_dir() && Self::required_files_present(&current) {
            ComponentStatus::Installed { version }
        } else {
            ComponentStatus::Damaged
        }
    }

    /// 读取活动组件许可证信息；优先使用已落盘清单，重启/重新打开设置后仍可见。
    pub fn license_info(&self) -> Option<ComponentLicenseInfo> {
        let ComponentStatus::Installed { version } = self.status() else {
            return None;
        };
        let manifest = self
            .active_manifest
            .lock()
            .ok()
            .and_then(|active| active.clone())
            .filter(|manifest| manifest.version == version)
            .or_else(|| {
                let path = self.store.root_dir().join(&version).join("manifest.json");
                let bytes = std::fs::read(path).ok()?;
                serde_json::from_slice::<ComponentManifest>(&bytes).ok()
            })?;
        let signature_valid = manifest.verify_with(super::manifest::OCR_COMPONENT_PUBKEY_HEX).is_ok();
        Some(ComponentLicenseInfo {
            version: manifest.version,
            engine: manifest.engine,
            models: manifest.models,
            signature_valid,
        })
    }

    /// 下一次 OCR 使用的动态路径（指向当前活动版本）；组件缺失或缺文件时返回 `None`。
    pub fn ocr_config(&self) -> Option<OcrConfig> {
        if !matches!(self.status(), ComponentStatus::Installed { .. }) {
            return None;
        }
        let root = self.store.current_dir();
        let pick = |a: &str, b: &str| {
            if root.join(a).is_file() {
                root.join(a)
            } else {
                root.join(b)
            }
        };
        Some(OcrConfig {
            dll_path: pick("rapidocrlite.dll", "bin/rapidocrlite.dll"),
            det_model: pick("det.onnx", "models/det.onnx"),
            rec_model: pick("rec.onnx", "models/rec.onnx"),
            dictionary: pick("dict.txt", "models/dict.txt"),
        })
    }

    /// 是否存在可回滚的上一版本（仅读本地指针与目录，不联网）。
    pub fn rollback_available(&self) -> bool {
        let Ok(previous) = std::fs::read_to_string(self.store.root_dir().join("previous")) else {
            return false;
        };
        let previous = previous.trim();
        super::manifest::valid_segment(previous) && self.store.root_dir().join(previous).is_dir()
    }

    /// 已发起的网络请求次数（用于回归「打开设置页不自动联网」）。
    pub fn network_requests(&self) -> usize {
        self.network_requests.load(Ordering::Acquire)
    }

    /// 用户点击「检查更新」：后台获取并验证清单。
    pub fn check_updates(
        &self,
        manifest_url: &str,
        public_key_hex: &str,
    ) -> Result<Option<ComponentManifest>, ComponentError> {
        if self.is_busy() {
            return Err(ComponentError::Busy);
        }
        if !manifest_url.starts_with("https://") {
            return Err(ComponentError::InvalidManifest("清单地址必须使用 HTTPS".into()));
        }
        let transport = self
            .transport
            .as_ref()
            .ok_or_else(|| ComponentError::Download("component transport unavailable".into()))?;
        self.network_requests.fetch_add(1, Ordering::AcqRel);
        let bytes = transport.fetch_manifest(manifest_url)?;
        let manifest: ComponentManifest =
            serde_json::from_slice(&bytes).map_err(|_| ComponentError::InvalidManifest("清单 JSON 无效".into()))?;
        manifest.verify_and_validate_with(public_key_hex)?;
        Ok(Some(manifest))
    }

    /// 用已下载的安装包安装；验签、哈希、安全解压、原子切换任一失败均保留旧版本。
    pub fn install(
        &self,
        manifest: &ComponentManifest,
        package: &[u8],
        public_key_hex: &str,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<PathBuf, ComponentError> {
        if self.is_busy() {
            return Err(ComponentError::Busy);
        }
        manifest.verify_and_validate_with(public_key_hex)?;
        progress(package.len(), Some(package.len()));
        if self.store.root_dir().join("current").is_file() {
            if let Some(hook) = &self.release_hook {
                hook()
            }
        }
        let dir = self.store.install_zip_with_key(manifest, package, public_key_hex)?;
        *self.active_manifest.lock().unwrap() = Some(manifest.clone());
        Ok(dir)
    }

    /// 用户点击「下载并安装 / 更新」：后台 HTTPS 下载 → 校验 → 安装。
    pub fn download_and_install(
        &self,
        manifest: &ComponentManifest,
        public_key_hex: &str,
        token: &DownloadToken,
        progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<PathBuf, ComponentError> {
        if self.is_busy() {
            return Err(ComponentError::Busy);
        }
        manifest.verify_and_validate_with(public_key_hex)?;
        let transport = self
            .transport
            .as_ref()
            .ok_or_else(|| ComponentError::Download("component transport unavailable".into()))?;
        self.network_requests.fetch_add(1, Ordering::AcqRel);
        let package = transport.download_package(&manifest.package_url, token, progress)?;
        self.install(manifest, &package, public_key_hex, progress)
    }

    /// 回滚到上一版本并保留当前版本为上一版本。
    pub fn rollback(&self) -> Result<PathBuf, ComponentError> {
        if self.is_busy() {
            return Err(ComponentError::Busy);
        }
        if let Some(hook) = &self.release_hook {
            hook()
        }
        self.store.rollback()
    }

    /// 用户确认卸载：删除组件目录并返回未安装状态。
    pub fn uninstall(&self) -> Result<(), ComponentError> {
        if self.is_busy() {
            return Err(ComponentError::Busy);
        }
        self.store.uninstall()?;
        *self.active_manifest.lock().unwrap() = None;
        Ok(())
    }

    /// 带确认的卸载入口：`confirmed == false` 时不改动任何文件。
    pub fn uninstall_with_confirm(&self, confirmed: bool) -> Result<bool, ComponentError> {
        if !confirmed {
            return Ok(false);
        }
        self.uninstall()?;
        Ok(true)
    }
}
