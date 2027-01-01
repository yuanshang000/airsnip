// SPDX-License-Identifier: GPL-3.0-only
//! 语音热键监听（ADR 0080）：切换式热键（按一下开始、再按一下停止）。
//! 普通组合键 / 单键走主线程 `RegisterHotKey`（同时做冲突检测）；
//! 纯修饰键（如右 Alt）与纯修饰键组合（如 Alt+Shift）无法注册为系统热键，
//! 由这里的低级键盘钩子事件驱动监听按下，只观察不吞键、不改输入，空闲时无轮询、无定时器。

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_SPEECH_PRESS: u32 = WM_APP + 61;
const WM_SPEECH_TRANSLATE_PRESS: u32 = WM_APP + 62;
pub(super) const WM_SPEECH_TRANSLATED: u32 = WM_APP + 63;
const LLKHF_EXTENDED_FLAG: u32 = 0x01;

static HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_VK: AtomicU32 = AtomicU32::new(0);
static TRANSLATE_VK: AtomicU32 = AtomicU32::new(0);
static TRANSLATE_MODS: AtomicU32 = AtomicU32::new(0);
/// 当前按住的修饰键（按具体左右键记录，见 `modifier_slot`）。
static HELD_MODS: AtomicU32 = AtomicU32::new(0);
/// 本次按键手势是否已触发过热键、是否混入过普通按键（区分单按右 Alt 与右 Alt+右 Shift）。
static GESTURE_USED: AtomicBool = AtomicBool::new(false);
static GESTURE_DIRTY: AtomicBool = AtomicBool::new(false);
static PRESS_PENDING: AtomicBool = AtomicBool::new(false);
static TRANSLATE_PENDING: AtomicBool = AtomicBool::new(false);

