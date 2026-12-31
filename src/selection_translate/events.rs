// SPDX-License-Identifier: GPL-3.0-only
//! 划词翻译事件与检测结果处理（ADR 0074）：由主线程消息驱动，不阻塞钩子。
//! 所有诊断只关心布尔 / 耗时，绝不记录选中的原始文本、译文或剪贴板内容。

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, LPARAM, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

use super::button;
use super::positioning;
use super::state::{Ctl, Phase, arm_timer, hide_detection, hide_locked, monitor_at, point_from_lparam, with_ctl};
use super::{
    EVENT_FOREGROUND, EVENT_KEY_DOWN, EVENT_KEY_UP, EVENT_LBUTTON_DOWN, EVENT_LBUTTON_UP, EVENT_RBUTTON_DOWN, worker,
};

pub(super) fn trigger_detect(ctl: &mut Ctl, point: (i32, i32), deep: bool) {
    if !ctl.enabled || ctl.paused || crate::app::overlay_running() {
        return;
    }
    ctl.seq = ctl.seq.wrapping_add(1);
    let seq = ctl.seq;
    hide_detection(ctl);
    ctl.phase = Phase::Detecting;
    ctl.target_hwnd = unsafe { GetForegroundWindow().0 as isize };
    super::diag::log(&format!("trigger seq={seq} point={point:?} deep={deep}"));
    worker::send(seq, point, ctl.cfg.clone(), deep);
}

pub(super) fn handle_event(code: usize, lparam: LPARAM) {
    match code {
        EVENT_LBUTTON_DOWN => {
            let pt = point_from_lparam(lparam);
            with_ctl(|ctl| {
                // 菜单项点击的滞后消息：属于弹窗内部交互，不再当作外部点击。
                if super::popup::internal_click(pt.0, pt.1) {
                    ctl.suppress_next_up = true;
                    ctl.down_point = None;
                    ctl.last_click = None;
                    return;
                }
                // 点击弹窗 / 下拉菜单内部：属于交互区域，吞掉抬起，不误触发划词，也不误关闭。
                if super::popup::contains_point(pt.0, pt.1) {
                    ctl.suppress_next_up = true;
                    ctl.down_point = None;
                    ctl.last_click = None;
                    if super::popup::menu_open()
                        && super::popup::popup_rect_contains(pt.0, pt.1)
                        && !super::popup::point_on_menu(pt.0, pt.1)
                    {
                        super::popup::close_menu_only();
                    }
                    return;
                }
                ctl.suppress_next_up = false;
                ctl.down_point = Some(pt);
                if super::popup::menu_open() {
                    super::popup::close_menu_only();
                }
                // 未固定的弹窗：点击弹窗外部（含其他应用 / 桌面）自动关闭；固定后保持。
                if super::popup::is_visible() && !super::popup::is_pinned() {
                    super::popup::close();
                    if ctl.phase == Phase::ResultVisible {
                        ctl.phase = Phase::Idle;
                        ctl.pending = None;
                    }
                }
                if ctl.phase == Phase::ButtonVisible {
                    let over_button = button::hit(pt.0, pt.1);
                    let over_result = crate::ocr::result_window::window_contains(pt.0, pt.1);
                    if !over_button && !over_result {
                        hide_detection(ctl);
                        ctl.phase = Phase::Idle;
                    }
                }
            });
        }
        EVENT_LBUTTON_UP => {
            let pt = point_from_lparam(lparam);
            with_ctl(|ctl| {
                if ctl.suppress_next_up {
                    ctl.suppress_next_up = false;
                    ctl.down_point = None;
                    super::popup::clear_internal_click();
                    return;
                }
                if super::popup::internal_click(pt.0, pt.1) {
                    ctl.down_point = None;
                    super::popup::clear_internal_click();
                    return;
                }
                if super::popup::contains_point(pt.0, pt.1) {
                    ctl.down_point = None;
                    return;
                }
                if let Some((guard_pt, at)) = ctl.click_up_guard {
                    let near = (guard_pt.0 - pt.0).abs() <= 8 && (guard_pt.1 - pt.1).abs() <= 8;
                    if near && at.elapsed() < Duration::from_millis(600) {
                        ctl.click_up_guard = None;
                        ctl.down_point = None;
                        return;
                    }
                }
                if ctl.phase == Phase::ButtonVisible && button::hit(pt.0, pt.1) {
                    ctl.down_point = None;
                    return;
                }
                let drag = ctl
                    .down_point
                    .take()
                    .is_some_and(|(dx, dy)| (dx - pt.0).abs() > 4 || (dy - pt.1).abs() > 4);
                let dbl = ctl.last_click.is_some_and(|((lx, ly), at)| {
                    (lx - pt.0).abs() <= 6 && (ly - pt.1).abs() <= 6 && at.elapsed() < Duration::from_millis(500)
                });
                ctl.last_click = Some((pt, Instant::now()));
                let shift_click = unsafe { GetAsyncKeyState(0x10) } < 0;
                trigger_detect(ctl, pt, drag || dbl || shift_click);
            });
        }
        EVENT_RBUTTON_DOWN => {
            let pt = point_from_lparam(lparam);
            with_ctl(|ctl| {
                if super::popup::internal_click(pt.0, pt.1) || super::popup::contains_point(pt.0, pt.1) {
                    ctl.down_point = None;
                    return;
                }
                ctl.seq = ctl.seq.wrapping_add(1);
                hide_detection(ctl);
                ctl.phase = Phase::Idle;
                ctl.down_point = None;
            });
        }
        EVENT_KEY_DOWN => {
            let vk = ((lparam.0 as usize) >> 16) as u32;
            if vk == 0x1B {
                if super::popup::menu_open() {
                    super::popup::close_menu_only();
                    return;
                }
                with_ctl(|ctl| {
                    ctl.seq = ctl.seq.wrapping_add(1);
                    hide_locked(ctl);
                    ctl.phase = Phase::Idle;
                    ctl.down_point = None;
                });
            }
        }
        EVENT_KEY_UP => {
            let data = lparam.0 as usize;
            let vk = ((data >> 16) & 0xFF) as u32;
            let shift = (data & 0x100) != 0;
            let ctrl = (data & 0x200) != 0;
            let nav = matches!(vk, 0x25 | 0x26 | 0x27 | 0x28 | 0x24 | 0x23 | 0x21 | 0x22);
            let is_selection_key = (nav && shift) || (vk == 0x41 && ctrl);
            if is_selection_key {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                with_ctl(|ctl| trigger_detect(ctl, (pt.x, pt.y), true));
            }
        }
        EVENT_FOREGROUND => {
            let fg = unsafe { GetForegroundWindow().0 as isize };
            with_ctl(|ctl| {
                // 切换窗口时，激活新窗口的前台事件可能晚于鼠标松开到达；目标窗口自己的前台事件不能
                // 取消正在进行的选区检测 / 刚显示的小蓝点。
                if matches!(ctl.phase, Phase::ButtonVisible | Phase::Detecting) && fg != ctl.target_hwnd {
                    ctl.seq = ctl.seq.wrapping_add(1);
                    hide_detection(ctl);
                    ctl.phase = Phase::Idle;
                }
                ctl.last_click = None;
            });
        }
        _ => {}
    }
}

