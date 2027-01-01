// SPDX-License-Identifier: GPL-3.0-only
//! 文本提交（ADR 0080）：识别开始前记录外部输入上下文，提交时重新校验，
//! 用 `SendInput` Unicode 在当前光标处输入；绝不输入到 AirSnip 自身，也不输入到内嵌 WebView 宿主，
//! 不动剪贴板、不抢焦点。上下文失效时由调用方回退到原生结果窗或剪贴板。

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId};

/// 发送一个按键事件（Unicode 字符或虚拟键）。返回是否全部被系统接受。
fn send(inputs: &[INPUT]) -> bool {
    if inputs.is_empty() {
        return true;
    }
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

fn key_unicode(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: KEYBD_EVENT_FLAGS(flags.0),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn key_vk(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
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
    }
}

/// 当前前台窗口所属进程的焦点控件（尽力获取；拿不到退回前台根窗口）。
fn current_focus(root: HWND) -> HWND {
    unsafe {
        let tid_fg = GetWindowThreadProcessId(root, None);
        let tid_cur = GetCurrentThreadId();
        if tid_fg == 0 || tid_fg == tid_cur {
            return root;
        }
        if !AttachThreadInput(tid_cur, tid_fg, true).as_bool() {
            return root;
        }
        let focus = windows::Win32::UI::Input::KeyboardAndMouse::GetFocus();
        let _ = AttachThreadInput(tid_cur, tid_fg, false);
        if focus.0.is_null() { root } else { focus }
    }
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// 识别前记录的目标输入上下文。
#[derive(Clone, Debug)]
pub struct InputTarget {
    pub root: isize,
    pub focus: isize,
    pub pid: u32,
    pub class: String,
}

/// 类名是否属于 AirSnip 自身窗口 / 内嵌 WebView 宿主（绝不允许输入进去）。
pub fn is_own_class(class: &str) -> bool {
    let c = class.to_ascii_lowercase();
    c.starts_with("airsnip.") || c.contains("webview")
}

/// 是否存在可用的外部输入焦点；若前台是 AirSnip 自身或内嵌 WebView 页面返回 None。
pub fn capture_target() -> Option<InputTarget> {
    unsafe {
        let root = GetForegroundWindow();
        if root.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let class = class_name(root);
        if is_own_class(&class) {
            return None;
        }
        let focus = current_focus(root);
        let focus_class = class_name(focus);
        if is_own_class(&focus_class) {
            return None;
        }
        Some(InputTarget {
            root: root.0 as isize,
            focus: focus.0 as isize,
            pid,
            class,
        })
    }
}

/// 提交前重新确认：目标窗口仍存在、同进程且仍是前台，焦点控件未被换走。
pub fn target_still_valid(t: &InputTarget) -> bool {
    unsafe {
        let root = GetForegroundWindow();
        if root.0.is_null() || root.0 as isize != t.root {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, Some(&mut pid));
        if pid != t.pid || pid == GetCurrentProcessId() {
            return false;
        }
        if class_name(root) != t.class || is_own_class(&t.class) {
            return false;
        }
        let focus = current_focus(root);
        focus.0 as isize == t.focus || (t.focus == t.root && focus.0.is_null())
    }
}

/// 把文本按光标位置输入当前焦点（Unicode 字符；换行转为回车键）。
pub fn type_text(text: &str) -> bool {
    let mut batch: Vec<INPUT> = Vec::with_capacity(64);
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        if ch == '\n' {
            if !batch.is_empty() {
                if !send(&batch) {
                    return false;
                }
                batch.clear();
            }
            let keys = [key_vk(VK_RETURN, false), key_vk(VK_RETURN, true)];
            if !send(&keys) {
                return false;
            }
            continue;
        }
        let mut units = [0u16; 2];
        for unit in ch.encode_utf16(&mut units).iter().copied() {
            batch.push(key_unicode(unit, false));
            batch.push(key_unicode(unit, true));
        }
        if batch.len() >= 64 {
            if !send(&batch) {
                return false;
            }
            batch.clear();
        }
    }
    send(&batch)
}

/// 结果文本的剪贴板回退（无焦点且未开启悬浮窗时使用）。
pub fn copy_fallback(text: &str) -> bool {
    crate::output::copy_text_to_clipboard(text).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_and_webview_classes_are_rejected() {
        assert!(is_own_class("airsnip.hidden"));
        assert!(is_own_class("airsnip.speech.host"));
        assert!(is_own_class("WebView2"));
        assert!(is_own_class("airsnip.speech.result"));
        assert!(!is_own_class("Chrome_WidgetWin_1"), "浏览器自身的网页输入应允许");
        assert!(!is_own_class("Notepad"));
        assert!(!is_own_class("Edit"));
    }

    #[test]
    fn unicode_key_events_are_well_formed() {
        let down = key_unicode(0x4F60, false);
        assert_eq!(down.r#type, INPUT_KEYBOARD);
        let up = key_unicode(0x4F60, true);
        unsafe {
            assert_eq!(down.Anonymous.ki.wScan, 0x4F60);
            assert_eq!(down.Anonymous.ki.dwFlags.0, KEYEVENTF_UNICODE.0);
            assert_eq!(up.Anonymous.ki.dwFlags.0, (KEYEVENTF_UNICODE | KEYEVENTF_KEYUP).0);
        }
    }

    #[test]
    fn empty_batch_is_trivially_sent() {
        assert!(send(&[]));
        assert!(type_text(""));
    }
}
