// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口按钮布局、绘制与图标（ADR 0069 / OCR-06/07、TR-01/13）。

use tiny_skia::Pixmap;

use crate::ocr::result_style::{
    accent_ink, border_of, draw_label, muted_fill, primary_fill_of, scaled, soft_of, text_size, translation_ink,
};
use crate::ocr::window_ui::{Button, WindowAction};
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::icon::{self, Icon};
use crate::render::text::{self as dwrite, FontSpec};
use crate::theme::Palette;

fn action_icon(action: WindowAction) -> Option<Icon> {
    match action {
        WindowAction::Copy | WindowAction::CopyTranslation => Some(Icon::Copy),
        WindowAction::RecognizeAgain | WindowAction::Retranslate => Some(Icon::Undo),
        WindowAction::Close | WindowAction::Cancel => Some(Icon::Cross),
        WindowAction::Translate => Some(Icon::Translate),
        WindowAction::Pin => Some(Icon::Pin),
        WindowAction::Minimize => Some(Icon::Minus),
        _ => None,
    }
}

fn is_translation(action: WindowAction) -> bool {
    matches!(
        action,
        WindowAction::Translate | WindowAction::Retranslate | WindowAction::CopyTranslation | WindowAction::TargetLang
    )
}

fn action_accent(action: WindowAction, p: &Palette) -> [u8; 4] {
    if is_translation(action) {
        translation_ink(p)
    } else {
        accent_ink(p)
    }
}

fn is_primary(action: WindowAction) -> bool {
    matches!(
        action,
        WindowAction::Translate | WindowAction::Retranslate | WindowAction::GoogleVerifyOpen
    )
}

fn is_tinted(action: WindowAction) -> bool {
    matches!(
        action,
        WindowAction::Copy | WindowAction::CopyTranslation | WindowAction::TargetLang
    )
}

pub(super) fn button_font_size(scale: f32) -> f32 {
    crate::translate::translation_window_font_sizes().secondary * scale
}

pub(super) fn button_width(action: WindowAction, label: &str, scale: f32) -> i32 {
    let (tw, _) = dwrite::measure(label, &FontSpec::new(button_font_size(scale)));
    let icon = if action_icon(action).is_some() {
        (17.0 + 6.0) * scale
    } else {
        0.0
    };
    let pad = 12.0 * scale;
    (tw + icon + pad * 2.0).round().max(52.0 * scale) as i32
}