pub(super) fn handle_result(seq: u64) {
    let Some(outcome) = worker::take_result_for(seq) else {
        return;
    };
    let data = outcome.data;
    super::diag::log(&format!(
        "result seq={seq} text_len={:?} has_rect={} point={:?} eligible={} elapsed_ms={}",
        data.text.as_ref().map(|t| t.chars().count()),
        data.rect.is_some(),
        data.point,
        data.eligible,
        outcome.elapsed_ms
    ));
    let action = with_ctl(|ctl| {
        if ctl.seq != seq || ctl.phase != Phase::Detecting {
            return None;
        }
        if unsafe { GetForegroundWindow().0 as isize } != ctl.target_hwnd {
            ctl.phase = Phase::Idle;
            return None;
        }
        let Some(text) = data.text.clone().filter(|t| !t.is_empty()) else {
            ctl.phase = Phase::Idle;
            return None;
        };
        let anchor = match data.rect {
            Some((x, y, w, h)) => (x.saturating_add(w / 2), y.saturating_add(h / 2)),
            None => data.point,
        };
        let (work, dpi) = monitor_at(anchor.0, anchor.1);
        let place = positioning::place(data.rect, data.point, ctl.cfg.button_size, dpi, work);
        ctl.pending = Some(worker::DetectData {
            text: Some(text),
            rect: data.rect,
            point: data.point,
            eligible: data.eligible,
        });
        ctl.phase = Phase::ButtonVisible;
        ctl.hover = false;
        ctl.hide_timer = false;
        Some((place, dpi))
    });
    let Some(Some((place, dpi))) = action else {
        super::diag::log(&format!("result_no_button seq={seq}"));
        return;
    };
    super::diag::log(&format!(
        "show seq={seq} win=({},{}) size={} dia={} dpi={dpi}",
        place.window_x, place.window_y, place.window_size, place.diameter
    ));
    let info = with_ctl(|ctl| (ctl.hinstance, ctl.cfg.dot_rgb()));
    if let Some((hinstance, rgb)) = info {
        button::show(HINSTANCE(hinstance as *mut _), place, dpi, rgb);
    }
    with_ctl(|ctl| {
        if ctl.phase == Phase::ButtonVisible {
            arm_timer(ctl);
            ctl.hide_timer = true;
        }
    });
}
