// SPDX-License-Identifier: GPL-3.0-only
//! 全局低级鼠标 / 键盘钩子与应用切换事件（ADR 0074）。
//!
//! 回调里**只做事件筛选 + `PostMessageW`**：不查 UIA、不读剪贴板、不写文件、不分配大对象、
//! 不获取会阻塞的锁，确保系统级输入延迟不受影响。真正工作在主线程控制器 / 后台 worker。

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{
    EVENT_FOREGROUND, EVENT_KEY_DOWN, EVENT_KEY_UP, EVENT_LBUTTON_DOWN, EVENT_LBUTTON_UP, EVENT_RBUTTON_DOWN,
    WM_SEL_EVENT,
};

static TARGET: AtomicIsize = AtomicIsize::new(0);

struct Installed {
    mouse: isize,
    keyboard: isize,
    event: isize,
}

static HOOKS: std::sync::Mutex<Option<Installed>> = std::sync::Mutex::new(None);

fn pack(x: i32, y: i32) -> isize {
    (((y as u32) as usize) << 32 | ((x as u32) as usize)) as isize
}

fn post(event: usize, data: isize) {
    let target = TARGET.load(Ordering::Relaxed);
    if target != 0 {
        let hwnd = HWND(target as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_SEL_EVENT, WPARAM(event), LPARAM(data));
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let event = match wparam.0 as u32 {
            WM_LBUTTONDOWN => EVENT_LBUTTON_DOWN,
            WM_LBUTTONUP => EVENT_LBUTTON_UP,
            WM_RBUTTONDOWN => EVENT_RBUTTON_DOWN,
            _ => 0,
        };
        if event != 0 {
            let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
            post(event, pack(info.pt.x, info.pt.y));
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        if msg == WM_KEYDOWN || msg == WM_KEYUP {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let vk = info.vkCode;
            let nav = vk == 0x25 || vk == 0x26 || vk == 0x27 || vk == 0x28 // arrows
                || vk == 0x24 || vk == 0x23 || vk == 0x21 || vk == 0x22; // Home/End/PgUp/PgDn
            let wanted = vk == 0x1B || nav || vk == 0x41; // Esc / 方向族 / A (Ctrl+A)
            if wanted {
                let event = if msg == WM_KEYDOWN {
                    EVENT_KEY_DOWN
                } else {
                    EVENT_KEY_UP
                };
                let mut data = ((vk as usize) << 16) | if msg == WM_KEYUP { 1 } else { 0 };
                if msg == WM_KEYUP && (nav || vk == 0x41) {
                    if unsafe { GetAsyncKeyState(0x10) } < 0 {
                        data |= 0x100; // Shift
                    }
                    if unsafe { GetAsyncKeyState(0x11) } < 0 {
                        data |= 0x200; // Ctrl
                    }
                }
                post(event, data as isize);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn event_proc(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        post(EVENT_FOREGROUND, 0);
    }
}

pub(super) fn install(hinstance: HINSTANCE, main_hwnd: HWND) {
    TARGET.store(main_hwnd.0 as isize, Ordering::Relaxed);
    let Ok(mut guard) = HOOKS.lock() else {
        return;
    };
    if guard.is_some() {
        return;
    }
    unsafe {
        let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), Some(hinstance), 0)
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), Some(hinstance), 0)
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        let event = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        *guard = Some(Installed {
            mouse,
            keyboard,
            event: event.0 as isize,
        });
    }
}

pub(super) fn uninstall() {
    let Ok(mut guard) = HOOKS.lock() else {
        return;
    };
    let Some(hooks) = guard.take() else {
        return;
    };
    unsafe {
        if hooks.mouse != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(hooks.mouse as *mut core::ffi::c_void));
        }
        if hooks.keyboard != 0 {
            let _ = UnhookWindowsHookEx(HHOOK(hooks.keyboard as *mut core::ffi::c_void));
        }
        if hooks.event != 0 {
            let _ = UnhookWinEvent(windows::Win32::UI::Accessibility::HWINEVENTHOOK(
                hooks.event as *mut core::ffi::c_void,
            ));
        }
    }
    TARGET.store(0, Ordering::Relaxed);
}
