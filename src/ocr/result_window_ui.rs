// SPDX-License-Identifier: GPL-3.0-only
//! Unified OCR / translation result window thread, wndproc and painting glue
//! (ADR 0069 / OCR-06/07, RES-01/02, TR-01/13). Supports resize, DPI change and pin-on-top.

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::i18n::OverlayKey;
use crate::ocr::result_actions::{handle_action, refresh_ocr};
use crate::ocr::result_frame::{hit_zone, hit_zone_result, present_result_window, window_style};
use crate::ocr::result_render::{min_window_size, window_size};
use crate::ocr::result_select;
use crate::ocr::result_state::{encode, shared};
use crate::ocr::result_unified_model::build_unified_model;
use crate::ocr::result_window::{MSG_PRESENT, MSG_REFRESH, cleanup_all, outer_geometry, reset_ocr_starting};
use crate::ocr::window_ui::{WindowCtx, enable_dark_titlebar, hit_button, on_wheel, palette};

const OCR_CLASS: PCWSTR = w!("airsnip.ocr-result");

pub(super) fn scale_for(_hwnd: Option<HWND>) -> f32 {
    // 与覆盖层同一套缩放规则：固定倍率优先，自动模式按光标所在显示器 DPI + 分辨率补偿。
    crate::overlay::ui::Ui::resolve(crate::settings::Config::load().ui_scale).scale()
}

pub(super) fn ocr_thread() {
    let initial_anchor = shared().lock().map(|state| state.anchor).unwrap_or((120, 120));
    let scale = scale_for(None);
    let (client_w, client_h) = window_size(scale);
    let ex_style = WS_EX_TOOLWINDOW;
    let style = window_style();
    let (x, y, outer_w, outer_h) = outer_geometry(initial_anchor, client_w, client_h);
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(ocr_wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: OCR_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&class);
        let title = encode(OverlayKey::OcrResultWindowTitle.text());
        let Ok(window) = CreateWindowExW(
            ex_style,
            OCR_CLASS,
            PCWSTR(title.as_ptr()),
            style | WS_VISIBLE,
            x,
            y,
            outer_w,
            outer_h,
            None,
            None,
            Some(instance),
            None,
        ) else {
            reset_ocr_starting();
            return;
        };
        let mut ctx = Box::new(WindowCtx::new());
        ctx.scale = scale;
        let ptr = Box::into_raw(ctx);
        SetWindowLongPtrW(window, GWLP_USERDATA, ptr as isize);
        {
            let Ok(mut state) = shared().lock() else {
                let _ = DestroyWindow(window);
                return;
            };
            if !state.model.state().is_open() {
                state.ocr_starting = false;
                drop(state);
                let _ = DestroyWindow(window);
                return;
            }
            state.ocr_hwnd = window.0 as isize;
            state.ocr_starting = false;
        }
        enable_dark_titlebar(window, palette().bg[0] < 128);
        refresh_ocr(window);
        present_result_window(window);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub(super) unsafe fn ctx_from(hwnd: HWND) -> Option<&'static mut WindowCtx> {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        None
    } else {
        Some(unsafe { &mut *(ptr as *mut WindowCtx) })
    }
}

