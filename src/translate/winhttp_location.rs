// SPDX-License-Identifier: GPL-3.0-only
//! 读取 WinHTTP 响应的 `Location` 头（仅用于识别 Google 验证重定向，不跟随）。

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::{WINHTTP_QUERY_LOCATION, WinHttpQueryHeaders};
use windows::core::PCWSTR;

/// 3xx 响应的 `Location`；缺失或异常时返回 `None`。
pub(super) fn read_location(handle: *mut c_void) -> Option<String> {
    let mut len = 0u32;
    unsafe {
        let _ = WinHttpQueryHeaders(
            handle,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            None,
            &mut len,
            std::ptr::null_mut(),
        );
    }
    if len < 2 || len > 8192 {
        return None;
    }
    let mut buffer = vec![0u16; (len as usize).div_ceil(2) + 1];
    let mut written = (buffer.len() * 2) as u32;
    unsafe {
        WinHttpQueryHeaders(
            handle,
            WINHTTP_QUERY_LOCATION,
            PCWSTR::null(),
            Some(buffer.as_mut_ptr() as *mut c_void),
            &mut written,
            std::ptr::null_mut(),
        )
        .ok()?;
    }
    let end = buffer.iter().position(|value| *value == 0).unwrap_or(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..end]);
    (!text.trim().is_empty()).then(|| text.trim().to_string())
}
