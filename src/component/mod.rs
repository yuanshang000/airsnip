// SPDX-License-Identifier: GPL-3.0-only
//! OCR 组件管理基础设施（ADR 0070）：验签、白名单、安全解包与版本切换。

mod archive;
mod download;
mod error;
mod http_client;
mod manager;
mod manifest;
mod store;
mod transport;

pub use archive::{ArchiveLimits, extract_zip};
pub use download::{DownloadToken, download_to_store, download_with};
pub use error::ComponentError;
pub use manager::{ComponentLicenseInfo, ComponentManager, ComponentStatus, ComponentTransport};
pub use manifest::{ComponentManifest, ModelEntry, OCR_COMPONENT_PUBKEY_HEX};
pub use store::ComponentStore;
pub use transport::WinHttpComponentTransport;

use std::sync::OnceLock;

/// 生产环境共享的组件管理器：配置目录 `components\ocr`，共享 OCR 服务忙标志，
/// 切换前释放空闲引擎。构造本身不联网、不创建线程、不加载 DLL。
pub fn production() -> &'static ComponentManager {
    static MANAGER: OnceLock<ComponentManager> = OnceLock::new();
    MANAGER.get_or_init(|| {
        let service = crate::ocr::OcrService::global();
        let root = crate::settings::Config::config_dir().join("components").join("ocr");
        ComponentManager::with_busy_flag(root, service.busy_flag())
            .with_shared_transport(std::sync::Arc::new(WinHttpComponentTransport))
            .with_release_hook(std::sync::Arc::new(|| {
                service.release_idle();
            }))
    })
}
