// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口正文绘制：正文/次级字号、光标、选区高亮与可滚动文本段（ADR 0069）。

use tiny_skia::Pixmap;

use crate::editor::Point;
use crate::overlay::geometry::SelRect;
use crate::render::text::{self as dwrite, FontSpec};
use crate::theme::Palette;

use crate::ocr::result_style::accent_ink;

pub(super) fn body_font(scale: f32) -> f32 {
    crate::ocr::result_window_font_sizes().body * scale
}

pub(super) fn secondary_font(scale: f32) -> f32 {
    crate::ocr::result_window_font_sizes().secondary * scale
}

pub(super) fn draw_caret(
    pixmap: &mut Pixmap,
    area: SelRect,
    text: &str,
    index: usize,
    scroll: f32,
    scale: f32,
    p: &Palette,
) {
    let pad = 4.0 * scale;
    let wrap = (area.w as f32 - pad * 2.0).max(1.0);
    let spec = FontSpec::new(body_font(scale));
    let (dx, dy) = dwrite::caret_offset(text, &spec, Some(wrap), index);
    let x = area.x as f32 + pad + dx;
    let y = area.y as f32 + pad - scroll + dy;
    let line_h = body_font(scale) * 1.35;
    let top = y.max(area.y as f32 + 2.0);
    let bottom = (y + line_h).min((area.y + area.h) as f32 - 2.0);
    if bottom > top
        && x >= area.x as f32
        && x <= (area.x + area.w) as f32
        && let Some(rect) = tiny_skia::Rect::from_xywh(x, top, (2.0 * scale).max(1.0), bottom - top)
    {
        let ink = accent_ink(p);
        pixmap.fill_rect(
            rect,
            &crate::overlay::shape::paint_of([ink[0], ink[1], ink[2], 255]),
            tiny_skia::Transform::identity(),
            None,
        );
    }
}

/// 在内容区内排布可滚动文本段（裁剪在内容区，不压到按钮栏）；返回最大滚动距离。
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_content_segments(
    pixmap: &mut Pixmap,
    area: SelRect,
    bg: [u8; 4],
    segments: &[(&str, f32, [u8; 4])],
    scale: f32,
    scroll: f32,
    selection: Option<(usize, usize)>,
    highlight: [u8; 4],
) -> f32 {
    if area.w <= 0 || area.h <= 0 {
        return 0.0;
    }
    let Some(mut content) = Pixmap::new(area.w as u32, area.h as u32) else {
        return 0.0;
    };
    content.fill(tiny_skia::Color::from_rgba8(bg[0], bg[1], bg[2], 255));
    let pad = 4.0 * scale;
    let wrap = (area.w as f32 - pad * 2.0).max(1.0);
    let line_gap = 8.0 * scale;
    let mut total_h = 0.0f32;
    for (i, (text, size, _)) in segments.iter().enumerate() {
        let (_, h) = dwrite::measure_wrapped(text, &FontSpec::new(*size), Some(wrap));
        total_h += h + if i + 1 < segments.len() { line_gap } else { 0.0 };
    }
    let max_scroll = (total_h + pad * 2.0 - area.h as f32).max(0.0);
    let clamped = scroll.clamp(0.0, max_scroll);
    if let Some((start, end)) = selection
        && let Some((text, size, _)) = segments.first()
    {
        let spec = FontSpec::new(*size);
        let paint = crate::overlay::shape::paint_of(highlight);
        for (rx, ry, rw, rh) in dwrite::selection_rects(text, &spec, Some(wrap), start, end) {
            if let Some(rect) = tiny_skia::Rect::from_xywh(pad + rx, pad - clamped + ry, rw, rh) {
                content.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
            }
        }
    }
    let mut y = pad - clamped;
    for (i, (text, size, color)) in segments.iter().enumerate() {
        let spec = FontSpec::new(*size);
        let (_, h) = dwrite::measure_wrapped(text, &spec, Some(wrap));
        dwrite::draw_wrapped(
            &mut content,
            Point::new(pad, y),
            text,
            &spec,
            *color,
            tiny_skia::Transform::identity(),
            Some(wrap),
        );
        y += h + if i + 1 < segments.len() { line_gap } else { 0.0 };
    }
    let dst_w = pixmap.width() as usize;
    let src = content.data();
    let dst = pixmap.data_mut();
    let row_bytes = area.w as usize * 4;
    for row in 0..area.h as usize {
        let src_start = row * row_bytes;
        let dst_start = ((area.y as usize + row) * dst_w + area.x as usize) * 4;
        let Some(src_row) = src.get(src_start..src_start + row_bytes) else {
            break;
        };
        let Some(dst_row) = dst.get_mut(dst_start..dst_start + row_bytes) else {
            break;
        };
        dst_row.copy_from_slice(src_row);
    }
    max_scroll
}
