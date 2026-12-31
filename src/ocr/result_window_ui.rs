// SPDX-License-Identifier: GPL-3.0-only
//! Unified OCR / translation result window thread, wndproc and painting glue
//! (ADR 0069 / OCR-06/07, RES-01/02, TR-01/13). Supports resize, DPI change and pin-on-top.

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ocr::result_actions::{handle_action, refresh_ocr};
use crate::ocr::result_frame::{hit_zone, hit_zone_result, present_result_window};
use crate::ocr::result_lang_menu;
use crate::ocr::result_provider_menu;
use crate::ocr::result_select;
use crate::ocr::result_state::shared;
use crate::ocr::result_toast;
use crate::ocr::result_unified_model::build_unified_model;
use crate::ocr::result_window::{MSG_PRESENT, MSG_REFRESH, cleanup_all};
use crate::ocr::result_window_ctx::{apply_min_max_info, ctx_from, cursor_pos, scale_for};
use crate::ocr::window_ui::{WindowCtx, hit_button, on_wheel};

pub(super) unsafe extern "system" fn ocr_wndproc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
    if message == WM_TIMER && wparam.0 == result_toast::TIMER_TOAST {
        if let Some(ctx) = unsafe { ctx_from(window) }
            && result_toast::clear_on_timer(window, ctx)
        {
            refresh_ocr(window);
        }
        return LRESULT(0);
    }
    if message == WM_ACTIVATE {
        let active = (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE as u32;
        if active {
            if let Some(ctx) = unsafe { ctx_from(window) } {
                ctx.was_active = true;
            }
        } else {
            let should_close = unsafe { ctx_from(window) }.is_some_and(|ctx| {
                ctx.was_active
                    && shared().lock().is_ok_and(|state| {
                        state.source == crate::ocr::result_state::Source::Selection
                            && !state.topmost
                            && state.model.state().is_open()
                    })
            });
            if should_close {
                cleanup_all();
                let _ = unsafe { DestroyWindow(window) };
                return LRESULT(0);
            }
        }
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
        unsafe { apply_min_max_info(window, lparam) };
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
        let (x, y) = cursor_pos(lparam);
        if let Some(ctx) = unsafe { ctx_from(window) }
            && (result_lang_menu::on_mouse_down(window, ctx, x, y)
                || result_provider_menu::on_mouse_down(window, ctx, x, y))
        {
            refresh_ocr(window);
            return LRESULT(0);
        }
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
            // 下拉展开时 Esc 先收起列表；未展开时才关闭结果窗口。
            if let Some(ctx) = unsafe { ctx_from(window) } {
                if ctx.lang_menu.open {
                    result_lang_menu::close_menu(&mut ctx.lang_menu);
                    refresh_ocr(window);
                    return LRESULT(0);
                }
                if ctx.provider_menu.open {
                    result_provider_menu::close_menu(&mut ctx.provider_menu);
                    refresh_ocr(window);
                    return LRESULT(0);
                }
            }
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
            if ctx.lang_menu.open {
                let hover = ctx.lang_menu.geom.and_then(|geom| geom.hit(ctx.cursor.0, ctx.cursor.1));
                if ctx.lang_menu.hover != hover {
                    ctx.lang_menu.hover = hover;
                    refresh_ocr(window);
                }
                return LRESULT(0);
            }
            if ctx.provider_menu.open {
                let (cx, cy) = ctx.cursor;
                if result_provider_menu::update_hover(ctx, cx, cy) {
                    refresh_ocr(window);
                }
                return LRESULT(0);
            }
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
        // 展开态下按下的那一下只用于选项或收起，抬起被吞掉，不穿透触发按钮。
        if let Some(ctx) = unsafe { ctx_from(window) } {
            if ctx.lang_menu.suppress_click_up {
                ctx.lang_menu.suppress_click_up = false;
                return LRESULT(0);
            }
            if ctx.provider_menu.suppress_click_up {
                ctx.provider_menu.suppress_click_up = false;
                return LRESULT(0);
            }
        }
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
        let Some(ctx) = (unsafe { ctx_from(window) }) else {
            return LRESULT(0);
        };
        let mut pt = POINT {
            x: (lparam.0 & 0xFFFF) as u16 as i16 as i32,
            y: ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32,
        };
        let _ = unsafe { ScreenToClient(window, &mut pt) };
        ctx.cursor = (pt.x, pt.y);
        if ctx.lang_menu.open {
            if result_lang_menu::on_wheel(ctx, delta) {
                refresh_ocr(window);
            }
            return LRESULT(0);
        }
        if ctx.provider_menu.open {
            return LRESULT(0);
        }
        if on_wheel(ctx, delta, ctx.scale) {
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
