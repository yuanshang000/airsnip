// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮翻译弹窗的纯布局与定位（ADR 0074）：紧凑卡片、自适应高度、最大高度 60% 工作区、
//! 优先位于选区下方（不足则上方）、水平向左调整并完整夹进当前显示器工作区。

use crate::overlay::geometry::SelRect;
use crate::render::text::{self as dwrite, FontSpec};

use super::state::{Action, Geom};
use super::view::{PopupView, TransKind};

pub(super) const WIDTH_DIP: f32 = 380.0;
pub(super) const MIN_WIDTH_DIP: f32 = 280.0;
pub(super) const MAX_WIDTH_DIP: f32 = 520.0;
pub(super) const PAD_DIP: f32 = 12.0;
pub(super) const RADIUS_DIP: f32 = 12.0;
pub(super) const SHADOW_DIP: f32 = 6.0;
pub(super) const GAP_SELECTION_DIP: f32 = 8.0;
pub(super) const HEADER_H_DIP: f32 = 30.0;
pub(super) const ICON_DIP: f32 = 20.0;
pub(super) const HEADER_BTN_DIP: f32 = 26.0;
pub(super) const SMALL_BTN_DIP: f32 = 22.0;
pub(super) const FOOTER_H_DIP: f32 = 24.0;
pub(super) const FOOTER_BTN_DIP: f32 = 24.0;
pub(super) const BOX_PAD_DIP: f32 = 8.0;
pub(super) const CAPTION_H_DIP: f32 = 20.0;
pub(super) const CAP_GAP_DIP: f32 = 4.0;
pub(super) const BOX_GAP_DIP: f32 = 8.0;
pub(super) const DIV_GAP_DIP: f32 = 5.0;
pub(super) const VIEW_GAP_DIP: f32 = 7.0;
pub(super) const BODY_FONT_DIP: f32 = 14.0;
pub(super) const CAPTION_FONT_DIP: f32 = 13.0;
pub(super) const HEADER_FONT_DIP: f32 = 14.0;
pub(super) const DETAIL_FONT_DIP: f32 = 13.0;
pub(super) const FOOTER_FONT_DIP: f32 = 15.0;
pub(super) const MAX_HEIGHT_RATIO: f32 = 0.60;

#[derive(Debug, Clone)]
pub(super) struct TextLine {
    pub text: String,
    pub size: f32,
    pub y: i32,
    pub dim: bool,
    pub bold: bool,
}

