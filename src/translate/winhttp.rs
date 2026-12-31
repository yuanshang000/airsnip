// SPDX-License-Identifier: GPL-3.0-only
//! WinHTTP transport for explicit translation requests.
//!
//! 取消/超时由监视线程直接关闭请求句柄，中断阻塞中的 WinHTTP 调用；空闲时不创建线程。

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Networking::WinHttp::*;
use windows::core::{PCWSTR, w};

use super::{HttpMethod, HttpRequest, HttpResponse, HttpTransport, TranslateError, TranslationToken};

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

/// 可被监视线程安全关闭的请求句柄（关闭与正常释放互斥，避免重复 Close）。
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
    fn raw(&self) -> *mut c_void {
        self.raw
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

fn spawn_watcher(cancel: &TranslationToken, shared: Arc<Mutex<Option<usize>>>) -> Watcher {
    let done = Arc::new(AtomicBool::new(false));
    let token = cancel.clone();
    let done_flag = done.clone();
    let join = thread::Builder::new()
        .name("airsnip-http-cancel".into())
        .spawn(move || {
            while !done_flag.load(Ordering::Acquire) {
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

pub struct WinHttpTransport;

impl HttpTransport for WinHttpTransport {
    fn send(&self, request: &HttpRequest, cancel: &TranslationToken) -> Result<HttpResponse, TranslateError> {
        if cancel.is_cancelled() {
            return Err(TranslateError::Cancelled);
        }
        let (host, port, path) = split_https_url(&request.url).ok_or(TranslateError::Network)?;
        let host_w = wide(&host);
        let path_w = wide(&path);
        unsafe {
            let session = Handle(WinHttpOpen(
                w!("airsnip-translation"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ));
            if session.0.is_null() {
                return Err(network_error(cancel));
            }
            set_timeout(session.0, request.timeout);
            let connect = Handle(WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), port, 0));
            if connect.0.is_null() {
                return Err(network_error(cancel));
            }
            let shared = Arc::new(Mutex::new(None));
            let verb = match request.method {
                HttpMethod::Get => w!("GET"),
                HttpMethod::Post => w!("POST"),
            };
            let handle = CancelableHandle::new(
                shared.clone(),
                WinHttpOpenRequest(
                    connect.0,
                    verb,
                    PCWSTR(path_w.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                ),
            );
            if handle.raw().is_null() {
                if let Ok(mut slot) = shared.lock() {
                    *slot = None;
                }
                return Err(network_error(cancel));
            }
            let _watcher = spawn_watcher(cancel, shared);
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
            WinHttpSetOption(Some(handle.raw()), WINHTTP_OPTION_REDIRECT_POLICY, Some(&never))
                .map_err(|_| network_error(cancel))?;
            let headers = encode_headers(&request.headers)?;
            if cancel.is_cancelled() {
                return Err(TranslateError::Cancelled);
            }
            let (body_ptr, body_len) = match request.method {
                HttpMethod::Get => (None, 0),
                HttpMethod::Post => (Some(request.body.as_ptr() as *const c_void), request.body.len() as u32),
            };
            WinHttpSendRequest(handle.raw(), Some(&headers), body_ptr, body_len, body_len, 0)
                .map_err(|_| network_error(cancel))?;
            if cancel.is_cancelled() {
                return Err(TranslateError::Cancelled);
            }
            WinHttpReceiveResponse(handle.raw(), std::ptr::null_mut()).map_err(|_| network_error(cancel))?;
            let status = read_status(handle.raw())?;
            // 3xx 只读取 `Location` 供上层区分 Google 验证页与普通重定向，绝不跟随。
            let location = (300..400)
                .contains(&status)
                .then(|| super::winhttp_location::read_location(handle.raw()))
                .flatten();
            let mut body = Vec::new();
            loop {
                if cancel.is_cancelled() {
                    return Err(TranslateError::Cancelled);
                }
                let mut available = 0u32;
                WinHttpQueryDataAvailable(handle.raw(), &mut available).map_err(|_| network_error(cancel))?;
                if available == 0 {
                    break;
                }
                let remaining = 1_048_576usize.saturating_sub(body.len());
                if available as usize > remaining {
                    return Err(TranslateError::ResponseTooLarge);
                }
                let start = body.len();
                body.resize(start + available as usize, 0);
                let mut read = 0u32;
                WinHttpReadData(
                    handle.raw(),
                    body[start..].as_mut_ptr() as *mut c_void,
                    available,
                    &mut read,
                )
                .map_err(|_| network_error(cancel))?;
                body.truncate(start + read as usize);
            }
            Ok(HttpResponse { status, location, body })
        }
    }
}

fn split_https_url(url: &str) -> Option<(String, u16, String)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty() || authority.contains('@') || authority.contains('#') {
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

fn encode_headers(headers: &[(String, String)]) -> Result<Vec<u16>, TranslateError> {
    let mut raw = String::new();
    if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("accept")) {
        raw.push_str("Accept: application/json\r\n");
    }
    for (name, value) in headers {
        if name.is_empty() || name.contains(['\r', '\n', ':']) || value.contains(['\r', '\n']) {
            return Err(TranslateError::Network);
        }
        raw.push_str(name);
        raw.push_str(": ");
        raw.push_str(value);
        raw.push_str("\r\n");
    }
    Ok(raw.encode_utf16().collect())
}

fn set_timeout(handle: *mut c_void, timeout: Duration) {
    let bytes = (timeout.as_millis().min(i32::MAX as u128) as i32).to_le_bytes();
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

fn read_status(handle: *mut c_void) -> Result<u16, TranslateError> {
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
        .map_err(|_| TranslateError::Network)?;
    }
    u16::try_from(status).map_err(|_| TranslateError::Network)
}

fn network_error(cancel: &TranslationToken) -> TranslateError {
    if cancel.is_cancelled() {
        TranslateError::Cancelled
    } else {
        TranslateError::from_winhttp_code(unsafe { windows::Win32::Foundation::GetLastError().0 })
    }
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