fn cursor_pos(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

unsafe extern "system" fn ocr_wndproc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == MSG_REFRESH {
        // 最小化时不重排/重绘（GetWindowRect 为图标区）；等 MSG_PRESENT 还原后的 WM_SIZE 再刷新。
        if !unsafe { IsIconic(window).as_bool() } {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == MSG_PRESENT {
        present_result_window(window);
        refresh_ocr(window);
        return LRESULT(0);
    }
    if message == WM_NCCALCSIZE && wparam.0 != 0 {
        // 客户区覆盖整个窗口：去掉系统标题栏 / 边框，自绘顶部栏成为唯一标题区域。
        return LRESULT(0);
    }
    if message == WM_NCHITTEST {
        let Some(ctx) = (unsafe { ctx_from(window) }) else {
            return unsafe { DefWindowProcW(window, message, wparam, lparam) };
        };
        let (sx, sy) = cursor_pos(lparam);
        let mut pt = POINT { x: sx, y: sy };
        let _ = unsafe { ScreenToClient(window, &mut pt) };
        let mut rect = RECT::default();
        if unsafe { GetClientRect(window, &mut rect) }.is_err() {
            return LRESULT(HTCLIENT as isize);
        }
        let over_button = hit_button(&ctx.buttons, pt.x, pt.y).is_some();
        let zone = hit_zone(pt.x, pt.y, rect.right, rect.bottom, ctx.scale, over_button);
        return hit_zone_result(zone);
    }
    if message == WM_GETMINMAXINFO {
        let scale = unsafe { ctx_from(window) }.map_or(1.0, |ctx| ctx.scale);
        let (cw, ch) = min_window_size(scale);
        let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
        info.ptMinTrackSize = POINT { x: cw, y: ch };
        return LRESULT(0);
    }
    if message == WM_PAINT {
        refresh_ocr(window);
        let _ = unsafe { ValidateRect(Some(window), None) };
        return LRESULT(0);
    }
    if message == WM_DPICHANGED {
        let suggested = unsafe { &*(lparam.0 as *const RECT) };
        let _ = unsafe {
            SetWindowPos(
                window,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        if let Some(ctx) = unsafe { ctx_from(window) } {
            ctx.scale = scale_for(Some(window));
        }
        refresh_ocr(window);
        return LRESULT(0);
    }
    if message == WM_SIZE {
        if wparam.0 != SIZE_MINIMIZED as usize {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == WM_LBUTTONDOWN {
        let started = match (unsafe { ctx_from(window) }, build_unified_model()) {
            (Some(ctx), Some(model)) => result_select::mouse_down(window, ctx, &model, lparam),
            _ => false,
        };
        let mut changed = started;
        if !started && let Some(ctx) = unsafe { ctx_from(window) } {
            if ctx.editing {
                ctx.editing = false;
                changed = true;
            }
        }
        if changed {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == WM_KEYDOWN {
        let vk = wparam.0 as u32;
        if vk == 0x1B {
            // Esc 关闭结果窗口（释放资源并丢弃在途请求）。
            cleanup_all();
            let _ = unsafe { DestroyWindow(window) };
            return LRESULT(0);
        }
        let handled = match (unsafe { ctx_from(window) }, build_unified_model()) {
            (Some(ctx), Some(model)) => result_select::key_down(ctx, &model, vk),
            _ => false,
        };
        if handled {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == WM_CHAR {
        let ch = char::from_u32(wparam.0 as u32);
        let handled = match (ch, unsafe { ctx_from(window) }, build_unified_model()) {
            (Some(ch), Some(ctx), Some(model)) => result_select::char_input(ctx, &model, ch),
            _ => false,
        };
        if handled {
            refresh_ocr(window);
            return LRESULT(0);
        }
        return LRESULT(0);
    }
    if message == WM_MOUSEMOVE {
        if let Some(ctx) = unsafe { ctx_from(window) } {
            ctx.cursor = cursor_pos(lparam);
            if ctx.selection.is_dragging() {
                if let Some(model) = build_unified_model() {
                    result_select::mouse_move(ctx, &model, lparam);
                }
                refresh_ocr(window);
                return LRESULT(0);
            }
            let hover = hit_button(&ctx.buttons, ctx.cursor.0, ctx.cursor.1);
            if ctx.hover != hover {
                ctx.hover = hover;
                refresh_ocr(window);
            }
        }
        return LRESULT(0);
    }
    if message == WM_LBUTTONUP {
        if let (Some(ctx), Some(model)) = (unsafe { ctx_from(window) }, build_unified_model())
            && result_select::mouse_up(ctx, &model, lparam)
        {
            refresh_ocr(window);
            return LRESULT(0);
        }
        let action = unsafe { ctx_from(window) }.and_then(|ctx| {
            let (x, y) = cursor_pos(lparam);
            hit_button(&ctx.buttons, x, y)
        });
        if let Some(action) = action {
            handle_action(window, action);
        }
        return LRESULT(0);
    }
    if message == WM_MOUSEWHEEL {
        let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
        if let Some(ctx) = unsafe { ctx_from(window) } {
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
            };
            let _ = unsafe { ScreenToClient(window, &mut pt) };
            ctx.cursor = (pt.x, pt.y);
        }
        let changed = unsafe { ctx_from(window) }.is_some_and(|ctx| on_wheel(ctx, delta, ctx.scale));
        if changed {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == WM_CLOSE {
        cleanup_all();
        let _ = unsafe { DestroyWindow(window) };
        return LRESULT(0);
    }
    if message == WM_DESTROY {
        unsafe {
            let ptr = GetWindowLongPtrW(window, GWLP_USERDATA);
            if ptr != 0 {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr as *mut WindowCtx));
            }
            if let Ok(mut state) = shared().lock() {
                if state.ocr_hwnd == window.0 as isize {
                    state.ocr_hwnd = 0;
                    state.ocr_starting = false;
                }
            }
            PostQuitMessage(0);
        }
        return LRESULT(0);
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
