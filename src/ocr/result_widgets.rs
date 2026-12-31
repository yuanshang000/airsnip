// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口滚动条（ADR 0069 / OCR-06/07、TR-01/13）。

use tiny_skia::Pixmap;

use crate::ocr::result_style::{is_dark, scaled};
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::theme::Palette;

pub(super) fn draw_scrollbar(
    pixmap: &mut Pixmap,
    x: i32,
    top: i32,
    bottom: i32,
    scroll: f32,
    max_scroll: f32,
    scale: f32,
    p: &Palette,
) {
    if max_scroll <= 0.5 || bottom <= top {
        return;
    }
    let track_w = scaled(4.0, scale).max(2);
    let track_h = bottom - top;
    let radius = track_w as f32 / 2.0;
    rounded_rect(
        pixmap,
        SelRect {
            x,
            y: top,
            w: track_w,
            h: track_h,
        },
        radius,
        [128, 128, 128, 36],
        None,
    );
    let thumb_h = ((track_h as f32) * (track_h as f32 / (track_h as f32 + max_scroll)))
        .round()
        .max(18.0 * scale) as i32;
    let thumb_h = thumb_h.min(track_h);
    let travel = (track_h - thumb_h).max(0) as f32;
    let ty = top + (travel * (scroll / max_scroll).clamp(0.0, 1.0)).round() as i32;
    let thumb = if is_dark(p) { [255, 255, 255, 86] } else { [0, 0, 0, 72] };
    rounded_rect(
        pixmap,
        SelRect {
            x,
            y: ty,
            w: track_w,
            h: thumb_h,
        },
        radius,
        thumb,
        None,
    );
}
