// SPDX-License-Identifier: GPL-3.0-only
//! 生产用组件传输实现：仅 HTTPS、允许 HTTPS 重定向、大小上限与取消。

use super::http_client::{self, MAX_MANIFEST_BYTES, MAX_PACKAGE_BYTES};
use super::{ComponentError, ComponentTransport, DownloadToken};

/// 真实网络来源；只在用户显式点击检查更新/下载时被调用。
pub struct WinHttpComponentTransport;

impl ComponentTransport for WinHttpComponentTransport {
    fn fetch_manifest(&self, url: &str) -> Result<Vec<u8>, ComponentError> {
        let token = DownloadToken::default();
        let mut bytes = Vec::new();
        http_client::get_stream(url, MAX_MANIFEST_BYTES, &token, &mut |chunk, _, _| {
            bytes.extend_from_slice(chunk);
            Ok(())
        })?;
        Ok(bytes)
    }

    fn download_package(
        &self,
        url: &str,
        token: &DownloadToken,
        on_progress: &mut dyn FnMut(usize, Option<usize>),
    ) -> Result<Vec<u8>, ComponentError> {
        let mut bytes = Vec::new();
        http_client::get_stream(url, MAX_PACKAGE_BYTES, token, &mut |chunk, received, total| {
            bytes.extend_from_slice(chunk);
            on_progress(received, total);
            Ok(())
        })?;
        Ok(bytes)
    }
}
