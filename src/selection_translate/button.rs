// SPDX-License-Identifier: GPL-3.0-only
//! 小蓝点悬浮按钮窗口（ADR 0074）：单窗口复用、置顶、无边框、不抢焦点、不进任务栏。
//!
//! 外观：直径 8–12 DIP（默认 10）的纯色小圆点（默认粉色，可配置），无文字图标、
//! 无大阴影；悬停轻微放大。窗口命中区放大，按显示器 DPI 缩放，使用 UpdateLayeredWindow 上屏。

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::positioning::{Placement, RectPx};

const CLASS: PCWSTR = w!("airsnip.selection-button");

#[derive(Default)]
struct Visual {
    hover: bool,
    pressed: bool,
    size: i32,
    diameter: i32,
    hit_diameter: i32,
    scale: f32,
    rgb: [u8; 3],
}

static HWND_VALUE: AtomicIsize = AtomicIsize::new(0);
static VISUAL: Mutex<Visual> = Mutex::new(Visual {
    hover: false,
    pressed: false,
    size: 0,
    diameter: 0,
    hit_diameter: 0,
    scale: 1.0,
    rgb: [0xE8, 0x6B, 0x9E],
});
static VISIBLE_RECT: Mutex<Option<RectPx>> = Mutex::new(None);

/// 当前小蓝点窗口矩形（物理像素）；未显示时为 None。
pub(super) fn visible_rect() -> Option<RectPx> {
    VISIBLE_RECT.lock().ok().and_then(|r| *r)
}

/// 屏幕点是否落在悬浮球的放大命中区内（供主线程判断点击目的地）。
pub(super) fn hit(x: i32, y: i32) -> bool {
    if visible_rect().is_none() {
        return false;
    }
    let raw = HWND_VALUE.load(Ordering::Acquire);
    if raw == 0 {
        return false;
    }
    let Ok(v) = VISUAL.lock() else {
        return false;
    };
    if v.size <= 0 {
        return false;
    }
    let (wx, wy) = window_pos(HWND(raw as *mut core::ffi::c_void));
    let c = v.size as f32 / 2.0;
    let r = v.hit_diameter.max(v.diameter) as f32 / 2.0;
    let dx = (x - wx) as f32 + 0.5 - c;
    let dy = (y - wy) as f32 + 0.5 - c;
    dx * dx + dy * dy <= r * r
}

fn ensure_window(hinstance: HINSTANCE) -> Option<HWND> {
    let raw = HWND_VALUE.load(Ordering::Acquire);
    if raw != 0 {
        return Some(HWND(raw as *mut core::ffi::c_void));
    }
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(button_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS,
            w!("AirSnip.SelectTranslate"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinstance),
            None,
        )
        .ok()?;
        HWND_VALUE.store(hwnd.0 as isize, Ordering::Release);
        Some(hwnd)
    }
}

/// 显示 / 移动并重绘小蓝点（同一窗口复用）。
pub(super) fn show(hinstance: HINSTANCE, place: Placement, dpi: u32, rgb: [u8; 3]) {
    let Some(hwnd) = ensure_window(hinstance) else {
        return;
    };
    if let Ok(mut v) = VISUAL.lock() {
        v.size = place.window_size;
        v.diameter = place.diameter;
        v.hit_diameter = place.hit_diameter;
        v.scale = dpi.max(48) as f32 / 96.0;
        v.rgb = rgb;
        v.hover = false;
        v.pressed = false;
    }
    let rect = (place.window_x, place.window_y, place.window_size, place.window_size);
    if let Ok(mut slot) = VISIBLE_RECT.lock() {
        *slot = Some(rect);
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            place.window_x,
            place.window_y,
            place.window_size,
            place.window_size,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    present(hwnd, place.window_x, place.window_y);
}

pub(super) fn hide() {
    if let Ok(mut slot) = VISIBLE_RECT.lock() {
        *slot = None;
    }
    if let Ok(mut v) = VISUAL.lock() {
        v.hover = false;
        v.pressed = false;
    }
    let raw = HWND_VALUE.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let _ = ShowWindow(HWND(raw as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

pub(super) fn hide_for_shutdown() {
    hide();
    let raw = HWND_VALUE.swap(0, Ordering::AcqRel);
    if raw != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(raw as *mut core::ffi::c_void));
        }
    }
}

fn present(hwnd: HWND, x: i32, y: i32) {
    let Ok(v) = VISUAL.lock() else {
        return;
    };
    super::button_draw::present(hwnd, x, y, v.size, v.diameter, v.hover, v.pressed, v.scale, v.rgb);
}

fn local_inside(lparam: LPARAM) -> bool {
    let (x, y) = (
        (lparam.0 & 0xFFFF) as u16 as i16 as i32,
        ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
    );
    let Ok(v) = VISUAL.lock() else {
        return false;
    };
    let c = v.size as f32 / 2.0;
    let r = v.hit_diameter.max(v.diameter) as f32 / 2.0;
    let dx = x as f32 + 0.5 - c;
    let dy = y as f32 + 0.5 - c;
    dx * dx + dy * dy <= r * r
}

fn window_pos(hwnd: HWND) -> (i32, i32) {
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        (rect.left, rect.top)
    } else {
        (0, 0)
    }
}

unsafe extern "system" fn button_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => {
            // WM_NCHITTEST 的 lparam 是屏幕坐标，需先转成相对窗口左上角的局部坐标再判圆形区域。
            let sx = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let (wx, wy) = window_pos(hwnd);
            let local = LPARAM(((((sy - wy) as u16 as usize) << 16) | ((sx - wx) as u16 as usize)) as isize);
            if local_inside(local) {
                LRESULT(HTCLIENT as isize)
            } else {
                LRESULT(HTTRANSPARENT as isize)
            }
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            let (x, y) = window_pos(hwnd);
            present(hwnd, x, y);
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let changed = if let Ok(mut v) = VISUAL.lock() {
                if !v.hover {
                    v.hover = true;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if changed {
                unsafe {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                super::on_button_hover(true);
                let (x, y) = window_pos(hwnd);
                present(hwnd, x, y);
            }
            LRESULT(0)
        }
        0x02A3 => {
            // WM_MOUSELEAVE（该常量不在当前 windows feature 导出中）
            if let Ok(mut v) = VISUAL.lock() {
                v.hover = false;
                v.pressed = false;
            }
            super::on_button_hover(false);
            let (x, y) = window_pos(hwnd);
            present(hwnd, x, y);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Ok(mut v) = VISUAL.lock() {
                v.pressed = true;
            }
            unsafe {
                let _ = SetCapture(hwnd);
            }
            let (x, y) = window_pos(hwnd);
            present(hwnd, x, y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was_pressed = VISUAL.lock().map(|v| v.pressed).unwrap_or(false);
            if let Ok(mut v) = VISUAL.lock() {
                v.pressed = false;
            }
            unsafe {
                let _ = ReleaseCapture();
            }
            let (x, y) = window_pos(hwnd);
            present(hwnd, x, y);
            if was_pressed && local_inside(lparam) {
                super::on_button_click();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut v) = VISUAL.lock() {
                v.pressed = false;
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            HWND_VALUE.store(0, Ordering::Release);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
