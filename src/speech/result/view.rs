// SPDX-License-Identifier: GPL-3.0-only
//! 结果悬浮窗的布局与绘制（ADR 0080）：tiny-skia 圆角卡片 + DirectWrite 文本，
//! 仅状态变化 / 鼠标悬停 / 拖动时重绘。

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

use crate::editor::Point as Pt;
use crate::i18n::SpeechKey as K;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text::{self as dwrite, FontSpec};

use super::super::layered;
use super::{ACCENT, BG, BORDER, BTN_BG, FG, FG_DIM, HOVER, Inner, MAX_BODY_H};

/// 计算窗口尺寸与按钮矩形（必要时重建 DIB 缓冲）。
pub(super) fn layout(inner: &mut Inner) {
    let s = inner.scale;
    let pad = (18.0 * s).round();
    let title_size = 16.0 * s;
    let body_size = 16.0 * s;
    let btn_w = (84.0 * s).round();
    let btn_h = (32.0 * s).round();
    let gap = (10.0 * s).round();
    let w = (460.0 * s).round() as i32;
    let wrap = w as f32 - pad * 2.0;
    let body = FontSpec::new(body_size);
    let (_, bh) = dwrite::measure_wrapped(&inner.text, &body, Some(wrap));
    let body_h = bh.clamp(body_size * 1.4, MAX_BODY_H);
    let title_h = title_size * 1.4;
    let h = (pad * 2.0 + title_h + 10.0 * s + body_h + 14.0 * s + btn_h).ceil() as i32;
    inner.buf_w = w;
    inner.buf_h = h;
    inner.copy_btn = SelRect {
        x: w - pad as i32 - btn_w as i32 * 2 - gap as i32,
        y: h - pad as i32 - btn_h as i32,
        w: btn_w as i32,
        h: btn_h as i32,
    };
    inner.close_btn = SelRect {
        x: w - pad as i32 - btn_w as i32,
        y: h - pad as i32 - btn_h as i32,
        w: btn_w as i32,
        h: btn_h as i32,
    };
}

pub(super) fn repaint(inner: &mut Inner) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(inner.hwnd, &mut rc);
    }
    repaint_at(inner, rc.left, rc.top);
}

pub(super) fn repaint_at(inner: &mut Inner, x: i32, y: i32) {
    ensure_buf(inner);
    let (w, h) = (inner.buf_w, inner.buf_h);
    let Some(mut pix) = tiny_skia::Pixmap::new(w as u32, h as u32) else {
        return;
    };
    let s = inner.scale;
    let pad = (18.0 * s).round();
    rounded_rect(&mut pix, SelRect { x: 0, y: 0, w, h }, 12.0 * s, BG, Some(BORDER));
    // 标题
    let title_spec = FontSpec::new(16.0 * s);
    dwrite::draw(
        &mut pix,
        Pt::new(pad, pad),
        K::ResultTitle.text(),
        &title_spec,
        FG,
        tiny_skia::Transform::identity(),
    );
    // 状态提示（已复制）
    if inner.copied {
        let (tw, _) = dwrite::measure(K::Copied.text(), &FontSpec::new(15.0 * s));
        let spec = FontSpec::new(15.0 * s);
        dwrite::draw(
            &mut pix,
            Pt::new((w as f32 - pad - tw).max(pad), pad + 1.0 * s),
            K::Copied.text(),
            &spec,
            ACCENT,
            tiny_skia::Transform::identity(),
        );
    }
    // 正文（超长时裁剪到卡片内，不越界）
    let wrap = w as f32 - pad * 2.0;
    let body_y = pad + 16.0 * s * 1.4 + 10.0 * s;
    let body_spec = FontSpec::new(16.0 * s);
    dwrite::draw_wrapped(
        &mut pix,
        Pt::new(pad, body_y),
        &inner.text,
        &body_spec,
        FG,
        tiny_skia::Transform::identity(),
        Some(wrap),
    );
    // 按钮
    let copy_fill = if inner.hover == 1 { [40, 132, 246, 255] } else { ACCENT };
    rounded_rect(&mut pix, inner.copy_btn, 7.0 * s, copy_fill, None);
    let close_fill = if inner.hover == 2 { HOVER } else { BTN_BG };
    rounded_rect(&mut pix, inner.close_btn, 7.0 * s, close_fill, Some(BORDER));
    draw_button_text(&mut pix, inner.copy_btn, K::Copy.text(), 15.0 * s, FG);
    draw_button_text(&mut pix, inner.close_btn, K::Close.text(), 15.0 * s, FG_DIM);
    let _ = layered::present(inner.hwnd, inner.mem_dc, inner.bits, inner.buf_w, &pix, x, y);
}

fn ensure_buf(inner: &mut Inner) {
    if inner.mem_dc.0.is_null() || inner.alloc_w != inner.buf_w || inner.alloc_h != inner.buf_h {
        layered::free_dib(inner.bmp, inner.mem_dc);
        inner.mem_dc = HDC::default();
        inner.bmp = HBITMAP::default();
        inner.bits = std::ptr::null_mut();
        if let Ok((dc, bmp, bits)) = crate::overlay::surface::create_dib_surface(inner.buf_w as u32, inner.buf_h as u32)
        {
            inner.mem_dc = dc;
            inner.bmp = bmp;
            inner.bits = bits;
            inner.alloc_w = inner.buf_w;
            inner.alloc_h = inner.buf_h;
        }
    }
}

fn draw_button_text(pix: &mut tiny_skia::Pixmap, r: SelRect, text: &str, size: f32, color: [u8; 4]) {
    let spec = FontSpec::new(size);
    let (tw, th) = dwrite::measure(text, &spec);
    let x = r.x as f32 + (r.w as f32 - tw) / 2.0;
    let y = r.y as f32 + (r.h as f32 - th) / 2.0;
    dwrite::draw(pix, Pt::new(x, y), text, &spec, color, tiny_skia::Transform::identity());
}

/// 光标所在显示器工作区中间偏下（多屏定位走 ADR 0059/0060）。
pub(super) fn anchor(w: i32, h: i32, _scale: f32) -> (i32, i32) {
    let mut pt = POINT::default();
    let work = unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            crate::app::work_area_at(pt.x, pt.y)
        } else {
            crate::app::work_area_at(0, 0)
        }
    };
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.top + ((work.bottom - work.top - h) as f32 * 0.55) as i32;
    (x.max(work.left), y.max(work.top))
}
