// SPDX-License-Identifier: GPL-3.0-only
//! 下拉菜单绘制（ADR 0074）：与弹窗一致的圆角卡片、主题配色、选中标记与滚动条。

use tiny_skia::Pixmap;

use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;
use crate::render::text::FontSpec;

use super::layout::{BODY_FONT_DIP, RADIUS_DIP};
use super::menu::{Kind, MenuState};

fn is_dark(p: &crate::theme::Palette) -> bool {
    p.bg[0] < 128
}

pub(super) fn paint(pix: &mut Pixmap, ms: &MenuState) {
    let p = ms.palette;
    let s = ms.scale;
    let card = SelRect {
        x: ms.shadow,
        y: ms.shadow,
        w: (ms.win_w - ms.shadow * 2).max(1),
        h: (ms.win_h - ms.shadow * 2).max(1),
    };
    let radius = RADIUS_DIP.min(10.0) * s;
    for (i, alpha) in [(2i32, 12u8), (1, 20)] {
        let e = (i as f32 * s).round() as i32;
        rounded_rect(
            pix,
            SelRect {
                x: card.x - e,
                y: card.y - e + (1.0 * s).round() as i32,
                w: card.w + 2 * e,
                h: card.h + 2 * e,
            },
            radius + e as f32,
            [0, 0, 0, alpha],
            None,
        );
    }
    let fill = if is_dark(p) {
        [39, 41, 49, 255]
    } else {
        [255, 255, 255, 255]
    };
    let border = if is_dark(p) {
        [255, 255, 255, 30]
    } else {
        [15, 23, 42, 20]
    };
    rounded_rect(pix, card, radius, fill, Some(border));

    let pad = ms.pad;
    let item_x = card.x + pad;
    let item_w = (card.w - pad * 2).max(1);
    let font = BODY_FONT_DIP * s;
    let spec = FontSpec::new(font);
    let max_label_w = (item_w as f32 - 34.0 * s).max(20.0);
    for row in 0..ms.visible {
        let idx = ms.scroll + row;
        let Some(entry) = ms.entries.get(idx) else {
            break;
        };
        let rect = SelRect {
            x: item_x,
            y: card.y + pad + row as i32 * ms.item_h,
            w: item_w,
            h: ms.item_h,
        };
        let hovered = ms.hover == Some(idx) && entry.action.is_some();
        let pressed = ms.pressed == Some(idx) && entry.action.is_some();
        if pressed {
            rounded_rect(pix, rect, (5.0 * s).max(2.0), p.accent_soft, None);
        } else if hovered {
            rounded_rect(pix, rect, (5.0 * s).max(2.0), p.row_hover, None);
        }
        let ink = if entry.action.is_none() {
            p.text_dim
        } else if entry.selected {
            p.text
        } else {
            p.text
        };
        let label = ellipsize(&entry.label, &spec, max_label_w);
        let (_, th) = dwrite::measure(&label, &spec);
        let text_y = rect.y as f32 + (rect.h as f32 - th) / 2.0;
        dwrite::draw(
            pix,
            crate::editor::Point::new(rect.x as f32 + 10.0 * s, text_y),
            &label,
            &spec,
            ink,
            tiny_skia::Transform::identity(),
        );
        if entry.selected {
            let check_spec = FontSpec {
                bold: true,
                ..FontSpec::new(14.0 * s)
            };
            let (cw, ch) = dwrite::measure("✓", &check_spec);
            dwrite::draw(
                pix,
                crate::editor::Point::new(
                    (rect.x + rect.w) as f32 - cw - 10.0 * s,
                    rect.y as f32 + (rect.h as f32 - ch) / 2.0,
                ),
                "✓",
                &check_spec,
                p.accent,
                tiny_skia::Transform::identity(),
            );
        }
    }
    if ms.kind == Kind::Lang && ms.entries.len() > ms.visible {
        let track_w = (4.0 * s).round().max(2.0) as i32;
        let x = card.x + card.w - pad;
        let top = card.y + pad;
        let bottom = card.y + card.h - pad;
        let track_h = (bottom - top).max(1);
        let max_scroll = ms.entries.len().saturating_sub(ms.visible);
        let thumb_h = ((track_h as f32) * (ms.visible as f32 / ms.entries.len() as f32))
            .round()
            .max(16.0 * s) as i32;
        let thumb_h = thumb_h.min(track_h);
        let travel = (track_h - thumb_h).max(0) as f32;
        let ty = top + (travel * (ms.scroll as f32 / max_scroll.max(1) as f32).clamp(0.0, 1.0)).round() as i32;
        let thumb = if is_dark(p) { [255, 255, 255, 90] } else { [0, 0, 0, 76] };
        rounded_rect(
            pix,
            SelRect {
                x,
                y: ty,
                w: track_w,
                h: thumb_h,
            },
            track_w as f32 / 2.0,
            thumb,
            None,
        );
    }
}

fn ellipsize(text: &str, spec: &FontSpec, max_w: f32) -> String {
    if dwrite::measure(text, spec).0 <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    for keep in (1..chars.len()).rev() {
        let mut s: String = chars[..keep].iter().collect();
        s.push('…');
        if dwrite::measure(&s, spec).0 <= max_w {
            return s;
        }
    }
    "…".to_string()
}