/// 卡片底部按钮行：从左到右紧凑排布，超出时按剩余宽度截断最后一个按钮。
pub(super) fn layout_row(specs: &[(WindowAction, &str, bool)], area: SelRect, scale: f32, height: i32) -> Vec<Button> {
    let h = height.min(area.h.max(1)).max(1);
    let gap = scaled(8.0, scale).max(4);
    let mut x = area.x;
    let mut buttons = Vec::with_capacity(specs.len());
    for (i, (action, label, enabled)) in specs.iter().enumerate() {
        let remaining = area.x + area.w - x;
        if remaining <= 0 {
            break;
        }
        let mut w = button_width(*action, label, scale);
        if i + 1 < specs.len() {
            // 给后续按钮至少留一个图标宽，避免最后一个被完全挤掉。
            let reserve = specs.len().saturating_sub(i + 1) as i32 * (gap + scaled(36.0, scale));
            w = w.min((remaining - reserve).max(scaled(40.0, scale)));
        } else {
            w = w.min(remaining);
        }
        buttons.push(Button {
            action: *action,
            rect: SelRect { x, y: area.y, w, h },
            enabled: *enabled,
        });
        x += w + gap;
    }
    buttons
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_button(
    pixmap: &mut Pixmap,
    rect: SelRect,
    action: WindowAction,
    label: &str,
    enabled: bool,
    hovered: bool,
    p: &Palette,
    scale: f32,
) {
    let accent = action_accent(action, p);
    let primary = is_primary(action) && enabled;
    let (fill, border, ink) = if !enabled {
        (muted_fill(p), None, p.text_dim)
    } else if primary {
        (primary_fill_of(accent, hovered), None, [255, 255, 255, 255])
    } else if hovered {
        (soft_of(accent, p), Some(border_of(accent, p)), accent)
    } else if is_tinted(action) {
        (soft_of(accent, p), None, accent)
    } else {
        (muted_fill(p), None, p.text)
    };
    draw_filled_button(pixmap, rect, action, label, fill, border, ink, primary, scale);
}

#[allow(clippy::too_many_arguments)]
fn draw_filled_button(
    pixmap: &mut Pixmap,
    rect: SelRect,
    action: WindowAction,
    label: &str,
    fill: [u8; 4],
    border: Option<[u8; 4]>,
    ink: [u8; 4],
    bold: bool,
    scale: f32,
) {
    rounded_rect(pixmap, rect, (9.0 * scale).max(2.0), fill, border);
    let size = button_font_size(scale);
    let (tw, th) = text_size(label, size, bold);
    let icon_size = (17.0 * scale).max(12.0);
    let icon = action_icon(action);
    let icon_extra = if icon.is_some() { icon_size + 6.0 * scale } else { 0.0 };
    let start_x = rect.x as f32 + (rect.w as f32 - (tw + icon_extra)) / 2.0;
    let center_y = rect.y as f32 + rect.h as f32 / 2.0;
    if let Some(icon) = icon {
        icon::draw(pixmap, icon, start_x + icon_size / 2.0, center_y, icon_size, ink);
    }
    draw_label(
        pixmap,
        start_x + icon_extra,
        center_y - th / 2.0,
        label,
        size,
        bold,
        ink,
    );
}

/// 标题栏窗口按钮（仅图标）：最小化 / 关闭；关闭按钮悬停为红色柔光。
pub(super) fn titlebar_button_size(scale: f32) -> i32 {
    scaled(30.0, scale).max(22)
}

pub(super) fn draw_titlebar_button(
    pixmap: &mut Pixmap,
    rect: SelRect,
    action: WindowAction,
    hovered: bool,
    p: &Palette,
    scale: f32,
) {
    let close = action == WindowAction::Close;
    let accent = if close {
        if crate::ocr::result_style::is_dark(p) {
            [248, 113, 113, 255]
        } else {
            [220, 38, 38, 255]
        }
    } else {
        accent_ink(p)
    };
    let (fill, ink) = if hovered {
        (soft_of(accent, p), accent)
    } else {
        ([0, 0, 0, 0], p.text_dim)
    };
    rounded_rect(pixmap, rect, (8.0 * scale).max(2.0), fill, None);
    let center_x = rect.x as f32 + rect.w as f32 / 2.0;
    let center_y = rect.y as f32 + rect.h as f32 / 2.0;
    if let Some(icon) = action_icon(action) {
        icon::draw(pixmap, icon, center_x, center_y, (15.0 * scale).max(11.0), ink);
    }
}

/// 顶部标签页：选中态蓝紫填色白字，未选中态透明 + 次级文字。
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_tab(
    pixmap: &mut Pixmap,
    rect: SelRect,
    label: &str,
    active: bool,
    hovered: bool,
    accent: [u8; 4],
    p: &Palette,
    scale: f32,
) {
    let (fill, ink) = if active {
        (accent, [255, 255, 255, 255])
    } else if hovered {
        (soft_of(accent, p), accent)
    } else {
        ([0, 0, 0, 0], p.text_dim)
    };
    rounded_rect(pixmap, rect, rect.h as f32 / 2.0, fill, None);
    let size = button_font_size(scale);
    let (tw, th) = text_size(label, size, active);
    draw_label(
        pixmap,
        rect.x as f32 + (rect.w as f32 - tw) / 2.0,
        rect.y as f32 + (rect.h as f32 - th) / 2.0,
        label,
        size,
        active,
        ink,
    );
}
