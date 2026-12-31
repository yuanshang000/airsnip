// SPDX-License-Identifier: GPL-3.0-only
//! 语音原生浮窗的分层上屏辅助（ADR 0072）：tiny-skia 预乘 RGBA → DIB BGRA →
//! `UpdateLayeredWindow`。仅语音线程使用，不抢焦点、不常驻分层合成以外的绘制。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

/// 把 `pixmap` 拷入内存 DIB（其行距为 `buf_w`），并按 `(w,h)` 提交到屏幕坐标 `(x,y)`。
/// 调用方保证 `pixmap` 尺寸与 `(w,h)` 一致且不超过缓冲。
pub fn present(hwnd: HWND, mem_dc: HDC, bits: *mut u8, buf_w: i32, pixmap: &Pixmap, x: i32, y: i32) -> bool {
    let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
    if w <= 0 || h <= 0 || w > buf_w {
        return false;
    }
    // 预乘 RGBA → BGRA，按缓冲行距逐行写入
    let src = pixmap.data();
    unsafe {
        for row in 0..h as usize {
            let s = src.as_ptr().add(row * w as usize * 4);
            let d = bits.add(row * buf_w as usize * 4);
            for col in 0..w as usize {
                let p = s.add(col * 4);
                *d.add(col * 4) = *p.add(2);
                *d.add(col * 4 + 1) = *p.add(1);
                *d.add(col * 4 + 2) = *p;
                *d.add(col * 4 + 3) = *p.add(3);
            }
        }
        let dst = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        let src_pt = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        UpdateLayeredWindow(
            hwnd,
            None,
            Some(&dst),
            Some(&size),
            Some(mem_dc),
            Some(&src_pt),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_ok()
    }
}

/// 清理 DIB 资源。
pub fn free_dib(bmp: HBITMAP, mem_dc: HDC) {
    unsafe {
        if !bmp.0.is_null() {
            let _ = windows::Win32::Graphics::Gdi::DeleteObject(bmp.into());
        }
        if !mem_dc.0.is_null() {
            let _ = windows::Win32::Graphics::Gdi::DeleteDC(mem_dc);
        }
    }
}
