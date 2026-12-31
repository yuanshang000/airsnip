// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口上下文访问与缩放解析：从窗口过程拆出，供绘制 / 动作 / 线程共用。

use windows::Win32::Foundation::{HWND, LPARAM, POINT};
use windows::Win32::UI::WindowsAndMessaging::{GWLP_USERDATA, GetWindowLongPtrW, MINMAXINFO};

use crate::ocr::result_layout::min_window_size;
use crate::ocr::window_ui::WindowCtx;

pub(super) fn scale_for(_hwnd: Option<HWND>) -> f32 {
    // 与覆盖层同一套缩放规则：固定倍率优先，自动模式按光标所在显示器 DPI + 分辨率补偿。
    crate::overlay::ui::Ui::resolve(crate::settings::Config::load().ui_scale).scale()
}

pub(super) unsafe fn ctx_from(hwnd: HWND) -> Option<&'static mut WindowCtx> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        None
    } else {
        Some(unsafe { &mut *(ptr as *mut WindowCtx) })
    }
}

pub(super) fn cursor_pos(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

/// 处理 `WM_GETMINMAXINFO`：限制窗口最小尺寸随界面缩放调整。
pub(super) unsafe fn apply_min_max_info(hwnd: HWND, lparam: LPARAM) {
    let scale = unsafe { ctx_from(hwnd) }.map_or(1.0, |ctx| ctx.scale);
    let (cw, ch) = min_window_size(scale);
    let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
    info.ptMinTrackSize = POINT { x: cw, y: ch };
}
