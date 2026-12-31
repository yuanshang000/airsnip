// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口几何：两张卡片、正文区与页脚按钮区共用同一套坐标（ADR 0069 / RES-01）。

use crate::ocr::result_style::{CARD_FOOTER_H, CARD_HEADER_H, CARD_INSET, PAD, scaled};
use crate::overlay::geometry::SelRect;

pub(super) const BASE_W: f32 = 760.0;
pub(super) const BASE_H: f32 = 620.0;

pub(super) fn window_size(scale: f32) -> (i32, i32) {
    ((BASE_W * scale).round() as i32, (BASE_H * scale).round() as i32)
}

pub(super) fn min_window_size(scale: f32) -> (i32, i32) {
    (
        ((BASE_W - 100.0) * scale).round() as i32,
        ((BASE_H - 140.0) * scale).round() as i32,
    )
}

#[derive(Clone, Copy)]
pub(super) struct CardLayout {
    pub ocr: SelRect,
    pub trans: SelRect,
    pub ocr_body: SelRect,
    pub trans_body: SelRect,
    pub ocr_footer: SelRect,
    pub trans_footer: SelRect,
}

pub(super) fn cards(w: i32, h: i32, scale: f32) -> CardLayout {
    let pad = scaled(PAD - 2.0, scale).max(10);
    let gap = scaled(10.0, scale).max(6);
    let top = pad + scaled(46.0, scale);
    let bottom = h - pad;
    let available = (bottom - top).max(2);
    let min_card = scaled(150.0, scale).max(120);
    let mut ocr_h = ((available as f32) * 0.46).round() as i32;
    let max_ocr = (available - gap - min_card).max(min_card);
    ocr_h = ocr_h.clamp(min_card.min(max_ocr), max_ocr);
    let trans_h = (available - ocr_h - gap).max(1);
    let card_w = (w - pad * 2).max(1);
    let ocr = SelRect {
        x: pad,
        y: top,
        w: card_w,
        h: ocr_h,
    };
    let trans = SelRect {
        x: pad,
        y: top + ocr_h + gap,
        w: card_w,
        h: trans_h,
    };
    CardLayout {
        ocr,
        trans,
        ocr_body: body_of(ocr, scale),
        trans_body: body_of(trans, scale),
        ocr_footer: footer_of(ocr, scale),
        trans_footer: footer_of(trans, scale),
    }
}

pub(super) fn body_of(card: SelRect, scale: f32) -> SelRect {
    let inset = scaled(CARD_INSET, scale);
    let header = scaled(CARD_HEADER_H, scale);
    let footer = scaled(CARD_FOOTER_H, scale);
    SelRect {
        x: card.x + inset,
        y: card.y + header,
        w: (card.w - inset * 2).max(1),
        h: (card.h - header - footer).max(1),
    }
}

fn footer_of(card: SelRect, scale: f32) -> SelRect {
    let inset = scaled(CARD_INSET, scale);
    let footer = scaled(CARD_FOOTER_H, scale);
    SelRect {
        x: card.x + inset,
        y: card.y + card.h - footer,
        w: (card.w - inset * 2).max(1),
        h: (footer - scaled(4.0, scale)).max(1),
    }
}
