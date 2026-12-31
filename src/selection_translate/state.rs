// SPDX-License-Identifier: GPL-3.0-only
//! 划词翻译主线程状态机与共享状态（ADR 0074）。

use std::sync::Mutex;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::settings::SelectionTranslateSettings;

use super::button;
use super::positioning::RectPx;
use super::{TIMER_SEL_HIDE, worker};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Phase {
    Idle,
    Detecting,
    ButtonVisible,
    Translating,
    ResultVisible,
}

pub(super) struct Ctl {
    pub(super) hinstance: isize,
    pub(super) main_hwnd: isize,
    pub(super) cfg: SelectionTranslateSettings,
    pub(super) enabled: bool,
    pub(super) paused: bool,
    pub(super) seq: u64,
    pub(super) phase: Phase,
    pub(super) pending: Option<worker::DetectData>,
    pub(super) hide_timer: bool,
    pub(super) hover: bool,
    pub(super) click_up_guard: Option<((i32, i32), Instant)>,
    /// 本次左键按下点（用于判断拖选手势）。
    pub(super) down_point: Option<(i32, i32)>,
    /// 上一次左键松开的时间与位置（用于判断双击选词）。
    pub(super) last_click: Option<((i32, i32), Instant)>,
    /// 触发检测时的前台窗口（用于过滤切换应用时迟到的前台事件 / 结果校验）。
    pub(super) target_hwnd: isize,
    /// 鼠标在弹窗 / 菜单内按下时吞掉随后的抬起，避免误触发新的划词检测。
    pub(super) suppress_next_up: bool,
}

pub(super) static CTL: Mutex<Option<Ctl>> = Mutex::new(None);

pub(super) fn with_ctl<R>(f: impl FnOnce(&mut Ctl) -> R) -> Option<R> {
    let mut guard = CTL.lock().ok()?;
    let ctl = guard.as_mut()?;
    Some(f(ctl))
}

pub(super) fn hide_locked(ctl: &mut Ctl) {
    hide_locked_with(ctl, true);
}

/// 新一次划词检测前隐藏旧小圆点与检测态：已固定的弹窗保持显示。
pub(super) fn hide_detection(ctl: &mut Ctl) {
    let close_popup = !super::popup::is_pinned();
    hide_locked_with(ctl, close_popup);
}

fn hide_locked_with(ctl: &mut Ctl, close_popup: bool) {
    if matches!(ctl.phase, Phase::ButtonVisible | Phase::Detecting) {
        super::diag::log(&format!("hide phase={:?}", ctl.phase));
    }
    button::hide();
    if close_popup {
        super::popup::close();
    }
    ctl.pending = None;
    ctl.hide_timer = false;
    ctl.hover = false;
    ctl.suppress_next_up = false;
    if matches!(
        ctl.phase,
        Phase::ButtonVisible | Phase::Detecting | Phase::Translating | Phase::ResultVisible
    ) {
        ctl.phase = Phase::Idle;
    }
    if ctl.main_hwnd != 0 {
        unsafe {
            let _ = KillTimer(Some(HWND(ctl.main_hwnd as *mut core::ffi::c_void)), TIMER_SEL_HIDE);
        }
    }
}

pub(super) fn arm_timer(ctl: &Ctl) {
    if ctl.main_hwnd != 0 {
        unsafe {
            let _ = KillTimer(Some(HWND(ctl.main_hwnd as *mut core::ffi::c_void)), TIMER_SEL_HIDE);
            let _ = SetTimer(
                Some(HWND(ctl.main_hwnd as *mut core::ffi::c_void)),
                TIMER_SEL_HIDE,
                ctl.cfg.auto_hide_ms,
                None,
            );
        }
    }
}

pub(super) fn monitor_at(x: i32, y: i32) -> (RectPx, u32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(mon, &mut info).as_bool() {
            return ((0, 0, 1920, 1080), 96);
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let r: RECT = info.rcWork;
        ((r.left, r.top, r.right - r.left, r.bottom - r.top), dx.max(48))
    }
}

pub(super) fn point_from_lparam(lparam: LPARAM) -> (i32, i32) {
    let v = lparam.0 as usize;
    (v as u32 as i32, (v >> 32) as u32 as i32)
}
