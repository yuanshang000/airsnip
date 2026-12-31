// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口自绘（ADR 0069 / OCR-06/07、RES-01/02、TR-01/13）。
//! 现代白底 + 蓝紫点缀 + 圆角卡片轻阴影；原文 / 译文两张独立卡片，正文 16px / 次级 15px 起。

use tiny_skia::Pixmap;

use crate::i18n::{Key, OverlayKey};
use crate::ocr::result_header::{build_footer, header_label, paint_header};
use crate::ocr::result_lang_menu::{self, LangMenuView};
use crate::ocr::result_layout::cards;
use crate::ocr::result_style::{
    CARD_HEADER_H, CARD_INSET, accent_ink, draw_card, draw_chip_at, fill_window, scaled, text_size, translation_ink,
};
use crate::ocr::result_text::{body_font, draw_caret, paint_content_segments, secondary_font};
use crate::ocr::result_unified_model::{OcrBody, TransPanelBody, UnifiedPaintModel};
use crate::ocr::result_widgets::draw_scrollbar;
use crate::ocr::window_ui::{Button, PaintOut, WindowAction};
use crate::overlay::geometry::SelRect;
use crate::theme::Palette;

pub(super) const BASE_W: f32 = 760.0;
pub(super) const BASE_H: f32 = 620.0;

pub(super) fn window_size(scale: f32) -> (i32, i32) {
    ((BASE_W * scale).round() as i32, (BASE_H * scale).round() as i32)
}

pub(super) fn min_window_size(scale: f32) -> (i32, i32) {
    (
        ((BASE_W - 160.0) * scale).round() as i32,
        ((BASE_H - 140.0) * scale).round() as i32,
    )
}

