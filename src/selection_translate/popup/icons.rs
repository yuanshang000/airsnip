// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗自绘矢量图标（ADR 0074）：翻译标识、朗读、复制、固定、更多、设置。
//! 纯 CPU tiny-skia 路径绘制，颜色跟随主题与悬浮球配置色。

use tiny_skia::{Paint, PathBuilder, Pixmap, Stroke, Transform};

use crate::editor::Point;
use crate::i18n::ExtraSettingsKey as EK;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;

fn map(r: SelRect, x: f32, y: f32) -> (f32, f32) {
    (r.x as f32 + x * r.w as f32, r.y as f32 + y * r.h as f32)
}

fn fill_path(pix: &mut Pixmap, path: &tiny_skia::Path, color: [u8; 4]) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    pix.fill_path(path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}

fn stroke_path(pix: &mut Pixmap, path: &tiny_skia::Path, color: [u8; 4], width: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: tiny_skia::LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    pix.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

pub(super) fn paint_translate_mark(pix: &mut Pixmap, rect: SelRect, rgb: [u8; 3], scale: f32) {
    rounded_rect(
        pix,
        rect,
        (rect.w as f32 * 0.28).max(2.0),
        [rgb[0], rgb[1], rgb[2], 255],
        None,
    );
    let size = (rect.h as f32 * 0.56).max(8.0 * scale);
    let spec = dwrite::FontSpec {
        bold: true,
        ..dwrite::FontSpec::new(size)
    };
    let mark = EK::SelPopupMark.text();
    let (tw, th) = dwrite::measure(mark, &spec);
    let x = rect.x as f32 + (rect.w as f32 - tw) / 2.0;
    let y = rect.y as f32 + (rect.h as f32 - th) / 2.0;
    dwrite::draw(
        pix,
        Point::new(x, y),
        mark,
        &spec,
        [255, 255, 255, 255],
        Transform::identity(),
    );
}

pub(super) fn paint_volume(pix: &mut Pixmap, rect: SelRect, color: [u8; 4], scale: f32) {
    let mut pb = PathBuilder::new();
    let pts = [
        (0.16, 0.40),
        (0.36, 0.40),
        (0.58, 0.22),
        (0.58, 0.78),
        (0.36, 0.60),
        (0.16, 0.60),
    ];
    for (i, (x, y)) in pts.iter().enumerate() {
        let (px, py) = map(rect, *x, *y);
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    if let Some(p) = pb.finish() {
        fill_path(pix, &p, color);
    }
    let w = (1.25 * scale).max(1.0);
    for (start, ctrl, end) in [
        ((0.68, 0.38), (0.78, 0.50), (0.68, 0.62)),
        ((0.78, 0.28), (0.94, 0.50), (0.78, 0.72)),
    ] {
        let mut wv = PathBuilder::new();
        let (sx, sy) = map(rect, start.0, start.1);
        let (cx, cy) = map(rect, ctrl.0, ctrl.1);
        let (ex, ey) = map(rect, end.0, end.1);
        wv.move_to(sx, sy);
        wv.quad_to(cx, cy, ex, ey);
        if let Some(p) = wv.finish() {
            stroke_path(pix, &p, color, w);
        }
    }
}

fn rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

pub(super) fn paint_copy(pix: &mut Pixmap, rect: SelRect, color: [u8; 4], scale: f32) {
    let s = rect.w as f32;
    let w = (1.3 * scale).max(1.0);
    let (bx, by) = map(rect, 0.20, 0.32);
    if let Some(back) = rect_path(bx, by, s * 0.48, s * 0.52, s * 0.10) {
        stroke_path(pix, &back, color, w);
    }
    let (fx, fy) = map(rect, 0.34, 0.16);
    if let Some(front) = rect_path(fx, fy, s * 0.48, s * 0.52, s * 0.10) {
        stroke_path(pix, &front, color, w);
    }
}

pub(super) fn paint_pin(pix: &mut Pixmap, rect: SelRect, color: [u8; 4], scale: f32, filled: bool) {
    let (cx, cy) = map(rect, 0.5, 0.36);
    let r = rect.w as f32 * 0.24;
    if let Some(circle) = PathBuilder::from_circle(cx, cy, r) {
        if filled {
            fill_path(pix, &circle, color);
        } else {
            stroke_path(pix, &circle, color, (1.3 * scale).max(1.0));
        }
    }
    let w = (1.4 * scale).max(1.0);
    let mut pb = PathBuilder::new();
    let (tx, ty) = map(rect, 0.5, 0.56);
    let (bx, by) = map(rect, 0.5, 0.86);
    pb.move_to(tx, ty);
    pb.line_to(bx, by);
    let (l, y) = map(rect, 0.34, 0.56);
    let (rr, _) = map(rect, 0.66, 0.56);
    pb.move_to(l, y);
    pb.line_to(rr, y);
    if let Some(p) = pb.finish() {
        stroke_path(pix, &p, color, w);
    }
}

pub(super) fn paint_more(pix: &mut Pixmap, rect: SelRect, color: [u8; 4]) {
    for x in [0.26, 0.5, 0.74] {
        let (cx, cy) = map(rect, x, 0.5);
        let r = (rect.w as f32 * 0.085).max(1.2);
        if let Some(c) = PathBuilder::from_circle(cx, cy, r) {
            fill_path(pix, &c, color);
        }
    }
}

pub(super) fn paint_settings(pix: &mut Pixmap, rect: SelRect, color: [u8; 4], scale: f32) {
    let w = (1.25 * scale).max(1.0);
    let rows = [(0.26, 0.62f32), (0.5, 0.36f32), (0.74, 0.68f32)];
    for (y, knob) in rows {
        let mut pb = PathBuilder::new();
        let (x0, py) = map(rect, 0.16, y);
        let (x1, _) = map(rect, 0.84, y);
        pb.move_to(x0, py);
        pb.line_to(x1, py);
        if let Some(p) = pb.finish() {
            stroke_path(pix, &p, color, w);
        }
        let (kx, ky) = map(rect, knob, y);
        let r = rect.w as f32 * 0.105;
        if let Some(c) = PathBuilder::from_circle(kx, ky, r) {
            fill_path(pix, &c, color);
        }
    }
}
