// SPDX-License-Identifier: GPL-3.0-only
//! 语音热键监听（ADR 0072）：切换式热键（按一下开始、再按一下停止）。
//! 普通组合键 / 单键走主线程 `RegisterHotKey`（同时做冲突检测）；
//! 纯修饰键（如右 Alt）无法注册为系统热键，由这里的低级键盘钩子事件驱动监听按下，
//! 只观察不吞键、不改输入，空闲时无轮询、无定时器。

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_SPEECH_PRESS: u32 = WM_APP + 61;
const LLKHF_EXTENDED_FLAG: u32 = 0x01;

static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_VK: AtomicU32 = AtomicU32::new(0);
static KEY_DOWN: AtomicBool = AtomicBool::new(false);
static PRESS_PENDING: AtomicBool = AtomicBool::new(false);

/// 宿主窗口过程：接收钩子投递的按下消息。
pub(super) unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_SPEECH_PRESS {
        PRESS_PENDING.store(true, Ordering::Release);
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let target = HOOK_VK.load(Ordering::Relaxed);
        if target != 0 && crate::settings::hotkey::is_modifier_key(target) {
            let ext = (kb.flags.0 & LLKHF_EXTENDED_FLAG) != 0;
            let key = crate::settings::hotkey::normalize_vk(kb.vkCode, kb.scanCode, ext);
            if key == target {
                let msg = wparam.0 as u32;
                let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
                let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
                if down && !KEY_DOWN.swap(true, Ordering::AcqRel) {
                    // 忽略长按自动重复：只在从未按下变为按下时触发一次切换
                    PRESS_PENDING.store(true, Ordering::Release);
                    let h = HOOK_HWND.load(Ordering::Relaxed);
                    if h != 0 {
                        let _ = unsafe {
                            PostMessageW(
                                Some(HWND(h as *mut core::ffi::c_void)),
                                WM_SPEECH_PRESS,
                                WPARAM(0),
                                LPARAM(0),
                            )
                        };
                    }
                } else if up {
                    KEY_DOWN.store(false, Ordering::Release);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// 安装低级键盘钩子并记录热键虚拟键（仅纯修饰键热键需要它驱动）。
pub(super) fn install(hwnd: HWND, hinstance: HINSTANCE, vk: u32) -> Option<HHOOK> {
    HOOK_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    HOOK_VK.store(vk, Ordering::Relaxed);
    KEY_DOWN.store(false, Ordering::Release);
    PRESS_PENDING.store(false, Ordering::Release);
    unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), Some(hinstance), 0)
            .ok()
            .or_else(|| SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0).ok())
    }
}

/// 更新热键虚拟键（设置里改快捷键时）。
pub(super) fn set_vk(vk: u32) {
    HOOK_VK.store(vk, Ordering::Relaxed);
    KEY_DOWN.store(false, Ordering::Release);
    PRESS_PENDING.store(false, Ordering::Release);
}

/// 取走并清除待处理的按下（切换）事件。
pub(super) fn take_press() -> bool {
    PRESS_PENDING.swap(false, Ordering::AcqRel)
}

/// 退出时卸载钩子并清空全局句柄。
pub(super) fn uninstall(_hwnd: HWND, hook: Option<HHOOK>) {
    if let Some(h) = hook {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    HOOK_HWND.store(0, Ordering::Relaxed);
    KEY_DOWN.store(false, Ordering::Release);
    PRESS_PENDING.store(false, Ordering::Release);
}