/// 宿主窗口过程：接收钩子投递的按下消息。
pub(super) unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_SPEECH_PRESS {
        PRESS_PENDING.store(true, Ordering::Release);
        return LRESULT(0);
    }
    if msg == WM_SPEECH_TRANSLATE_PRESS {
        TRANSLATE_PENDING.store(true, Ordering::Release);
        return LRESULT(0);
    }
    if msg == WM_SPEECH_TRANSLATED || msg == crate::speech::session::worker::WM_SPEECH_EVENT {
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// 具体修饰键占用的 bit 下标（左 Shift / 右 Shift / 左 Ctrl / 右 Ctrl / 左 Alt / 右 Alt / 左 Win / 右 Win）。
fn modifier_slot(vk: u32) -> Option<u32> {
    match vk {
        0xA0 => Some(0),
        0xA1 => Some(1),
        0xA2 => Some(2),
        0xA3 => Some(3),
        0xA4 => Some(4),
        0xA5 => Some(5),
        0x5B => Some(6),
        0x5C => Some(7),
        _ => None,
    }
}

/// 松开时判断本次按住的修饰键集合 `combo` 是否正好是配置的纯修饰键组合。
/// 左右严格区分（右 Alt+右 Shift 触发，左 Alt+左 Shift 不触发）；兼容旧的通用修饰位。
fn chord_matches(base_vk: u32, mods: u32, combo: u32) -> bool {
    use crate::settings::hotkey::*;
    let Some(base_slot) = modifier_slot(base_vk) else {
        return false;
    };
    let base_bit = 1u32 << base_slot;
    if combo & base_bit == 0 {
        return false;
    }
    let mut remaining = combo & !base_bit;
    let sides = [
        (MOD_LSHIFT_BIT, 0),
        (MOD_RSHIFT_BIT, 1),
        (MOD_LCTRL_BIT, 2),
        (MOD_RCTRL_BIT, 3),
        (MOD_LALT_BIT, 4),
        (MOD_RALT_BIT, 5),
        (MOD_LWIN_BIT, 6),
        (MOD_RWIN_BIT, 7),
    ];
    for (bit, slot) in sides {
        if mods & bit != 0 {
            let b = 1u32 << slot;
            if remaining & b == 0 {
                return false;
            }
            remaining &= !b;
        }
    }
    let generics = [
        (MOD_SHIFT_BIT, (1u32 << 0) | (1u32 << 1)),
        (MOD_CTRL_BIT, (1u32 << 2) | (1u32 << 3)),
        (MOD_ALT_BIT, (1u32 << 4) | (1u32 << 5)),
        (MOD_WIN_BIT, (1u32 << 6) | (1u32 << 7)),
    ];
    for (bit, group) in generics {
        if mods & bit != 0 {
            if remaining & group == 0 {
                return false;
            }
            remaining &= !group;
        }
    }
    remaining == 0
}

/// 单按纯修饰键（如右 Alt）：本次手势必须只按了这一个具体键。
fn speech_matches(speech_vk: u32, combo: u32) -> bool {
    modifier_slot(speech_vk).is_some_and(|slot| combo == 1u32 << slot)
}

fn trigger_speech() {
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
}

fn trigger_translate() {
    TRANSLATE_PENDING.store(true, Ordering::Release);
    let h = HOOK_HWND.load(Ordering::Relaxed);
    if h != 0 {
        let _ = unsafe {
            PostMessageW(
                Some(HWND(h as *mut core::ffi::c_void)),
                WM_SPEECH_TRANSLATE_PRESS,
                WPARAM(0),
                LPARAM(0),
            )
        };
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let ext = (kb.flags.0 & LLKHF_EXTENDED_FLAG) != 0;
        let key = crate::settings::hotkey::normalize_vk(kb.vkCode, kb.scanCode, ext);
        let msg = wparam.0 as u32;
        let down = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(msg, WM_KEYUP | WM_SYSKEYUP);
        let held = HELD_MODS.load(Ordering::Acquire);
        if let Some(slot) = modifier_slot(key) {
            let bit = 1u32 << slot;
            if down {
                // 从没有修饰键到按下第一个修饰键：开始一次新的按键手势（长按重复不重置）
                if held == 0 {
                    GESTURE_USED.store(false, Ordering::Release);
                    GESTURE_DIRTY.store(false, Ordering::Release);
                }
                HELD_MODS.store(held | bit, Ordering::Release);
            } else if up {
                // 松开时按当前修饰键集合判定：单按右 Alt = 语音输入，
                // 右 Alt+右 Shift = 语音翻译；左 Alt+左 Shift 不匹配。
                HELD_MODS.store(held & !bit, Ordering::Release);
                if !GESTURE_USED.load(Ordering::Acquire) && !GESTURE_DIRTY.load(Ordering::Acquire) {
                    let translate = TRANSLATE_VK.load(Ordering::Relaxed);
                    let translate_mods = TRANSLATE_MODS.load(Ordering::Relaxed);
                    if translate != 0
                        && crate::settings::hotkey::is_modifier_key(translate)
                        && chord_matches(translate, translate_mods, held)
                    {
                        GESTURE_USED.store(true, Ordering::Release);
                        trigger_translate();
                    } else {
                        let speech = HOOK_VK.load(Ordering::Relaxed);
                        if speech != 0
                            && crate::settings::hotkey::is_modifier_key(speech)
                            && speech_matches(speech, held)
                        {
                            GESTURE_USED.store(true, Ordering::Release);
                            trigger_speech();
                        }
                    }
                }
            }
        } else if down {
            // 手势中混入普通按键（如右 Alt+Tab、Alt+F）时不再当作热键触发
            GESTURE_DIRTY.store(true, Ordering::Release);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// 安装低级键盘钩子并记录热键（纯修饰键 / 纯修饰键组合由它驱动）。
pub(super) fn install(
    hwnd: HWND,
    hinstance: HINSTANCE,
    vk: u32,
    translate_vk: u32,
    translate_mods: u32,
) -> Option<HHOOK> {
    HOOK_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    HOOK_VK.store(vk, Ordering::Relaxed);
    TRANSLATE_VK.store(translate_vk, Ordering::Relaxed);
    TRANSLATE_MODS.store(translate_mods, Ordering::Relaxed);
    HELD_MODS.store(0, Ordering::Release);
    reset_speech_state();
    PRESS_PENDING.store(false, Ordering::Release);
    TRANSLATE_PENDING.store(false, Ordering::Release);
    unsafe {
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), Some(hinstance), 0)
            .ok()
            .or_else(|| SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), None, 0).ok())
    }
}

