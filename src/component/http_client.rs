// SPDX-License-Identifier: GPL-3.0-only
//! 组件下载用的受限 HTTPS 客户端（ADR 0070）：仅 HTTPS、允许 HTTPS 重定向（禁止降级到 HTTP）、大小上限、可取消。
//!
//! 空闲时不创建线程；仅在请求期间启动监视线程，取消/超时直接关闭请求句柄。

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

use super::{ComponentError, DownloadToken};

pub const MAX_MANIFEST_BYTES: usize = 1_048_576;
pub const MAX_PACKAGE_BYTES: usize = 512 * 1024 * 1024;

pub fn validate_https(url: &str) -> Result<(), ComponentError> {
    let trimmed = url.trim();
    if !trimmed.to_ascii_lowercase().starts_with("https://") {
        return Err(ComponentError::Download("下载地址必须使用 HTTPS".into()));
    }
    if split_https_url(trimmed).is_none() {
        return Err(ComponentError::Download("下载地址格式非法".into()));
    }
    Ok(())
}

struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct CancelableHandle {
    shared: Arc<Mutex<Option<usize>>>,
    raw: *mut c_void,
}
impl CancelableHandle {
    fn new(shared: Arc<Mutex<Option<usize>>>, raw: *mut c_void) -> Self {
        if !raw.is_null() {
            if let Ok(mut slot) = shared.lock() {
                *slot = Some(raw as usize);
            }
        }
        Self { shared, raw }
    }
}
impl Drop for CancelableHandle {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            if let Ok(mut slot) = self.shared.lock() {
                if slot.take().is_some() {
                    unsafe {
                        let _ = WinHttpCloseHandle(self.raw);
                    }
                }
            }
        }
    }
}

struct Watcher {
    done: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}
impl Drop for Watcher {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn spawn_watcher(token: &DownloadToken, shared: Arc<Mutex<Option<usize>>>) -> Watcher {
    let done = Arc::new(AtomicBool::new(false));
    let token = token.clone();
    let flag = done.clone();
    let join = thread::Builder::new()
        .name("airsnip-component-cancel".into())
        .spawn(move || {
            while !flag.load(Ordering::Acquire) {
                if token.is_cancelled() {
                    if let Ok(mut slot) = shared.lock() {
                        if let Some(raw) = slot.take() {
                            unsafe {
                                let _ = WinHttpCloseHandle(raw as *mut c_void);
                            }
                        }
                    }
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
        })
        .ok();
    Watcher { done, join }
}

/// 流式 GET：每个数据块交给 `on_chunk`，总大小不超过 `max_bytes`；跟随 HTTPS 重定向，禁止降级到 HTTP。
pub fn get_stream(
    url: &str,
    max_bytes: usize,
    token: &DownloadToken,
    on_chunk: &mut dyn FnMut(&[u8], usize, Option<usize>) -> Result<(), ComponentError>,
) -> Result<(), ComponentError> {
    validate_https(url)?;
    if token.is_cancelled() {
        return Err(ComponentError::Cancelled);
    }
    let (host, port, path) = split_https_url(url).ok_or_else(|| ComponentError::Download("下载地址格式非法".into()))?;
    let host_w = wide(&host);
    let path_w = wide(&path);
    unsafe {
        let session = Handle(WinHttpOpen(
            w!("airsnip-component"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(network_error(token));
        }
        set_timeout(session.0);
        let connect = Handle(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0));
        if connect.0.is_null() {
            return Err(network_error(token));
        }
        let shared = Arc::new(Mutex::new(None));
        let handle = CancelableHandle::new(
            shared.clone(),
            WinHttpOpenRequest(
                connect.0,
                w!("GET"),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
        );
        if handle.raw.is_null() {
            if let Ok(mut slot) = shared.lock() {
                *slot = None;
            }
            return Err(network_error(token));
        }
        let _watcher = spawn_watcher(token, shared);
        // GitHub Releases 资产会 302 到 objects.githubusercontent.com；允许 HTTPS 重定向，但禁止降到 HTTP。
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP.to_le_bytes();
        WinHttpSetOption(Some(handle.raw), WINHTTP_OPTION_REDIRECT_POLICY, Some(&policy))
            .map_err(|_| network_error(token))?;
        WinHttpSendRequest(handle.raw, None, None, 0, 0, 0).map_err(|_| network_error(token))?;
        if token.is_cancelled() {
            return Err(ComponentError::Cancelled);
        }
        WinHttpReceiveResponse(handle.raw, std::ptr::null_mut()).map_err(|_| network_error(token))?;
        let status = read_status(handle.raw)?;
        if (300..400).contains(&status) {
            return Err(ComponentError::Download(format!("HTTP {status} 重定向失败")));
        }
        if !(200..300).contains(&status) {
            return Err(ComponentError::Download(format!("HTTP {status}")));
        }
        let total = content_length(handle.raw);
        if let Some(total) = total
            && total > max_bytes
        {
            return Err(ComponentError::Download("组件文件超过大小上限".into()));
        }
        let mut received = 0usize;
        loop {
            if token.is_cancelled() {
                return Err(ComponentError::Cancelled);
            }
            let mut available = 0u32;
            WinHttpQueryDataAvailable(handle.raw, &mut available).map_err(|_| network_error(token))?;
            if available == 0 {
                break;
            }
            let want = (available as usize).min(65_536);
            let mut buffer = vec![0u8; want];
            let mut read = 0u32;
            WinHttpReadData(handle.raw, buffer.as_mut_ptr() as *mut c_void, want as u32, &mut read)
                .map_err(|_| network_error(token))?;
            if read == 0 {
                break;
            }
            buffer.truncate(read as usize);
            received += buffer.len();
            if received > max_bytes {
                return Err(ComponentError::Download("组件文件超过大小上限".into()));
            }
            if token.is_cancelled() {
                return Err(ComponentError::Cancelled);
            }
            on_chunk(&buffer, received, total)?;
        }
        Ok(())
    }
}

fn split_https_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() || authority.contains('@') || authority.contains('#') || authority.contains('\\') {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !host.contains(']') => (host, port.parse().ok()?),
        _ => (authority, INTERNET_DEFAULT_HTTPS_PORT),
    };
    if host.is_empty() || host.chars().any(char::is_whitespace) {
        return None;
    }
    Some((host.to_string(), port, format!("/{}", path.split('#').next()?)))
}

fn read_status(handle: *mut c_void) -> Result<u16, ComponentError> {
    let mut status = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            handle,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|_| ComponentError::Download("读取 HTTP 状态失败".into()))?;
    }
    u16::try_from(status).map_err(|_| ComponentError::Download("HTTP 状态码非法".into()))
}

fn content_length(handle: *mut c_void) -> Option<usize> {
    let mut length = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            handle,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut length as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        )
        .is_ok()
    };
    ok.then_some(length as usize)
}

fn set_timeout(handle: *mut c_void) {
    let bytes = 30_000i32.to_le_bytes();
    unsafe {
        for option in [
            WINHTTP_OPTION_CONNECT_TIMEOUT,
            WINHTTP_OPTION_SEND_TIMEOUT,
            WINHTTP_OPTION_RECEIVE_TIMEOUT,
        ] {
            let _ = WinHttpSetOption(Some(handle), option, Some(&bytes));
        }
    }
}

fn network_error(token: &DownloadToken) -> ComponentError {
    if token.is_cancelled() {
        ComponentError::Cancelled
    } else {
        ComponentError::Download("网络请求失败".into())
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
