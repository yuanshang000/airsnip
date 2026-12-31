// SPDX-License-Identifier: GPL-3.0-only
//! 翻译卡片绘制：正文段落、滚动条、底部动作按钮与服务类型下拉
//! （ADR 0069 / TR-01/13、ADR 0079 的 Google 人工验证态）。
//! 从 `result_render` 拆出，保持单文件非测试行数 ≤300。

use tiny_skia::Pixmap;

use crate::i18n::OverlayKey;
use crate::ocr::result_header::build_footer;
use crate::ocr::result_lang_menu::LangMenuView;
use crate::ocr::result_layout::CardLayout;
use crate::ocr::result_provider_menu::ProviderMenuView;
use crate::ocr::result_style::{card_fill, scaled, translation_ink};
use crate::ocr::result_text::{body_font, paint_content_segments, secondary_font};
use crate::ocr::result_trans_header;
use crate::ocr::result_unified_model::{TransPanelBody, UnifiedPaintModel};
use crate::ocr::result_widgets::draw_scrollbar;
use crate::ocr::window_ui::{Button, WindowAction};
use crate::overlay::geometry::SelRect;
use crate::theme::Palette;

/// 翻译卡片绘制的输出：两个下拉触发器矩形与正文最大滚动量。
pub(super) struct TransCardOut {
    pub(super) lang_rect: SelRect,
    pub(super) provider_rect: SelRect,
    pub(super) max_scroll: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    pixmap: &mut Pixmap,
    layout: &CardLayout,
    model: &UnifiedPaintModel,
    scale: f32,
    p: &Palette,
    hover: Option<WindowAction>,
    trans_scroll: f32,
    trans_selection: Option<(usize, usize)>,
    lang_menu: LangMenuView,
    provider_menu: ProviderMenuView,
    buttons: &mut Vec<Button>,
) -> TransCardOut {
    let lang_rect = result_trans_header::paint(pixmap, layout.trans, model, scale, p, hover, lang_menu, buttons);

    let mut trans_segments: Vec<(&str, f32, [u8; 4])> = Vec::new();
    match &model.trans_body {
        TransPanelBody::Idle => {
            trans_segments.push((OverlayKey::OcrTranslateHint.text(), body_font(scale), p.text_dim));
            if let Some(reason) = model.translate_reason.as_deref() {
                trans_segments.push((reason, secondary_font(scale), p.text_dim));
            }
        }
        TransPanelBody::Loading => {
            trans_segments.push((OverlayKey::OcrTranslating.text(), body_font(scale), p.text_dim))
        }
        TransPanelBody::Done(text) => trans_segments.push((text, body_font(scale), p.text)),
        TransPanelBody::Cancelled => {
            trans_segments.push((OverlayKey::OcrCancelled.text(), body_font(scale), p.text_dim))
        }
        TransPanelBody::Error { title, detail } => {
            trans_segments.push((title, body_font(scale), p.text));
            if let Some(detail) = detail {
                trans_segments.push((detail, secondary_font(scale), p.text_dim));
            }
        }
        TransPanelBody::Verify { title, detail, .. } => {
            trans_segments.push((title, body_font(scale), p.text));
            trans_segments.push((detail, secondary_font(scale), p.text_dim));
        }
    }
    let trans_ink = translation_ink(p);
    let trans_selection = matches!(&model.trans_body, TransPanelBody::Done(_))
        .then_some(trans_selection)
        .flatten();
    let max_scroll = paint_content_segments(
        pixmap,
        layout.trans_body,
        card_fill(p),
        &trans_segments,
        scale,
        trans_scroll,
        trans_selection,
        [trans_ink[0], trans_ink[1], trans_ink[2], 64],
    );
    draw_scrollbar(
        pixmap,
        layout.trans.x + layout.trans.w - scaled(9.0, scale),
        layout.trans_body.y,
        layout.trans_body.y + layout.trans_body.h,
        trans_scroll,
        max_scroll,
        scale,
        p,
    );

    // 翻译卡片底部：左侧动作按钮，右侧服务类型下拉（与目标语言下拉同款）。
    let footer = layout.trans_footer;
    let provider_rect =
        result_trans_header::paint_provider_footer(pixmap, footer, model, provider_menu.open, scale, p, buttons);
    let mut button_area = footer;
    button_area.w = (button_area.w - provider_rect.w - scaled(8.0, scale)).max(scaled(40.0, scale));
    let can_translate = model.source_present && model.translation_enabled;
    let mut trans_specs: Vec<(WindowAction, &str, bool)> = Vec::new();
    match &model.trans_body {
        TransPanelBody::Idle => {
            trans_specs.push((WindowAction::Translate, OverlayKey::OcrTranslate.text(), can_translate));
            trans_specs.push((WindowAction::Settings, OverlayKey::OcrTranslationSettings.text(), true));
        }
        TransPanelBody::Loading => {
            if model.cancel_translation {
                trans_specs.push((WindowAction::Cancel, OverlayKey::OcrCancel.text(), true));
            }
            trans_specs.push((WindowAction::Settings, OverlayKey::OcrTranslationSettings.text(), true));
        }
        TransPanelBody::Done(_) => {
            trans_specs.push((
                WindowAction::Retranslate,
                OverlayKey::OcrRetranslate.text(),
                can_translate,
            ));
            trans_specs.push((WindowAction::Settings, OverlayKey::OcrTranslationSettings.text(), true));
        }
        TransPanelBody::Cancelled | TransPanelBody::Error { .. } => {
            trans_specs.push((
                WindowAction::Retranslate,
                OverlayKey::OcrRetranslate.text(),
                can_translate,
            ));
            trans_specs.push((WindowAction::Settings, OverlayKey::OcrTranslationSettings.text(), true));
        }
        // Google 人机验证（ADR 0079）：可主动打开浏览器，验证后只手动重试一次。
        TransPanelBody::Verify { can_open, .. } => {
            if *can_open {
                trans_specs.push((
                    WindowAction::GoogleVerifyOpen,
                    OverlayKey::OcrGoogleOpenBrowser.text(),
                    true,
                ));
            }
            trans_specs.push((
                WindowAction::GoogleVerifyRetry,
                OverlayKey::OcrGoogleRetry.text(),
                can_translate,
            ));
        }
    }
    buttons.extend(build_footer(pixmap, &trans_specs, button_area, hover, scale, p));
    TransCardOut {
        lang_rect,
        provider_rect,
        max_scroll,
    }
}
