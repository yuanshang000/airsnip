// SPDX-License-Identifier: GPL-3.0-only
//! 翻译卡片头部绘制：标题、目标语言下拉与完成态「复制译文」按钮。

use tiny_skia::Pixmap;

use crate::i18n::OverlayKey;
use crate::ocr::result_buttons::{button_width, draw_button};
use crate::ocr::result_header::header_label;
use crate::ocr::result_lang_menu::{self, LangMenuView};
use crate::ocr::result_style::{CARD_HEADER_H, CARD_INSET, scaled, translation_ink};
use crate::ocr::result_unified_model::{TransPanelBody, UnifiedPaintModel};
use crate::ocr::window_ui::{Button, WindowAction};
use crate::overlay::geometry::SelRect;
use crate::theme::Palette;

/// 绘制译文卡片头部，返回目标语言下拉的矩形（供展开列表定位）。
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    pixmap: &mut Pixmap,
    trans: SelRect,
    model: &UnifiedPaintModel,
    scale: f32,
    p: &Palette,
    hover: Option<WindowAction>,
    lang_menu: LangMenuView,
    buttons: &mut Vec<Button>,
) -> SelRect {
    let trans_title_end = header_label(
        pixmap,
        trans,
        OverlayKey::OcrTranslationTitle.text(),
        scale,
        translation_ink(p),
    );
    let trans_center_y = trans.y + scaled(CARD_HEADER_H / 2.0, scale);
    let lang_name = model.target_language.as_str();
    let lang_w = result_lang_menu::trigger_width(lang_name, scale);
    let lang_h = scaled(30.0, scale);
    let lang_rect = SelRect {
        x: trans_title_end + scaled(8.0, scale),
        y: trans_center_y - lang_h / 2,
        w: lang_w,
        h: lang_h,
    };
    result_lang_menu::draw_trigger(pixmap, lang_rect, lang_name, lang_menu.open, p, scale);
    buttons.push(Button {
        action: WindowAction::TargetLang,
        rect: lang_rect,
        enabled: true,
    });

    // 完成态在右侧放「复制译文」按钮（邻近译文，明显可见）。
    let header_right = trans.x + trans.w - scaled(CARD_INSET, scale);
    if matches!(&model.trans_body, TransPanelBody::Done(_)) {
        let label = OverlayKey::OcrCopyTranslation.text();
        let bw = button_width(WindowAction::CopyTranslation, label, scale);
        let bh = scaled(28.0, scale).max(22);
        let rect = SelRect {
            x: header_right - bw,
            y: trans_center_y - bh / 2,
            w: bw,
            h: bh,
        };
        if rect.x > lang_rect.x + lang_rect.w + scaled(4.0, scale) {
            draw_button(
                pixmap,
                rect,
                WindowAction::CopyTranslation,
                label,
                true,
                hover == Some(WindowAction::CopyTranslation),
                p,
                scale,
            );
            buttons.push(Button {
                action: WindowAction::CopyTranslation,
                rect,
                enabled: true,
            });
        }
    }

    lang_rect
}

/// 在翻译卡片底部右侧绘制服务类型下拉触发器，返回其矩形（供展开列表定位）。
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_provider_footer(
    pixmap: &mut Pixmap,
    footer: SelRect,
    model: &UnifiedPaintModel,
    open: bool,
    scale: f32,
    p: &Palette,
    buttons: &mut Vec<Button>,
) -> SelRect {
    let provider_w = result_lang_menu::trigger_width(model.provider.as_str(), scale);
    let provider_h = scaled(30.0, scale).min(footer.h.max(1));
    let rect = SelRect {
        x: footer.x + footer.w - provider_w,
        y: footer.y + (footer.h - provider_h) / 2,
        w: provider_w,
        h: provider_h,
    };
    result_lang_menu::draw_trigger(pixmap, rect, model.provider.as_str(), open, p, scale);
    buttons.push(Button {
        action: WindowAction::Provider,
        rect,
        enabled: true,
    });
    rect
}
