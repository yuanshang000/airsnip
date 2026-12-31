// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口定位（RES-02）：按选区所在显示器工作区计算外框与复用窗口时的位置夹取。

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos};

use crate::ocr::result_state::shared;

/// 计算外框尺寸并把窗口左上角夹进选区所在显示器的工作区（RES-02）。
pub(super) fn outer_geometry(anchor: (i32, i32), client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    // 无边框窗口客户区覆盖整个窗口，外框尺寸即客户区尺寸（不再叠加系统标题栏 / 边框）。
    let (w, h) = (client_w, client_h);
    let work = crate::app::work_area_at(anchor.0, anchor.1);
    let (x, y) = crate::ocr::place_result_window(
        anchor,
        (work.left, work.top, work.right - work.left, work.bottom - work.top),
        (w, h),
    );
    (x, y, w, h)
}

/// 复用窗口时按最新选区所在显示器重新夹取位置。
pub(super) fn reposition_if_needed(window: HWND) {
    let needs = {
        let Ok(mut state) = shared().lock() else {
            return;
        };
        if !state.ocr_reposition {
            return;
        }
        state.ocr_reposition = false;
        state.anchor
    };
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_err() {
            return;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let work = crate::app::work_area_at(needs.0, needs.1);
        let (x, y) = crate::ocr::place_result_window(
            needs,
            (work.left, work.top, work.right - work.left, work.bottom - work.top),
            (w, h),
        );
        let _ = SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
}
