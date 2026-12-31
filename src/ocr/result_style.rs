// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口共用视觉组件（ADR 0069 / OCR-06/07、RES-01/02、TR-01/13）。
//! 统一的配色 token、圆角卡片、标题栏与标签胶囊，纯 CPU tiny-skia 绘制。

use tiny_skia::Pixmap;

use crate::editor::Point;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text::{self as dwrite, FontSpec};
use crate::theme::Palette;

pub(super) const PAD: f32 = 22.0;
pub(super) const CARD_INSET: f32 = 12.0;
pub(super) const CARD_HEADER_H: f32 = 40.0;
pub(super) const CARD_FOOTER_H: f32 = 40.0;
pub(super) const TAB_H: f32 = 30.0;
pub(super) const TITLE_FONT: f32 = 20.0;
pub(super) const CHIP_FONT: f32 = 15.0;

pub(super) fn scaled(value: f32, scale: f32) -> i32 {
    (value * scale).round() as i32
}

pub(super) fn is_dark(p: &Palette) -> bool {
    p.bg[0] < 128
}

pub(super) fn card_fill(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [39, 41, 49, 255]
    } else {
        [255, 255, 255, 255]
    }
}

pub(super) fn card_border(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [255, 255, 255, 24]
    } else {
        [15, 23, 42, 14]
    }
}

pub(super) fn muted_fill(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [255, 255, 255, 14]
    } else {
        [238, 242, 249, 255]
    }
}

/// 主强调色（蓝色）：OCR / 识别与窗口通用操作。
pub(super) fn accent_ink(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [96, 165, 250, 255]
    } else {
        [37, 99, 235, 255]
    }
}

/// 次强调色（紫色）：翻译卡片、翻译目标语言与译文操作。
pub(super) fn translation_ink(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [192, 132, 252, 255]
    } else {
        [124, 58, 237, 255]
    }
}

pub(super) fn soft_of(ink: [u8; 4], p: &Palette) -> [u8; 4] {
    [ink[0], ink[1], ink[2], if is_dark(p) { 54 } else { 26 }]
}

pub(super) fn border_of(ink: [u8; 4], p: &Palette) -> [u8; 4] {
    [ink[0], ink[1], ink[2], if is_dark(p) { 140 } else { 96 }]
}

pub(super) fn chip_fill(p: &Palette, tint: Option<[u8; 4]>) -> [u8; 4] {
    tint.map_or_else(|| muted_fill(p), |ink| soft_of(ink, p))
}

pub(super) fn chip_ink(p: &Palette, tint: Option<[u8; 4]>) -> [u8; 4] {
    tint.unwrap_or(p.text_dim)
}

/// 主按钮填充：未悬停为纯强调色，悬停时略提亮。
pub(super) fn primary_fill_of(ink: [u8; 4], hovered: bool) -> [u8; 4] {
    if hovered {
        let mix = |c: u8| (c as f32 * 0.88 + 255.0 * 0.12).round() as u8;
        [mix(ink[0]), mix(ink[1]), mix(ink[2]), 255]
    } else {
        ink
    }
}

pub(super) fn fill_window(pixmap: &mut Pixmap, p: &Palette) {
    let bg = if is_dark(p) { p.bg } else { [243, 245, 250, 255] };
    pixmap.fill(tiny_skia::Color::from_rgba8(bg[0], bg[1], bg[2], bg[3].max(255)));
}

fn spec(size: f32, bold: bool) -> FontSpec {
    FontSpec {
        bold,
        ..FontSpec::new(size)
    }
}

pub(super) fn text_size(text: &str, size: f32, bold: bool) -> (f32, f32) {
    dwrite::measure(text, &spec(size, bold))
}

pub(super) fn draw_label(pixmap: &mut Pixmap, x: f32, y: f32, text: &str, size: f32, bold: bool, color: [u8; 4]) {
    dwrite::draw(
        pixmap,
        Point::new(x, y),
        text,
        &spec(size, bold),
        color,
        tiny_skia::Transform::identity(),
    );
}

pub(super) fn draw_card(pixmap: &mut Pixmap, rect: SelRect, scale: f32, p: &Palette) {
    // 轻阴影：纯 CPU 用两层偏移半透明圆角近似（不引高斯模糊，符合无独显目标）。
    let radius = (18.0 * scale).max(2.0);
    for (offset, alpha) in [
        (5.0, if is_dark(p) { 40 } else { 10 }),
        (2.0, if is_dark(p) { 28 } else { 10 }),
    ] {
        let shadow = SelRect {
            x: rect.x,
            y: rect.y + scaled(offset, scale).max(1),
            w: rect.w,
            h: rect.h,
        };
        rounded_rect(pixmap, shadow, radius, [15, 23, 42, alpha], None);
    }
    rounded_rect(pixmap, rect, radius, card_fill(p), Some(card_border(p)));
}

pub(super) fn chip_width(text: &str, scale: f32) -> i32 {
    let (tw, _) = text_size(text, CHIP_FONT * scale, false);
    (tw + 18.0 * scale).round() as i32
}

pub(super) fn draw_chip_at(
    pixmap: &mut Pixmap,
    x: i32,
    center_y: i32,
    text: &str,
    tint: Option<[u8; 4]>,
    scale: f32,
    p: &Palette,
) -> i32 {
    let w = chip_width(text, scale);
    let h = scaled(24.0, scale);
    let rect = SelRect {
        x,
        y: center_y - h / 2,
        w,
        h,
    };
    rounded_rect(pixmap, rect, h as f32 / 2.0, chip_fill(p, tint), None);
    let size = CHIP_FONT * scale;
    let (tw, th) = text_size(text, size, false);
    draw_label(
        pixmap,
        rect.x as f32 + (rect.w as f32 - tw) / 2.0,
        rect.y as f32 + (rect.h as f32 - th) / 2.0,
        text,
        size,
        false,
        chip_ink(p, tint),
    );
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_style_fonts_meet_minimums() {
        assert!(TITLE_FONT >= 16.0);
        assert!(CHIP_FONT >= 15.0);
    }
}