pub(super) struct LayoutOut {
    pub win_w: i32,
    pub win_h: i32,
    pub card: SelRect,
    pub header_y: i32,
    pub divider_y: i32,
    pub viewport: SelRect,
    pub max_scroll: f32,
    pub source_box: SelRect,
    pub trans_box: SelRect,
    pub source_text_x: i32,
    pub source_text_y: i32,
    pub wrap: f32,
    pub trans_text_x: i32,
    pub trans_text_y: i32,
    pub trans_done: bool,
    pub trans_lines: Vec<TextLine>,
    pub fixed_buttons: Vec<(Action, SelRect)>,
    pub content_buttons: Vec<(Action, SelRect)>,
    pub engine_x: i32,
    pub engine_max_w: i32,
    pub icon_rect: SelRect,
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

fn measure_h(text: &str, size: f32, wrap: f32) -> i32 {
    let (_, h) = dwrite::measure_wrapped(text, &FontSpec::new(size), Some(wrap));
    h.ceil().max(1.0) as i32
}

pub(super) fn compute(view: &PopupView) -> LayoutOut {
    let s = view.scale;
    let shadow = px(SHADOW_DIP, s);
    let pad = px(PAD_DIP, s);
    let card_w = view.card_w.max(px(120.0, s));
    let inner_w = (card_w - 2 * pad).max(60);
    let wrap = (inner_w as f32 - (2.0 * BOX_PAD_DIP + 2.0) * s).max(40.0);
    let header_h = px(HEADER_H_DIP, s);
    let footer_h = px(FOOTER_H_DIP, s);
    let box_pad = px(BOX_PAD_DIP, s);
    let cap_h = px(CAPTION_H_DIP, s);
    let cap_gap = px(CAP_GAP_DIP, s);
    let box_gap = px(BOX_GAP_DIP, s);
    let div_gap = px(DIV_GAP_DIP, s);
    let view_gap = px(VIEW_GAP_DIP, s);
    let body = BODY_FONT_DIP * s;

    let source_text_h = measure_h(&view.source, body, wrap);
    let source_box_h = box_pad * 2 + cap_h + cap_gap + source_text_h;

    let raw_lines = super::view::build_trans_lines(view);
    let mut trans_lines = Vec::new();
    let mut y = 0;
    for (text, size, dim, bold) in raw_lines {
        let h = measure_h(&text, size, wrap);
        trans_lines.push(TextLine {
            text,
            size,
            y,
            dim,
            bold,
        });
        y += h + px(3.0, s);
    }
    let trans_text_h = y.saturating_sub(px(3.0, s)).max(1);
    let trans_box_h = box_pad * 2 + cap_h + cap_gap + trans_text_h;

    let source_box = SelRect {
        x: 0,
        y: 0,
        w: inner_w,
        h: source_box_h,
    };
    let trans_box = SelRect {
        x: 0,
        y: source_box_h + box_gap,
        w: inner_w,
        h: trans_box_h,
    };
    let content_h = trans_box.y + trans_box.h;

    let fixed_no_view = pad + header_h + div_gap + 1 + view_gap + view_gap + footer_h + pad;
    let max_card_h = ((view.work_h as f32) * MAX_HEIGHT_RATIO).floor() as i32;
    let max_view_h = (max_card_h - fixed_no_view).max(px(48.0, s));
    let view_h = content_h.min(max_view_h).max(1);
    let card_h = fixed_no_view + view_h;
    let win_w = card_w + 2 * shadow;
    let win_h = card_h + 2 * shadow;
    let max_scroll = (content_h - view_h).max(0) as f32;

    let card = SelRect {
        x: shadow,
        y: shadow,
        w: card_w,
        h: card_h,
    };
    let inner_x = card.x + pad;
    let header_y = card.y + pad;
    let divider_y = header_y + header_h + div_gap;
    let viewport = SelRect {
        x: inner_x,
        y: divider_y + 1 + view_gap,
        w: inner_w,
        h: view_h,
    };
    let card_bottom = card.y + card_h;
    let footer_y = card_bottom - pad - footer_h;

    let source_text_x = box_pad;
    let source_text_y = box_pad + cap_h + cap_gap;
    let trans_text_x = box_pad;
    let trans_text_y = trans_box.y + box_pad + cap_h + cap_gap;
    for line in &mut trans_lines {
        line.y += trans_text_y;
    }

    let mut fixed_buttons = Vec::new();
    let hb = px(HEADER_BTN_DIP, s);
    let hby = header_y + (header_h - hb) / 2;
    let pin = SelRect {
        x: inner_x + inner_w - hb,
        y: hby,
        w: hb,
        h: hb,
    };
    let more = SelRect {
        x: pin.x - px(2.0, s) - hb,
        y: hby,
        w: hb,
        h: hb,
    };
    fixed_buttons.push((Action::Pin, pin));
    fixed_buttons.push((Action::More, more));
    let foot_btn = px(FOOTER_BTN_DIP, s);
    fixed_buttons.push((
        Action::Settings,
        SelRect {
            x: inner_x + inner_w - foot_btn,
            y: footer_y + (footer_h - foot_btn) / 2,
            w: foot_btn,
            h: foot_btn,
        },
    ));

    let mut content_buttons = Vec::new();
    let sm = px(SMALL_BTN_DIP, s);
    let btn_y_in = |bx: SelRect| bx.y + box_pad + (cap_h - sm) / 2;
    let copy_x = inner_w - box_pad - sm;
    let speak_x = copy_x - px(2.0, s) - sm;
    content_buttons.push((
        Action::CopySource,
        SelRect {
            x: copy_x,
            y: btn_y_in(source_box),
            w: sm,
            h: sm,
        },
    ));
    content_buttons.push((
        Action::SpeakSource,
        SelRect {
            x: speak_x,
            y: btn_y_in(source_box),
            w: sm,
            h: sm,
        },
    ));
    content_buttons.push((
        Action::CopyTrans,
        SelRect {
            x: copy_x,
            y: btn_y_in(trans_box),
            w: sm,
            h: sm,
        },
    ));
    content_buttons.push((
        Action::SpeakTrans,
        SelRect {
            x: speak_x,
            y: btn_y_in(trans_box),
            w: sm,
            h: sm,
        },
    ));
    let cap_spec = FontSpec::new(CAPTION_FONT_DIP * s);
    let (tw, _) = dwrite::measure(&format!("{} ▾", view.target_name), &cap_spec);
    let lang_btn_h = cap_h.min(px(24.0, s)).max(1);
    content_buttons.push((
        Action::TargetLang,
        SelRect {
            x: box_pad - px(2.0, s),
            y: trans_box.y + box_pad + (cap_h - lang_btn_h) / 2,
            w: (tw.ceil() as i32 + px(8.0, s)).max(24),
            h: lang_btn_h,
        },
    ));

    let icon_size = px(ICON_DIP, s);
    let icon_rect = SelRect {
        x: inner_x,
        y: header_y + (header_h - icon_size) / 2,
        w: icon_size,
        h: icon_size,
    };
    let engine_x = icon_rect.x + icon_size + px(8.0, s);
    let engine_max_w = (more.x - px(6.0, s) - engine_x).max(40);

    LayoutOut {
        win_w,
        win_h,
        card,
        header_y,
        divider_y,
        viewport,
        max_scroll,
        source_box,
        trans_box,
        source_text_x,
        source_text_y,
        wrap,
        trans_text_x,
        trans_text_y,
        trans_done: matches!(view.trans, TransKind::Done(_)),
        trans_lines,
        fixed_buttons,
        content_buttons,
        engine_x,
        engine_max_w,
        icon_rect,
    }
}

impl LayoutOut {
    pub(super) fn geom(&self) -> Geom {
        Geom {
            viewport: self.viewport,
            trans_box: self.trans_box,
            trans_text_x: self.trans_text_x,
            trans_text_y: self.trans_text_y,
            trans_wrap: self.wrap,
            trans_done: self.trans_done,
            fixed_buttons: self.fixed_buttons.clone(),
            content_buttons: self.content_buttons.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{Theme, palette};

    fn view(source: &str) -> PopupView {
        PopupView {
            source: source.to_string(),
            trans: TransKind::Loading,
            target_name: "简体中文".into(),
            provider: "Google 翻译".into(),
            pinned: false,
            hover: None,
            pressed: None,
            scroll: 0.0,
            selection: None,
            copied: None,
            scale: 1.0,
            palette: palette(Theme::Light),
            dot_rgb: [0xE8, 0x6B, 0x9E],
            card_w: px(WIDTH_DIP, 1.0),
            work_h: 1080,
        }
    }

    #[test]
    fn fonts_are_not_tiny() {
        assert!(BODY_FONT_DIP >= 14.0);
        assert!(HEADER_FONT_DIP >= 14.0);
        assert!(CAPTION_FONT_DIP >= 13.0);
        assert!(DETAIL_FONT_DIP >= 13.0);
    }

    #[test]
    fn short_text_gives_compact_card_without_blank_space() {
        let v = view("hello");
        let ly = compute(&v);
        assert_eq!(ly.max_scroll, 0.0);
        assert!(ly.card.h < 260, "短文本不应留大片空白: h={}", ly.card.h);
        assert_eq!(ly.win_w, v.card_w + 2 * px(SHADOW_DIP, 1.0));
        assert!(ly.win_h == ly.card.h + 2 * px(SHADOW_DIP, 1.0));
    }

    #[test]
    fn long_text_height_is_capped_at_sixty_percent_of_work_area() {
        let long = (0..80)
            .map(|i| format!("line {i} some long translated text that wraps"))
            .collect::<Vec<_>>()
            .join("\n");
        let v = view(&long);
        let ly = compute(&v);
        let cap = (v.work_h as f32 * MAX_HEIGHT_RATIO).floor() as i32;
        assert!(ly.card.h <= cap, "card={} cap={cap}", ly.card.h);
        assert!(ly.max_scroll > 0.0);
    }
}
