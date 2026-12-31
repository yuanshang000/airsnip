// SPDX-License-Identifier: GPL-3.0-only
//! 全局划词翻译控制器（ADR 0074）：状态机 Disabled → Idle → Detecting → ButtonVisible → Translating → ResultVisible。
//!
//! 主线程负责窗口、交互与状态机；鼠标 / 键盘低级钩子只投递轻量事件；
//! UIA 选区读取与可选剪贴板回退在常驻 worker 线程执行；翻译复用现有结果窗口与 Provider。

mod button;
mod button_draw;
mod clipboard;
mod diag;
mod events;
mod hook;
mod popup;
mod positioning;
mod state;
mod uia;
mod uia_tree;
mod worker;

use std::time::Instant;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, KillTimer, WM_APP};

use crate::settings::SelectionTranslateSettings;
use state::{CTL, Ctl, Phase, arm_timer, hide_detection, hide_locked, with_ctl};

pub use positioning::RectPx;

pub const WM_SEL_EVENT: u32 = WM_APP + 0x70;
pub const WM_SEL_RESULT: u32 = WM_APP + 0x71;
pub const WM_SEL_POPUP_DONE: u32 = WM_APP + 0x72;
pub const TIMER_SEL_HIDE: usize = 0x7C01;

const EVENT_LBUTTON_DOWN: usize = 1;
const EVENT_LBUTTON_UP: usize = 2;
const EVENT_RBUTTON_DOWN: usize = 3;
const EVENT_KEY_DOWN: usize = 5;
const EVENT_KEY_UP: usize = 6;
const EVENT_FOREGROUND: usize = 7;

/// 应用启动时初始化（主线程，仅一次）。
pub fn init(hinstance: windows::Win32::Foundation::HINSTANCE, main_hwnd: HWND, cfg: &SelectionTranslateSettings) {
    if let Ok(mut guard) = CTL.lock() {
        *guard = Some(Ctl {
            hinstance: hinstance.0 as isize,
            main_hwnd: main_hwnd.0 as isize,
            cfg: cfg.clone().normalized(),
            enabled: false,
            paused: false,
            seq: 0,
            phase: Phase::Idle,
            pending: None,
            hide_timer: false,
            hover: false,
            click_up_guard: None,
            down_point: None,
            last_click: None,
            target_hwnd: 0,
            suppress_next_up: false,
        });
    }
    popup::init(main_hwnd.0 as isize);
    worker::start(main_hwnd);
    sync(cfg);
}

/// 配置变化后立即生效（无需重启）：启用则装钩子，禁用则摘钩子并隐藏小蓝点。
pub fn sync(cfg: &SelectionTranslateSettings) {
    let cfg = cfg.clone().normalized();
    let desired = cfg.enabled;
    let main = with_ctl(|ctl| {
        let was = ctl.enabled;
        let main = ctl.main_hwnd;
        ctl.cfg = cfg.clone();
        ctl.enabled = desired;
        ctl.seq = ctl.seq.wrapping_add(1);
        let _ = was;
        hide_locked(ctl);
        (was, main, ctl.paused, ctl.hinstance)
    });
    let Some((was, main, paused, hinstance)) = main else {
        return;
    };
    if desired && !paused {
        let _ = was;
        hook::install(HINSTANCE(hinstance as *mut _), HWND(main as *mut core::ffi::c_void));
    } else if !desired {
        hook::uninstall();
    }
}

/// 截图 / 长截图期间暂停：隐藏按钮、取消在途检测、摘掉监听；退出后恢复。
pub fn set_paused(paused: bool) {
    let info = with_ctl(|ctl| {
        ctl.paused = paused;
        ctl.seq = ctl.seq.wrapping_add(1);
        hide_locked(ctl);
        (ctl.enabled, ctl.main_hwnd, ctl.hinstance)
    });
    let Some((enabled, main, hinstance)) = info else {
        return;
    };
    if paused {
        hook::uninstall();
    } else if enabled {
        hook::install(HINSTANCE(hinstance as *mut _), HWND(main as *mut core::ffi::c_void));
    }
}

pub fn shutdown() {
    hook::uninstall();
    hide_button_only();
    popup::shutdown();
    button::hide_for_shutdown();
    if let Ok(mut guard) = CTL.lock() {
        *guard = None;
    }
}

fn hide_button_only() {
    if let Ok(mut guard) = CTL.lock()
        && let Some(ctl) = guard.as_mut()
    {
        hide_locked(ctl);
    }
}
/// 主窗口收到的划词相关消息统一入口。
pub fn on_message(msg: u32, wparam: WPARAM, lparam: LPARAM) {
    if msg == WM_SEL_EVENT {
        events::handle_event(wparam.0, lparam);
    } else if msg == WM_SEL_RESULT {
        events::handle_result(wparam.0 as u64);
    } else if msg == WM_SEL_POPUP_DONE {
        popup::on_translation_done();
    }
}
/// 自动隐藏定时器到期（主线程 WM_TIMER 转发）。
pub fn on_timer() {
    with_ctl(|ctl| {
        if ctl.phase == Phase::ButtonVisible {
            ctl.hide_timer = false;
            if !ctl.hover {
                hide_detection(ctl);
                ctl.phase = Phase::Idle;
            }
        }
    });
}

/// 小蓝点悬停：暂停 / 恢复自动隐藏计时。
pub(super) fn on_button_hover(hover: bool) {
    let info = with_ctl(|ctl| {
        ctl.hover = hover;
        if ctl.phase != Phase::ButtonVisible {
            return None;
        }
        if hover {
            if ctl.main_hwnd != 0 {
                unsafe {
                    let _ = KillTimer(Some(HWND(ctl.main_hwnd as *mut core::ffi::c_void)), TIMER_SEL_HIDE);
                }
            }
            None
        } else {
            arm_timer(ctl);
            ctl.hide_timer = true;
            Some(())
        }
    });
    let _ = info;
}

/// 点击悬浮球：打开紧凑翻译弹窗（单窗口复用）并立即发起翻译。
pub(super) fn on_button_click() {
    let Some(Some((text, selection_rect, point, cfg, hinstance, main_hwnd))) = with_ctl(|ctl| {
        if ctl.phase != Phase::ButtonVisible {
            return None;
        }
        let data = ctl.pending.clone()?;
        let text = data.text?;
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
        }
        ctl.click_up_guard = Some(((cursor.x, cursor.y), Instant::now()));
        ctl.phase = Phase::Translating;
        ctl.hide_timer = false;
        ctl.hover = false;
        let main = ctl.main_hwnd;
        if main != 0 {
            unsafe {
                let _ = KillTimer(Some(HWND(main as *mut core::ffi::c_void)), TIMER_SEL_HIDE);
            }
        }
        Some((text, data.rect, data.point, ctl.cfg.clone(), ctl.hinstance, main))
    }) else {
        return;
    };
    popup::open(hinstance, main_hwnd, text, selection_rect, point, &cfg);
    if popup::is_visible() {
        button::hide();
        with_ctl(|ctl| {
            if ctl.phase == Phase::Translating {
                ctl.phase = Phase::ResultVisible;
            }
            ctl.pending = None;
        });
    } else {
        with_ctl(|ctl| {
            if ctl.phase == Phase::Translating {
                ctl.phase = Phase::ButtonVisible;
                arm_timer(ctl);
                ctl.hide_timer = true;
            }
        });
    }
}
