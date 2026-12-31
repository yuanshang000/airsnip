// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮翻译弹窗绘制（ADR 0074）：透明圆角卡片 + 轻阴影、紧凑标题栏、原文 / 译文卡片、
//! 自适应高度与滚动、底部设置按钮。全部纯 CPU tiny-skia + DirectWrite。

use tiny_skia::Pixmap;

use crate::i18n::ExtraSettingsKey as EK;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text::{self as dwrite, FontSpec};
use crate::theme::Palette;

use super::icons;
use super::layout::{self, HEADER_FONT_DIP, HEADER_H_DIP, LayoutOut, SMALL_BTN_DIP};
use super::render_content;
use super::state::Action;
use super::view::PopupView;

pub(super) fn is_dark(p: &Palette) -> bool {
    p.bg[0] < 128
}

pub(super) fn card_fill(view: &PopupView) -> [u8; 4] {
    if is_dark(view.palette) {
        [39, 41, 49, 255]
    } else {
        [255, 255, 255, 255]
    }
}

pub(super) fn box_fill(view: &PopupView) -> [u8; 4] {
    if is_dark(view.palette) {
        [255, 255, 255, 14]
    } else {
        [243, 245, 250, 255]
    }
}

pub(super) fn border(p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [255, 255, 255, 24]
    } else {
        [15, 23, 42, 16]
    }
}

pub(super) fn blend_pink(rgb: [u8; 3], p: &Palette) -> [u8; 4] {
    if is_dark(p) {
        [
            rgb[0].saturating_add(24),
            rgb[1].saturating_add(24),
            rgb[2].saturating_add(24),
            255,
        ]
    } else {
        [rgb[0], rgb[1], rgb[2], 255]
    }
}

pub(super) fn draw_text(
    pix: &mut Pixmap,
    x: f32,
    y: f32,
    text: &str,
    size: f32,
    bold: bool,
    color: [u8; 4],
    wrap: Option<f32>,
) {
    let spec = FontSpec {
        bold,
        ..FontSpec::new(size)
    };
    dwrite::draw_wrapped(
        pix,
        crate::editor::Point::new(x, y),
        text,
        &spec,
        color,
        tiny_skia::Transform::identity(),
        wrap,
    );
}