/// 更新语音输入纯修饰键热键（设置里改快捷键时）。
pub(super) fn set_vk(vk: u32) {
    HOOK_VK.store(vk, Ordering::Relaxed);
    reset_speech_state();
    PRESS_PENDING.store(false, Ordering::Release);
}

fn reset_speech_state() {
    GESTURE_USED.store(false, Ordering::Release);
    GESTURE_DIRTY.store(false, Ordering::Release);
}

/// 更新语音翻译纯修饰键热键。
pub(super) fn set_translate(vk: u32, mods: u32) {
    TRANSLATE_VK.store(vk, Ordering::Relaxed);
    TRANSLATE_MODS.store(mods, Ordering::Relaxed);
    TRANSLATE_PENDING.store(false, Ordering::Release);
}

/// 取走并清除待处理的语音输入按下事件。
pub(super) fn take_press() -> bool {
    PRESS_PENDING.swap(false, Ordering::AcqRel)
}

/// 取走并清除待处理的语音翻译按下事件。
pub(super) fn take_translate_press() -> bool {
    TRANSLATE_PENDING.swap(false, Ordering::AcqRel)
}

/// 退出时卸载钩子并清空全局句柄。
pub(super) fn uninstall(_hwnd: HWND, hook: Option<HHOOK>) {
    if let Some(h) = hook {
        unsafe {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    HOOK_HWND.store(0, Ordering::Relaxed);
    HELD_MODS.store(0, Ordering::Release);
    reset_speech_state();
    PRESS_PENDING.store(false, Ordering::Release);
    TRANSLATE_PENDING.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::hotkey::{MOD_LSHIFT_BIT, MOD_RSHIFT_BIT};

    /// 松开时严格按左右区分：只认右 Alt + 右 Shift，左 Alt + 左 Shift 不触发；
    /// 右 Alt 单按才触发起语音输入。
    #[test]
    fn release_chord_is_strictly_right_alt_right_shift() {
        let lshift = 1u32 << 0;
        let rshift = 1u32 << 1;
        let lalt = 1u32 << 4;
        let ralt = 1u32 << 5;
        assert!(chord_matches(0xA5, MOD_RSHIFT_BIT, ralt | rshift), "右 Alt+右 Shift");
        assert!(
            !chord_matches(0xA5, MOD_RSHIFT_BIT, lalt | lshift),
            "左 Alt+左 Shift 不触发"
        );
        assert!(
            !chord_matches(0xA5, MOD_RSHIFT_BIT, ralt | lshift),
            "右 Alt+左 Shift 不触发"
        );
        assert!(
            !chord_matches(0xA5, MOD_RSHIFT_BIT, lalt | rshift),
            "左 Alt+右 Shift 不触发"
        );
        assert!(
            !chord_matches(0xA5, MOD_RSHIFT_BIT, ralt | rshift | lalt),
            "多按别的键不触发"
        );
        assert!(!chord_matches(0xA5, MOD_RSHIFT_BIT, ralt), "单按右 Alt 不是翻译组合");
        assert!(speech_matches(0xA5, ralt), "单按右 Alt 触发语音输入");
        assert!(!speech_matches(0xA5, lalt), "左 Alt 不触发");
        assert!(!speech_matches(0xA5, ralt | rshift), "组合键不触发语音输入");
        assert!(chord_matches(
            0xA5,
            MOD_RSHIFT_BIT | MOD_LSHIFT_BIT,
            ralt | rshift | lshift
        ));
    }
}
