// SPDX-License-Identifier: GPL-3.0-only
//! OCR 组件的 HTTPS 流式下载与取消。

use std::io::Write;
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use sha2::{Digest, Sha256};

use super::http_client::{self, MAX_PACKAGE_BYTES, validate_https};
use super::manifest::valid_segment;
use super::{ComponentError, ComponentStore};

#[derive(Clone, Default)]
pub struct DownloadToken(Arc<AtomicBool>);

impl DownloadToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled()
    }
    fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

pub fn download_to_store(
    store: &ComponentStore,
    version: &str,
    url: &str,
    expected_sha256: &str,
    token: &DownloadToken,
    mut on_progress: Option<&mut dyn FnMut(usize, Option<usize>)>,
) -> Result<PathBuf, ComponentError> {
    if !valid_segment(version) {
        return Err(ComponentError::InvalidManifest("组件版本名包含非法路径字符".into()));
    }
    validate_https(url)?;
    let root = store.root_dir();
    std::fs::create_dir_all(&root)?;
    let path = root.join(format!(".download-{version}.zip"));
    let mut file = std::fs::File::create(&path)?;
    let mut hasher = Sha256::new();
    let result = http_client::get_stream(url, MAX_PACKAGE_BYTES, token, &mut |chunk, received, total| {
        file.write_all(chunk)
            .map_err(|e| ComponentError::Download(format!("写入临时文件失败：{e}")))?;
        hasher.update(chunk);
        if let Some(callback) = on_progress.as_deref_mut() {
            callback(received, total);
        }
        Ok(())
    });
    drop(file);
    if let Err(error) = result {
        let _ = std::fs::remove_file(&path);
        return Err(if token.cancelled() {
            ComponentError::Cancelled
        } else {
            error
        });
    }
    let actual = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
        let _ = std::fs::remove_file(&path);
        return Err(ComponentError::HashMismatch);
    }
    Ok(path)
}

/// 可注入数据源的下载：逐块交给校验/进度回调，最后校验 SHA-256 并落盘。
///
/// `fetch` 以 `emit(chunk, received, total)` 推送数据；`emit` 返回 Err 时停止。
pub fn download_with<F>(
    store: &ComponentStore,
    version: &str,
    url: &str,
    expected_sha256: &str,
    token: &DownloadToken,
    on_progress: &mut dyn FnMut(usize, Option<usize>),
    fetch: F,
) -> Result<PathBuf, ComponentError>
where
    F: FnOnce(&mut dyn FnMut(&[u8], usize, Option<usize>) -> Result<(), String>) -> Result<usize, String>,
{
    if !valid_segment(version) {
        return Err(ComponentError::InvalidManifest("组件版本名包含非法路径字符".into()));
    }
    validate_https(url)?;
    std::fs::create_dir_all(store.root_dir())?;
    let path = store.root_dir().join(format!(".download-{version}.zip"));
    let _ = std::fs::remove_file(&path);
    let mut file = std::fs::File::create(&path)?;
    let mut hasher = Sha256::new();
    let mut emit = |chunk: &[u8], received: usize, total: Option<usize>| -> Result<(), String> {
        if token.cancelled() {
            return Err("cancelled".into());
        }
        file.write_all(chunk).map_err(|e| e.to_string())?;
        hasher.update(chunk);
        on_progress(received, total);
        Ok(())
    };
    let result = fetch(&mut emit);
    drop(emit);
    if let Err(error) = result {
        let _ = std::fs::remove_file(&path);
        return Err(if token.cancelled() {
            ComponentError::Cancelled
        } else {
            ComponentError::Download(error)
        });
    }
    if token.cancelled() {
        let _ = std::fs::remove_file(&path);
        return Err(ComponentError::Cancelled);
    }
    let actual = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    if !actual.eq_ignore_ascii_case(expected_sha256.trim()) {
        let _ = std::fs::remove_file(path);
        return Err(ComponentError::HashMismatch);
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_cancels() {
        let token = DownloadToken::default();
        assert!(!token.cancelled());
        token.cancel();
        assert!(token.cancelled());
    }

    #[test]
    fn rejects_path_like_download_version() {
        let store = ComponentStore::new(std::env::temp_dir().join("airsnip-component-test"));
        let token = DownloadToken::default();
        let error = download_to_store(
            &store,
            "../escape",
            "https://example.invalid/package.zip",
            "00",
            &token,
            None,
        )
        .expect_err("路径版本必须在发起网络请求前拒绝");
        assert!(matches!(error, ComponentError::InvalidManifest(_)));
    }

    #[test]
    fn rejects_plain_http_and_injected_url_before_touching_disk() {
        let root = std::env::temp_dir().join(format!("airsnip-download-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let store = ComponentStore::new(&root);
        let error = download_with(
            &store,
            "1.0.0",
            "http://example.invalid/package.zip",
            &"0".repeat(64),
            &DownloadToken::default(),
            &mut |_, _| {},
            |_| Err("must not fetch".into()),
        )
        .expect_err("非 HTTPS 下载必须在发起请求前拒绝");
        assert!(matches!(error, ComponentError::Download(_)));
        assert!(!root.exists());
    }
}
