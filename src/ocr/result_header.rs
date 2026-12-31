// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口顶部栏、卡片标题与按钮行（ADR 0069 / OCR-06/07、TR-01/13）。

use tiny_skia::Pixmap;

use crate::i18n::OverlayKey;
use crate::ocr::result_buttons::{draw_button, draw_tab, draw_titlebar_button, layout_row, titlebar_button_size};
use crate::ocr::result_style::{
    CARD_HEADER_H, CARD_INSET, PAD, TAB_H, TITLE_FONT, accent_ink, draw_label, scaled, text_size, translation_ink,
};
use crate::ocr::result_text::secondary_font;
use crate::ocr::window_ui::{Button, WindowAction};
use crate::overlay::geometry::SelRect;
use crate::theme::Palette;

fn tab_width(label: &str, scale: f32, bold: bool) -> i32 {
    let (tw, _) = text_size(label, secondary_font(scale), bold);
    (tw + 28.0 * scale).round().max(72.0 * scale) as i32
}

pub(super) fn footer_area(area: SelRect, scale: f32) -> SelRect {
    let h = scaled(30.0, scale).max(22).min(area.h.max(1));
    SelRect {
        x: area.x,
        y: area.y + (area.h - h) / 2,
        w: area.w,
        h,
    }
}

pub(super) fn header_label(pixmap: &mut Pixmap, card: SelRect, title: &str, scale: f32, color: [u8; 4]) -> i32 {
    let center_y = card.y + scaled(CARD_HEADER_H / 2.0, scale);
    let size = TITLE_FONT * scale - 3.0 * scale;
    let (lw, lh) = text_size(title, size, true);
    let x = card.x + scaled(CARD_INSET + 4.0, scale);
    draw_label(pixmap, x as f32, center_y as f32 - lh / 2.0, title, size, true, color);
    x + lw as i32
}

/// 顶部无边框标题栏：品牌标识 + 标题 + 「识别结果 / 翻译结果」标签页 + 窗口控制（最小化 / 关闭）。
pub(super) fn paint_header(
    pixmap: &mut Pixmap,
    width: i32,
    scale: f32,
    p: &Palette,
    hover: Option<WindowAction>,
    active_tab: u8,
    buttons: &mut Vec<Button>,
) {
    let pad = scaled(PAD - 2.0, scale).max(10);
    let header_h = scaled(46.0, scale);
    let center_y = pad + header_h / 2;
    let mark = scaled(24.0, scale).max(16);
    crate::overlay::shape::rounded_rect(
        pixmap,
        SelRect {
            x: pad,
            y: center_y - mark / 2,
            w: mark,
            h: mark,
        },
        (7.0 * scale).max(2.0),
        accent_ink(p),
        None,
    );
    let mark_size = (14.0 * scale).max(10.0);
    let (mw, mh) = text_size("A", mark_size, true);
    draw_label(
        pixmap,
        pad as f32 + (mark as f32 - mw) / 2.0,
        center_y as f32 - mh / 2.0,
        "A",
        mark_size,
        true,
        [255, 255, 255, 255],
    );
    let title = OverlayKey::OcrResultWindowTitle.text();
    let title_size = TITLE_FONT * scale - 2.0 * scale;
    let (tw, th) = text_size(title, title_size, true);
    let title_x = pad + mark + scaled(10.0, scale);
    draw_label(
        pixmap,
        title_x as f32,
        center_y as f32 - th / 2.0,
        title,
        title_size,
        true,
        p.text,
    );
    let tab_h = scaled(TAB_H, scale);
    let mut tab_x = title_x + tw as i32 + scaled(18.0, scale);
    for (action, label, active, accent) in [
        (
            WindowAction::TabOcr,
            OverlayKey::OcrResultTitle.text(),
            active_tab == 0,
            accent_ink(p),
        ),
        (
            WindowAction::TabTrans,
            OverlayKey::OcrTranslationTitle.text(),
            active_tab == 1,
            translation_ink(p),
        ),
    ] {
        let w_tab = tab_width(label, scale, active);
        let rect = SelRect {
            x: tab_x,
            y: center_y - tab_h / 2,
            w: w_tab,
            h: tab_h,
        };
        draw_tab(pixmap, rect, label, active, hover == Some(action), accent, p, scale);
        buttons.push(Button {
            action,
            rect,
            enabled: true,
        });
        tab_x += w_tab + scaled(6.0, scale);
    }
    let win = titlebar_button_size(scale);
    let gap = scaled(6.0, scale);
    let close_rect = SelRect {
        x: width - pad - win,
        y: center_y - win / 2,
        w: win,
        h: win,
    };
    let min_rect = SelRect {
        x: close_rect.x - gap - win,
        y: close_rect.y,
        w: win,
        h: win,
    };
    for (action, rect) in [(WindowAction::Minimize, min_rect), (WindowAction::Close, close_rect)] {
        draw_titlebar_button(pixmap, rect, action, hover == Some(action), p, scale);
        buttons.push(Button {
            action,
            rect,
            enabled: true,
        });
    }
}

/// 按按钮动作布局并绘制卡片底部按钮行；返回可点击按钮。
pub(super) fn build_footer(
    pixmap: &mut Pixmap,
    specs: &[(WindowAction, &str, bool)],
    area: SelRect,
    hover: Option<WindowAction>,
    scale: f32,
    p: &Palette,
) -> Vec<Button> {
    let buttons = layout_row(specs, footer_area(area, scale), scale, scaled(30.0, scale));
    for button in &buttons {
        let label = specs
            .iter()
            .find(|(action, _, _)| *action == button.action)
            .map(|(_, label, _)| *label)
            .unwrap_or("");
        draw_button(
            pixmap,
            button.rect,
            button.action,
            label,
            button.enabled,
            hover == Some(button.action),
            p,
            scale,
        );
    }
    buttons
}
