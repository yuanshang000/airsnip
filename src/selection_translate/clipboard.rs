// SPDX-License-Identifier: GPL-3.0-only
//! 可选的剪贴板兼容模式（默认关闭，ADR 0074）。
//!
//! 仅在用户显式开启、UIA 取不到选区时使用：先检查剪贴板只含文本格式（含非文本格式直接放弃，
//! 避免破坏用户数据），发送 Ctrl+C 并等待剪贴板序列号变化，读取选中文本后恢复原剪贴板文本。
//! 全程不记录剪贴板内容，失败静默返回 `None`。

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_C,
    VK_CONTROL,
};

const CF_TEXT: u32 = 1;
const CF_OEMTEXT: u32 = 7;
const CF_UNICODETEXT: u32 = 13;
const CF_LOCALE: u32 = 16;

fn allowed_format(fmt: u32) -> bool {
    matches!(fmt, CF_TEXT | CF_OEMTEXT | CF_UNICODETEXT | CF_LOCALE)
}

/// 读取剪贴板 Unicode 文本；`None` 表示无文本或读取失败。
fn read_text() -> Option<String> {
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let bytes = GlobalSize(hglobal);
            let len = bytes / 2;
            let mut out = Vec::new();
            for i in 0..len {
                let ch = *ptr.add(i);
                if ch == 0 {
                    break;
                }
                out.push(ch);
            }
            let _ = GlobalUnlock(hglobal);
            Some(String::from_utf16_lossy(&out))
        })();
        let _ = CloseClipboard();
        result
    }
}

/// 剪贴板是否只含文本类格式（没有图片 / 文件 / 自定义格式，避免覆盖丢失）。
fn only_text_formats() -> bool {
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let mut fmt = 0u32;
        let mut ok = true;
        loop {
            fmt = EnumClipboardFormats(fmt);
            if fmt == 0 {
                break;
            }
            if !allowed_format(fmt) {
                ok = false;
                break;
            }
        }
        let _ = CloseClipboard();
        ok
    }
}

/// 写回文本（或清空）；失败忽略。
fn write_text(text: Option<&str>) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Some(s) = text {
            let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
            let bytes = wide.len() * 2;
            if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
                let ptr = GlobalLock(h) as *mut u16;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                    let _ = GlobalUnlock(h);
                    let _ = SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h.0)));
                }
            }
        }
        let _ = CloseClipboard();
    }
}

fn send_ctrl_c() {
    let mk = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        mk(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
        mk(VK_C, KEYBD_EVENT_FLAGS(0)),
        mk(VK_C, KEYEVENTF_KEYUP),
        mk(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// 尝试模拟复制读取当前选区。会保存 / 恢复剪贴板文本；仅文本格式时执行。
pub fn copy_selection_safely() -> Option<String> {
    if !only_text_formats() {
        return None;
    }
    let old = read_text();
    let seq = unsafe { GetClipboardSequenceNumber() };
    send_ctrl_c();
    let deadline = Instant::now() + Duration::from_millis(400);
    let mut new_text = None;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        let now = unsafe { GetClipboardSequenceNumber() };
        if now != seq {
            new_text = read_text();
            if new_text.is_some() {
                break;
            }
        }
    }
    // 恢复用户原剪贴板（原为空则清空本次模拟复制的文本）。
    if let Some(t) = old.as_deref() {
        write_text(Some(t));
    } else {
        write_text(None);
    }
    new_text.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}