fn count_text(n: usize) -> String {
    crate::i18n::t_with(Key::Overlay(OverlayKey::OcrCharCount), &[("n", &n.to_string())])
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_unified(
    pixmap: &mut Pixmap,
    model: &UnifiedPaintModel,
    scale: f32,
    p: &Palette,
    hover: Option<WindowAction>,
    ocr_scroll: f32,
    trans_scroll: f32,
    selection: Option<(usize, usize)>,
    caret: Option<usize>,
    editing: bool,
    active_tab: u8,
    lang_menu: LangMenuView,
) -> PaintOut {
    fill_window(pixmap, p);
    let w = pixmap.width() as i32;
    let h = pixmap.height() as i32;
    let layout = cards(w, h, scale);
    draw_card(pixmap, layout.ocr, scale, p);
    draw_card(pixmap, layout.trans, scale, p);

    let mut buttons: Vec<Button> = Vec::new();
    paint_header(pixmap, w, scale, p, hover, active_tab, &mut buttons);

    // ── 原文卡片 ──
    let ocr_label_end = header_label(pixmap, layout.ocr, OverlayKey::OcrResultTitle.text(), scale, p.text);
    let ocr_center_y = layout.ocr.y + scaled(CARD_HEADER_H / 2.0, scale);
    let mut chip_x = ocr_label_end + scaled(8.0, scale);
    if let OcrBody::Text(text) = &model.ocr_body {
        if model.edited {
            chip_x += draw_chip_at(
                pixmap,
                chip_x,
                ocr_center_y,
                OverlayKey::OcrEdited.text(),
                Some(accent_ink(p)),
                scale,
                p,
            ) + scaled(4.0, scale);
        }
        let count = count_text(text.chars().count());
        let _ = draw_chip_at(pixmap, chip_x, ocr_center_y, &count, None, scale, p);
    } else if matches!(&model.ocr_body, OcrBody::Loading) {
        let _ = draw_chip_at(
            pixmap,
            chip_x,
            ocr_center_y,
            OverlayKey::OcrLoading.text(),
            Some(accent_ink(p)),
            scale,
            p,
        );
    }

    let ocr_text = match &model.ocr_body {
        OcrBody::Text(text) => Some(text.as_str()),
        _ => None,
    };
    let mut ocr_segments: Vec<(&str, f32, [u8; 4])> = Vec::new();
    match &model.ocr_body {
        OcrBody::Loading => ocr_segments.push((OverlayKey::OcrLoading.text(), body_font(scale), p.text_dim)),
        OcrBody::Text(text) => ocr_segments.push((text, body_font(scale), p.text)),
        OcrBody::Empty => ocr_segments.push((OverlayKey::OcrResultEmpty.text(), body_font(scale), p.text)),
        OcrBody::NativeImage => {
            ocr_segments.push((OverlayKey::OcrNativeImageTitle.text(), body_font(scale), p.text));
            ocr_segments.push((OverlayKey::OcrNativeImageHint.text(), secondary_font(scale), p.text_dim));
        }
        OcrBody::Error { title, hint } => {
            ocr_segments.push((title, body_font(scale), p.text));
            if !hint.is_empty() {
                ocr_segments.push((hint, secondary_font(scale), p.text_dim));
            }
        }
    }
    let ink = crate::ocr::result_style::accent_ink(p);
    let highlight = [ink[0], ink[1], ink[2], 64];
    let max_ocr_scroll = paint_content_segments(
        pixmap,
        layout.ocr_body,
        crate::ocr::result_style::card_fill(p),
        &ocr_segments,
        scale,
        ocr_scroll,
        ocr_text.and_then(|_| selection),
        highlight,
    );
    draw_scrollbar(
        pixmap,
        layout.ocr.x + layout.ocr.w - scaled(9.0, scale),
        layout.ocr_body.y,
        layout.ocr_body.y + layout.ocr_body.h,
        ocr_scroll,
        max_ocr_scroll,
        scale,
        p,
    );
    if editing && let (Some(text), Some(index)) = (ocr_text, caret) {
        draw_caret(pixmap, layout.ocr_body, text, index, ocr_scroll, scale, p);
    }
    let text_ok = ocr_text.is_some_and(|t| !t.is_empty());
    let pin_label = if model.topmost {
        OverlayKey::OcrUnpinWindow.text()
    } else {
        OverlayKey::OcrPinWindow.text()
    };
    let mut ocr_specs: Vec<(WindowAction, &str, bool)> = Vec::new();
    if matches!(&model.ocr_body, OcrBody::NativeImage) {
        ocr_specs.push((WindowAction::Pin, pin_label, true));
        if model.ocr_settings {
            ocr_specs.push((WindowAction::Settings, OverlayKey::OcrOpenSettings.text(), true));
        }
    } else if !matches!(&model.ocr_body, OcrBody::Loading) {
        ocr_specs.push((WindowAction::Copy, OverlayKey::OcrCopy.text(), text_ok));
        ocr_specs.push((WindowAction::SelectAll, OverlayKey::OcrSelectAll.text(), text_ok));
        ocr_specs.push((
            WindowAction::RecognizeAgain,
            OverlayKey::OcrRecognizeAgain.text(),
            model.ocr_retry,
        ));
        ocr_specs.push((WindowAction::Pin, pin_label, true));
        if model.ocr_settings {
            ocr_specs.push((WindowAction::Settings, OverlayKey::OcrOpenSettings.text(), true));
        }
    }
    buttons.extend(build_footer(pixmap, &ocr_specs, layout.ocr_footer, hover, scale, p));

    // ── 翻译卡片 ──
    let trans_title_end = header_label(
        pixmap,
        layout.trans,
        OverlayKey::OcrTranslationTitle.text(),
        scale,
        translation_ink(p),
    );
    let trans_center_y = layout.trans.y + scaled(CARD_HEADER_H / 2.0, scale);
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
    let provider = model.provider.as_str();
    let pw = {
        let (tw, _) = text_size(provider, secondary_font(scale), false);
        (tw + 18.0 * scale).round() as i32
    };
    let px = layout.trans.x + layout.trans.w - scaled(CARD_INSET, scale) - pw;
    if px > lang_rect.x + lang_rect.w + scaled(4.0, scale) {
        draw_chip_at(pixmap, px, trans_center_y, provider, Some(translation_ink(p)), scale, p);
    }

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
    }
    let max_trans_scroll = paint_content_segments(
        pixmap,
        layout.trans_body,
        crate::ocr::result_style::card_fill(p),
        &trans_segments,
        scale,
        trans_scroll,
        None,
        [0, 0, 0, 0],
    );
    draw_scrollbar(
        pixmap,
        layout.trans.x + layout.trans.w - scaled(9.0, scale),
        layout.trans_body.y,
        layout.trans_body.y + layout.trans_body.h,
        trans_scroll,
        max_trans_scroll,
        scale,
        p,
    );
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
                WindowAction::CopyTranslation,
                OverlayKey::OcrCopyTranslation.text(),
                true,
            ));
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
    }
    buttons.extend(build_footer(pixmap, &trans_specs, layout.trans_footer, hover, scale, p));

    // 目标语言下拉列表画在所有窗口内容与按钮之上（与设置页下拉同款浮层）
    let lang_menu_geom = lang_menu
        .open
        .then(|| result_lang_menu::paint_list(pixmap, lang_rect, &model.target_language_code, lang_menu, scale, p));

    PaintOut {
        buttons,
        max_ocr_scroll,
        max_trans_scroll,
        ocr_card: layout.ocr,
        trans_card: layout.trans,
        lang_menu: lang_menu_geom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::result_text::{body_font, secondary_font};
    use crate::ocr::result_window_font_sizes;

    fn model(body: OcrBody, trans: TransPanelBody) -> UnifiedPaintModel {
        UnifiedPaintModel {
            ocr_body: body,
            edited: false,
            topmost: false,
            ocr_retry: true,
            ocr_settings: false,
            source_present: true,
            translation_enabled: true,
            translate_reason: None,
            trans_body: trans,
            cancel_translation: false,
            target_language: "简体中文".into(),
            target_language_code: "zh-CN".into(),
            provider: "Google 翻译（GTX）".into(),
            edit_epoch: 0,
        }
    }

    fn render(model: &UnifiedPaintModel) -> PaintOut {
        let scale = 1.0;
        let (w, h) = window_size(scale);
        let mut pixmap = Pixmap::new(w as u32, h as u32).unwrap();
        paint_unified(
            &mut pixmap,
            model,
            scale,
            &crate::theme::LIGHT,
            None,
            0.0,
            0.0,
            None,
            None,
            false,
            0,
            LangMenuView::default(),
        )
    }

    #[test]
    fn fonts_used_meet_minimums() {
        let fonts = result_window_font_sizes();
        assert!(fonts.body >= 16.0);
        assert!(fonts.secondary >= 15.0);
        assert!(body_font(1.0) >= 16.0);
        assert!(secondary_font(1.0) >= 15.0);
    }

    #[test]
    fn text_state_exposes_source_and_translation_actions() {
        let out = render(&model(OcrBody::Text("Hello World".into()), TransPanelBody::Idle));
        let actions: Vec<_> = out.buttons.iter().map(|b| b.action).collect();
        for expected in [
            WindowAction::Copy,
            WindowAction::SelectAll,
            WindowAction::RecognizeAgain,
            WindowAction::Pin,
            WindowAction::Translate,
            WindowAction::Settings,
            WindowAction::TargetLang,
            WindowAction::Close,
            WindowAction::TabOcr,
            WindowAction::TabTrans,
        ] {
            assert!(actions.contains(&expected), "缺少动作 {expected:?}：{actions:?}");
        }
        let translate = out
            .buttons
            .iter()
            .find(|b| b.action == WindowAction::Translate)
            .unwrap();
        assert!(translate.enabled);
    }

    #[test]
    fn done_translation_keeps_source_independent_on_failure() {
        let out = render(&model(
            OcrBody::Text("Hello".into()),
            TransPanelBody::Error {
                title: "网络请求失败".into(),
                detail: None,
            },
        ));
        let actions: Vec<_> = out.buttons.iter().map(|b| b.action).collect();
        assert!(actions.contains(&WindowAction::Copy), "翻译失败不影响原文复制");
        assert!(actions.contains(&WindowAction::Retranslate));
        assert!(actions.contains(&WindowAction::Settings));
        let done = render(&model(
            OcrBody::Text("Hello".into()),
            TransPanelBody::Done("你好".into()),
        ));
        assert!(done.buttons.iter().any(|b| b.action == WindowAction::CopyTranslation));
    }

    #[test]
    fn error_state_exposes_recognize_again_and_settings() {
        let mut m = model(
            OcrBody::Error {
                title: "OCR 组件未安装".into(),
                hint: "请安装".into(),
            },
            TransPanelBody::Idle,
        );
        m.ocr_settings = true;
        m.source_present = false;
        let out = render(&m);
        assert!(out.buttons.iter().any(|b| b.action == WindowAction::RecognizeAgain));
        assert!(out.buttons.iter().any(|b| b.action == WindowAction::Settings));
    }

    #[test]
    fn window_resizes_and_keeps_cards_inside_client() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (sw, sh) = window_size(scale);
            let (mw, mh) = min_window_size(scale);
            assert!(mw < sw && mh < sh, "@{scale}x 最小尺寸应小于默认尺寸");
            let sizes = [
                (sw, sh),
                (mw, mh),
                (mw + 137, mh + 91),
                ((sw as f32 * 1.6) as i32, (sh as f32 * 1.4) as i32),
            ];
            for (w, h) in sizes {
                let layout = cards(w, h, scale);
                assert!(
                    layout.ocr.x >= 0 && layout.ocr.x + layout.ocr.w <= w,
                    "@{scale}x {w}x{h}"
                );
                assert!(
                    layout.trans.x >= 0 && layout.trans.x + layout.trans.w <= w,
                    "@{scale}x {w}x{h}"
                );
                assert!(layout.trans.y + layout.trans.h <= h, "@{scale}x {w}x{h}");
                assert!(layout.ocr.y + layout.ocr.h <= layout.trans.y, "卡片不得重叠");
                assert!(layout.ocr.h >= scaled(150.0, scale).max(120), "@{scale}x OCR 卡片过矮");
                assert!(
                    layout.trans.h >= scaled(150.0, scale).max(120),
                    "@{scale}x 翻译卡片过矮"
                );
                assert!(layout.ocr_body.h > 0 && layout.trans_body.h > 0);
            }
        }
    }

    #[test]
    fn buttons_stay_inside_client_without_overlap_across_dpi_and_resize() {
        let m = model(
            OcrBody::Text("Hello World\nSecond line".into()),
            TransPanelBody::Done("你好，世界".into()),
        );
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (sw, sh) = window_size(scale);
            let (mw, mh) = min_window_size(scale);
            for (w, h) in [(sw, sh), (mw, mh)] {
                let mut pixmap = Pixmap::new(w as u32, h as u32).unwrap();
                let out = paint_unified(
                    &mut pixmap,
                    &m,
                    scale,
                    &crate::theme::LIGHT,
                    None,
                    0.0,
                    0.0,
                    None,
                    None,
                    false,
                    0,
                    LangMenuView::default(),
                );
                for (i, b) in out.buttons.iter().enumerate() {
                    assert!(
                        b.rect.x >= 0 && b.rect.y >= 0 && b.rect.x + b.rect.w <= w && b.rect.y + b.rect.h <= h,
                        "@{scale}x {w}x{h} 按钮越界：{b:?}"
                    );
                    for other in &out.buttons[i + 1..] {
                        let overlap = b.rect.x < other.rect.x + other.rect.w
                            && other.rect.x < b.rect.x + b.rect.w
                            && b.rect.y < other.rect.y + other.rect.h
                            && other.rect.y < b.rect.y + b.rect.h;
                        assert!(!overlap, "@{scale}x {w}x{h} 按钮重叠：{b:?} / {other:?}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "人眼核对用：导出统一结果窗口预览 PNG"]
    fn export_unified_preview_png() {
        let m = model(
            OcrBody::Text("AirSnip 轻截\nRecognize the selected text, edit it if needed, then translate it into the target language.".into()),
            TransPanelBody::Done("AirSnip 轻截\n识别选区文字，按需编辑，然后翻译成目标语言。".into()),
        );
        let mut pixmap = Pixmap::new(760, 620).unwrap();
        let _ = paint_unified(
            &mut pixmap,
            &m,
            1.0,
            &crate::theme::LIGHT,
            None,
            0.0,
            0.0,
            None,
            None,
            false,
            0,
            LangMenuView::default(),
        );
        let path = std::path::PathBuf::from("target/ocr-ui-preview.png");
        pixmap.save_png(&path).expect("save preview");
        println!("preview: {}", path.display());
    }

    #[test]
    fn selection_highlight_and_caret_draw_changes() {
        let scale = 1.0;
        let (w, h) = window_size(scale);
        let m = model(OcrBody::Text("Hello World".into()), TransPanelBody::Idle);
        let mut plain = Pixmap::new(w as u32, h as u32).unwrap();
        let mut edited = Pixmap::new(w as u32, h as u32).unwrap();
        paint_unified(
            &mut plain,
            &m,
            scale,
            &crate::theme::LIGHT,
            None,
            0.0,
            0.0,
            None,
            None,
            false,
            0,
            LangMenuView::default(),
        );
        paint_unified(
            &mut edited,
            &m,
            scale,
            &crate::theme::LIGHT,
            None,
            0.0,
            0.0,
            Some((0, 5)),
            Some(3),
            true,
            0,
            LangMenuView::default(),
        );
        assert_ne!(plain.data(), edited.data());
    }
}
