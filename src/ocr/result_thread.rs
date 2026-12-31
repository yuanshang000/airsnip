// SPDX-License-Identifier: GPL-3.0-only
//! OCR / 翻译结果窗口线程与窗口创建（ADR 0069 / RES-01）：从 `result_window_ui`
//! 拆出，保持单文件规模；窗口过程与绘制胶水仍在 `result_window_ui`。

use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::i18n::OverlayKey;
use crate::ocr::result_actions::refresh_ocr;
use crate::ocr::result_frame::{present_result_window, window_style};
use crate::ocr::result_layout::window_size;
use crate::ocr::result_state::{encode, shared};
use crate::ocr::result_window::{outer_geometry, reset_ocr_starting};
use crate::ocr::result_window_ctx::scale_for;
use crate::ocr::result_window_ui::ocr_wndproc;
use crate::ocr::window_ui::{WindowCtx, enable_dark_titlebar, palette};

const OCR_CLASS: PCWSTR = w!("airsnip.ocr-result");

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