pub(super) fn ellipsize(text: &str, spec: &FontSpec, max_w: f32) -> String {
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

pub(super) fn paint_button_bg(
    pix: &mut Pixmap,
    rect: SelRect,
    hover: bool,
    pressed: bool,
    active: bool,
    view: &PopupView,
    s: f32,
) {
    let r = (6.0 * s).max(2.0);
    if pressed {
        rounded_rect(pix, rect, r, [0, 0, 0, 28], None);
    } else if hover {
        rounded_rect(pix, rect, r, view.palette.row_hover, None);
    } else if active {
        let rgb = view.dot_rgb;
        rounded_rect(pix, rect, r, [rgb[0], rgb[1], rgb[2], 40], None);
    }
}

pub(super) fn hov(view: &PopupView, a: Action) -> bool {
    view.hover == Some(a)
}

pub(super) fn pressed(view: &PopupView, a: Action) -> bool {
    view.pressed == Some(a)
}

pub(super) fn paint(pixmap: &mut Pixmap, view: &PopupView, ly: &LayoutOut) {
    let p = view.palette;
    let s = view.scale;
    let radius = layout::RADIUS_DIP * s;
    // 轻阴影（透明分层窗口内画在外扩的几圈上）。
    for (i, alpha) in [(3i32, 8u8), (2, 14), (1, 20)] {
        let e = (i as f32 * s).round() as i32;
        let r = SelRect {
            x: ly.card.x - e,
            y: ly.card.y - e + (1.5 * s).round() as i32,
            w: ly.card.w + 2 * e,
            h: ly.card.h + 2 * e,
        };
        rounded_rect(pixmap, r, radius + e as f32, [0, 0, 0, alpha], None);
    }
    rounded_rect(pixmap, ly.card, radius, card_fill(view), Some(border(p)));

    let inner_x = ly.card.x + (layout::PAD_DIP * s).round() as i32;
    let inner_w = ly.card.w - 2 * (layout::PAD_DIP * s).round() as i32;

    // ── 标题栏：粉色翻译图标 + 引擎名 + 固定 + 更多 ──
    icons::paint_translate_mark(pixmap, ly.icon_rect, view.dot_rgb, s);
    let engine_spec = FontSpec {
        bold: true,
        ..FontSpec::new(HEADER_FONT_DIP * s)
    };
    let engine = ellipsize(&view.provider, &engine_spec, ly.engine_max_w as f32);
    let (_, eh) = dwrite::measure(&engine, &engine_spec);
    let ey = ly.header_y as f32 + (HEADER_H_DIP * s - eh) / 2.0;
    draw_text(
        pixmap,
        ly.engine_x as f32,
        ey,
        &engine,
        HEADER_FONT_DIP * s,
        true,
        p.text,
        None,
    );
    let pink = blend_pink(view.dot_rgb, p);
    let icon_btn = (SMALL_BTN_DIP + 4.0) * s;
    for (action, rect) in &ly.fixed_buttons {
        match action {
            Action::Pin | Action::More | Action::Settings => {
                let hover = hov(view, *action);
                let press = pressed(view, *action);
                let active = *action == Action::Pin && view.pinned;
                paint_button_bg(pixmap, *rect, hover, press, active, view, s);
                let pad = (rect.w as f32 - icon_btn) / 2.0;
                let ir = SelRect {
                    x: rect.x + pad.round() as i32,
                    y: rect.y + pad.round() as i32,
                    w: icon_btn.round() as i32,
                    h: icon_btn.round() as i32,
                };
                let ink = if active {
                    pink
                } else if hover || press {
                    p.text
                } else {
                    p.text_dim
                };
                match action {
                    Action::Pin => icons::paint_pin(pixmap, ir, ink, s, view.pinned),
                    Action::More => icons::paint_more(pixmap, ir, ink),
                    Action::Settings => icons::paint_settings(pixmap, ir, ink, s),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    // 分隔线
    rounded_rect(
        pixmap,
        SelRect {
            x: inner_x,
            y: ly.divider_y,
            w: inner_w,
            h: 1,
        },
        0.0,
        p.divider,
        None,
    );

    render_content::paint_content(pixmap, view, ly);

    // ── 复制成功提示：底部左侧「已复制」胶囊，定时器到期清除 ──
    if view.copied.is_some()
        && let Some((_, footer)) = ly.fixed_buttons.iter().find(|(a, _)| *a == Action::Settings)
    {
        let label = EK::SelPopupCopied.text();
        let size = layout::FOOTER_FONT_DIP * s;
        let spec = FontSpec {
            bold: true,
            ..FontSpec::new(size)
        };
        let (tw, th) = dwrite::measure(label, &spec);
        let pad_x = (10.0 * s).round().max(4.0);
        let pill_h = (22.0 * s).round().max(14.0) as i32;
        let pill_w = (tw + pad_x * 2.0).ceil() as i32;
        let pill = SelRect {
            x: inner_x,
            y: footer.y + (footer.h - pill_h) / 2,
            w: pill_w,
            h: pill_h,
        };
        let rgb = view.dot_rgb;
        let alpha = if is_dark(p) { 56 } else { 30 };
        rounded_rect(pixmap, pill, pill_h as f32 / 2.0, [rgb[0], rgb[1], rgb[2], alpha], None);
        draw_text(
            pixmap,
            pill.x as f32 + pad_x,
            pill.y as f32 + (pill_h as f32 - th) / 2.0,
            label,
            size,
            true,
            p.text,
            None,
        );
    }

    let vp = ly.viewport;
    // 滚动条（仅在内容超过最大高度时出现）
    if ly.max_scroll > 0.5 {
        let track_w = (4.0 * s).round().max(2.0) as i32;
        let x = ly.card.x + ly.card.w - (layout::PAD_DIP * 0.5 * s).round() as i32 - track_w;
        let top = vp.y + (4.0 * s) as i32;
        let bottom = vp.y + vp.h - (4.0 * s) as i32;
        let track_h = (bottom - top).max(1);
        rounded_rect(
            pixmap,
            SelRect {
                x,
                y: top,
                w: track_w,
                h: track_h,
            },
            track_w as f32 / 2.0,
            [128, 128, 128, 36],
            None,
        );
        let ratio = (vp.h as f32 / (vp.h as f32 + ly.max_scroll)).clamp(0.08, 1.0);
        let thumb_h = ((track_h as f32) * ratio).round().max(16.0 * s) as i32;
        let thumb_h = thumb_h.min(track_h);
        let travel = (track_h - thumb_h).max(0) as f32;
        let ty = top + (travel * (view.scroll / ly.max_scroll).clamp(0.0, 1.0)).round() as i32;
        let thumb_color = if is_dark(p) { [255, 255, 255, 90] } else { [0, 0, 0, 76] };
        rounded_rect(
            pixmap,
            SelRect {
                x,
                y: ty,
                w: track_w,
                h: thumb_h,
            },
            track_w as f32 / 2.0,
            thumb_color,
            None,
        );
    }
}
