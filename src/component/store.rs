// SPDX-License-Identifier: GPL-3.0-only
//! OCR 组件版本目录与原子切换。

use std::path::PathBuf;

use sha2::{Digest, Sha256};

use super::archive::{ArchiveLimits, extract_zip};
use super::error::ComponentError;
use super::manifest::{ComponentManifest, valid_segment};

pub struct ComponentStore {
    root: PathBuf,
}

impl ComponentStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub(crate) fn root_dir(&self) -> &std::path::Path {
        &self.root
    }

    /// 读取 `current` 指针指向的合法版本名；指针缺失、为空或含非法路径字符时返回 `None`。
    pub fn current_version(&self) -> Option<String> {
        let raw = std::fs::read_to_string(self.root.join("current")).ok()?;
        let version = raw.trim();
        valid_segment(version).then(|| version.to_string())
    }

    pub fn current_dir(&self) -> PathBuf {
        match self.current_version() {
            Some(version) => self.root.join(version),
            None => self.root.join("current"),
        }
    }

    pub fn install_zip(&self, manifest: &ComponentManifest, package: &[u8]) -> Result<PathBuf, ComponentError> {
        self.install_zip_with_key(manifest, package, super::manifest::OCR_COMPONENT_PUBKEY_HEX)
    }

    pub fn install_downloaded(
        &self,
        manifest: &ComponentManifest,
        package_path: impl AsRef<std::path::Path>,
        public_key_hex: &str,
    ) -> Result<PathBuf, ComponentError> {
        let package_path = package_path.as_ref();
        let package = std::fs::read(package_path)?;
        let installed = self.install_zip_with_key(manifest, &package, public_key_hex);
        let _ = std::fs::remove_file(package_path);
        installed
    }

    pub fn install_zip_with_key(
        &self,
        manifest: &ComponentManifest,
        package: &[u8],
        public_key_hex: &str,
    ) -> Result<PathBuf, ComponentError> {
        manifest.verify_and_validate_with(public_key_hex)?;
        let digest = Sha256::digest(package);
        if hex(&digest) != manifest.package_sha256.to_ascii_lowercase() {
            return Err(ComponentError::HashMismatch);
        }
        std::fs::create_dir_all(&self.root)?;
        let staging = self.root.join(format!(".staging-{}", std::process::id()));
        let version_dir = self.root.join(&manifest.version);
        let current = self.root.join("current");
        let _ = std::fs::remove_dir_all(&staging);
        if version_dir.exists() && !version_dir.is_dir() {
            // 目标路径被普通文件占用：不动旧版本，也不留下暂存目录。
            return Err(ComponentError::InvalidManifest("组件版本目录已存在".into()));
        }
        if current.exists() && std::fs::metadata(&current)?.permissions().readonly() {
            return Err(
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "current pointer is read-only").into(),
            );
        }
        std::fs::create_dir_all(&staging)?;
        if let Err(error) = extract_zip(std::io::Cursor::new(package), &staging, ArchiveLimits::default()) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        // 清单随版本目录一起原子落盘，重启后仍可展示许可证信息（CMP-01）。
        let manifest_bytes =
            serde_json::to_vec(manifest).map_err(|_| ComponentError::InvalidManifest("清单无法序列化".into()))?;
        if let Err(error) = std::fs::write(staging.join("manifest.json"), manifest_bytes) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error.into());
        }
        // 同版本目录已存在（例如损坏后的修复安装）：先移到备份，失败可完整恢复。
        let mut backup: Option<PathBuf> = None;
        if version_dir.exists() {
            let old = self.root.join(format!(".backup-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&old);
            if let Err(error) = std::fs::rename(&version_dir, &old) {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(error.into());
            }
            backup = Some(old);
        }
        if let Err(error) = std::fs::rename(&staging, &version_dir) {
            let _ = std::fs::remove_dir_all(&staging);
            if let Some(old) = &backup {
                let _ = std::fs::rename(old, &version_dir);
            }
            return Err(error.into());
        }
        let previous_path = self.root.join("previous");
        let previous_before = std::fs::read_to_string(&previous_path).ok();
        let current_before = std::fs::read_to_string(&current).ok();
        let committed = (|| -> Result<(), ComponentError> {
            if let Some(previous) = current_before
                .as_deref()
                .map(str::trim)
                .filter(|previous| !previous.is_empty() && *previous != manifest.version)
            {
                write_pointer_atomically(&previous_path, previous)?;
            }
            let next = self.root.join("current.next");
            let _ = std::fs::remove_file(&next);
            std::fs::write(&next, manifest.version.as_bytes())?;
            if let Err(error) = std::fs::rename(&next, &current) {
                let _ = std::fs::remove_file(&next);
                return Err(error.into());
            }
            Ok(())
        })();
        if let Err(error) = committed {
            let _ = std::fs::remove_file(self.root.join("current.next"));
            restore_previous(&previous_path, previous_before.as_deref());
            let _ = std::fs::remove_dir_all(&version_dir);
            if let Some(old) = &backup {
                let _ = std::fs::rename(old, &version_dir);
            }
            return Err(error);
        }
        if let Some(old) = backup {
            let _ = std::fs::remove_dir_all(old);
        }
        Ok(version_dir)
    }

    pub fn rollback(&self) -> Result<PathBuf, ComponentError> {
        let previous = std::fs::read_to_string(self.root.join("previous"))
            .map_err(|_| ComponentError::InvalidManifest("没有可回滚的组件版本".into()))?;
        let previous = previous.trim().to_string();
        let target = if valid_segment(&previous) {
            self.root.join(&previous)
        } else {
            return Err(ComponentError::InvalidManifest("没有可回滚的组件版本".into()));
        };
        if !target.is_dir() {
            return Err(ComponentError::InvalidManifest("没有可回滚的组件版本".into()));
        }
        let current = self.root.join("current");
        let previous_path = self.root.join("previous");
        let old = std::fs::read_to_string(&current).unwrap_or_default().trim().to_string();
        let previous_before = std::fs::read_to_string(&previous_path).ok();
        write_pointer_atomically(&previous_path, &old)?;
        if let Err(error) = write_pointer_atomically(&current, &previous) {
            restore_previous(&previous_path, previous_before.as_deref());
            return Err(error.into());
        }
        Ok(target)
    }

    pub fn uninstall(&self) -> Result<(), ComponentError> {
        if self.root.exists() {
            std::fs::remove_dir_all(&self.root)?;
        }
        Ok(())
    }
}

fn restore_previous(path: &std::path::Path, before: Option<&str>) {
    match before {
        Some(value) => {
            let _ = std::fs::write(path, value);
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn write_pointer_atomically(path: &std::path::Path, value: &str) -> Result<(), std::io::Error> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, value)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hash_helper_is_lowercase() {
        assert_eq!(hex(&[0, 0xab, 0xff]), "00abff");
    }

    #[test]
    fn rollback_requires_previous_version_directory() {
        let root = std::env::temp_dir().join(format!("airsnip-rollback-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("previous"), "missing").unwrap();
        let error = ComponentStore::new(&root).rollback().expect_err("缺失版本不能回滚");
        assert!(matches!(error, ComponentError::InvalidManifest(_)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn current_version_rejects_path_like_pointer() {
        let root = std::env::temp_dir().join(format!("airsnip-pointer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("current"), "../escape").unwrap();
        assert!(ComponentStore::new(&root).current_version().is_none());
        let _ = std::fs::remove_dir_all(root);
    }
}
