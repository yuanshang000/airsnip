// SPDX-License-Identifier: GPL-3.0-only
//! UpdateLayeredWindow 上屏助手（ADR 0074）：预乘 BGRA DIB + 逐像素 alpha，
//! 让无边框弹窗 / 菜单拥有真正的圆角与柔和阴影。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::overlay::surface::{convert_rgba_to_bgra, create_dib_surface};

pub(super) fn present(hwnd: HWND, x: i32, y: i32, pixmap: &Pixmap) {
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let Ok((mem_dc, bmp, bits)) = create_dib_surface(w as u32, h as u32) else {
            return;
        };
        convert_rgba_to_bgra(pixmap.data(), bits as usize, w, 0, 0, w, h, 1);
        let screen = GetDC(None);
        if !screen.0.is_null() {
            let pt_dst = POINT { x, y };
            let sz = SIZE { cx: w, cy: h };
            let pt_src = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                Some(&pt_dst),
                Some(&sz),
                Some(mem_dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(None, screen);
        }
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem_dc);
    }
}
