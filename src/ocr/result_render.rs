// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口自绘（ADR 0069 / OCR-06/07、RES-01/02、TR-01/13）。
//! 现代白底 + 蓝紫点缀 + 圆角卡片轻阴影；原文 / 译文两张独立卡片，正文 16px / 次级 15px 起。

use tiny_skia::Pixmap;

use crate::i18n::{Key, OverlayKey};
use crate::ocr::result_header::{build_footer, header_label, paint_header};
use crate::ocr::result_lang_menu::{self, LangMenuView};
use crate::ocr::result_layout::cards;
use crate::ocr::result_provider_menu::{self, ProviderMenuView};
use crate::ocr::result_style::{CARD_HEADER_H, accent_ink, draw_card, draw_chip_at, fill_window, scaled};
use crate::ocr::result_text::{body_font, draw_caret, paint_content_segments, secondary_font};
use crate::ocr::result_toast;
use crate::ocr::result_trans_header;
use crate::ocr::result_unified_model::{OcrBody, TransPanelBody, UnifiedPaintModel};
use crate::ocr::result_widgets::draw_scrollbar;
use crate::ocr::window_ui::{Button, PaintOut, WindowAction};
use crate::theme::Palette;

/// 结果窗口叠加层视图快照：两个下拉菜单的状态与按钮反馈提示。
#[derive(Default)]
pub(super) struct OverlayView {
    pub(super) lang_menu: LangMenuView,
    pub(super) provider_menu: ProviderMenuView,
    pub(super) toast: Option<String>,
    pub(super) trans_selection: Option<(usize, usize)>,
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
    overlay: OverlayView,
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

    // ── 翻译卡片头部（标题、目标语言下拉、复制译文按钮）──
    let lang_rect = result_trans_header::paint(
        pixmap,
        layout.trans,
        model,
        scale,
        p,
        hover,
        overlay.lang_menu,
        &mut buttons,
    );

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
    let trans_ink = crate::ocr::result_style::translation_ink(p);
    let trans_selection = matches!(&model.trans_body, TransPanelBody::Done(_))
        .then_some(overlay.trans_selection)
        .flatten();
    let max_trans_scroll = paint_content_segments(
        pixmap,
        layout.trans_body,
        crate::ocr::result_style::card_fill(p),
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
        max_trans_scroll,
        scale,
        p,
    );
    // 翻译卡片底部：左侧动作按钮，右侧服务类型下拉（与目标语言下拉同款）。
    let footer = layout.trans_footer;
    let provider_rect = result_trans_header::paint_provider_footer(
        pixmap,
        footer,
        model,
        overlay.provider_menu.open,
        scale,
        p,
        &mut buttons,
    );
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
    }
    buttons.extend(build_footer(pixmap, &trans_specs, button_area, hover, scale, p));

    if let Some(text) = overlay.toast.as_deref() {
        result_toast::paint(pixmap, text, scale);
    }
    // 下拉列表画在所有窗口内容与按钮之上（与设置页下拉同款浮层）
    let lang_menu_geom = overlay.lang_menu.open.then(|| {
        result_lang_menu::paint_list(
            pixmap,
            lang_rect,
            &model.target_language_code,
            overlay.lang_menu,
            scale,
            p,
        )
    });
    let provider_menu_geom = overlay.provider_menu.open.then(|| {
        result_provider_menu::paint_list(
            pixmap,
            provider_rect,
            model.provider_kind,
            overlay.provider_menu,
            scale,
            p,
        )
    });

    PaintOut {
        buttons,
        max_ocr_scroll,
        max_trans_scroll,
        ocr_card: layout.ocr,
        trans_card: layout.trans,
        lang_menu: lang_menu_geom,
        provider_menu: provider_menu_geom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::result_layout::{min_window_size, window_size};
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
            provider_kind: crate::settings::ProviderKind::GoogleGtx,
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
            OverlayView::default(),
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
            WindowAction::Provider,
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
                    OverlayView::default(),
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

    /// 服务类型下拉在最长的四语标签与最小窗口下仍须存在且不与头部 / 底部按钮重叠。
    #[test]
    fn provider_dropdown_fits_with_long_localized_labels() {
        use crate::i18n::{ExtraSettingsKey as EK, Key, Lang, text};
        let provider_keys = [
            EK::TransProviderGoogle,
            EK::TransProviderOpenAi,
            EK::TransProviderCustom,
            EK::TransProviderBing,
            EK::TransProviderIndex,
        ];
        for lang in Lang::ALL {
            let longest_target = crate::i18n::target_language_names(lang)
                .iter()
                .max_by_key(|name| name.chars().count())
                .copied()
                .unwrap_or("简体中文");
            // 选字符数最长的服务名做最坏情况绘制检查（完整全量宽度校验在下方）。
            let provider = provider_keys
                .iter()
                .map(|k| text(lang, Key::ExtraSettings(*k)))
                .max_by_key(|name| name.chars().count())
                .unwrap_or("Google Translate (GTX)");
            let mut m = model(
                OcrBody::Text("Hello World".into()),
                TransPanelBody::Done("你好，世界".into()),
            );
            m.provider = provider.to_string();
            m.target_language = longest_target.to_string();
            for scale in [1.0f32, 2.0] {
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
                        OverlayView::default(),
                    );
                    let provider_btn = out
                        .buttons
                        .iter()
                        .find(|b| b.action == WindowAction::Provider)
                        .unwrap_or_else(|| panic!("{lang:?} @{scale}x {w}x{h} 缺少服务下拉：{provider}"));
                    assert!(
                        provider_btn.rect.x >= 0
                            && provider_btn.rect.x + provider_btn.rect.w <= w
                            && provider_btn.rect.w > 0,
                        "{lang:?} @{scale}x {w}x{h} 服务下拉越界：{provider:?} {:?}",
                        provider_btn.rect
                    );
                    for other in &out.buttons {
                        if other.action == WindowAction::Provider {
                            continue;
                        }
                        let overlap = provider_btn.rect.x < other.rect.x + other.rect.w
                            && other.rect.x < provider_btn.rect.x + provider_btn.rect.w
                            && provider_btn.rect.y < other.rect.y + other.rect.h
                            && other.rect.y < provider_btn.rect.y + provider_btn.rect.h;
                        assert!(
                            !overlap,
                            "{lang:?} @{scale}x {w}x{h} 服务下拉「{provider}」与 {:?} 重叠：{:?} / {:?}",
                            other.action, provider_btn.rect, other.rect
                        );
                    }
                }
            }
        }
    }

    /// 四语 × 全部服务 × 三种翻译状态：底部动作按钮与服务下拉的总宽度必须装得下，
    /// 不能靠截断最后一个按钮来腾位置。
    #[test]
    fn translation_footer_fits_every_language_provider_and_state() {
        use crate::i18n::{ExtraSettingsKey as EK, Key, Lang, OverlayKey as OK, text};
        use crate::ocr::result_buttons::button_width;
        let provider_keys = [
            EK::TransProviderGoogle,
            EK::TransProviderOpenAi,
            EK::TransProviderCustom,
            EK::TransProviderBing,
            EK::TransProviderIndex,
        ];
        let footer_w = {
            let (w, h) = min_window_size(1.0);
            cards(w, h, 1.0).trans_footer.w
        };
        for lang in Lang::ALL {
            for pkey in provider_keys {
                let provider = text(lang, Key::ExtraSettings(pkey));
                let pw = result_lang_menu::trigger_width(provider, 1.0);
                let states: [[(WindowAction, &str); 2]; 3] = [
                    [
                        (WindowAction::Translate, text(lang, Key::Overlay(OK::OcrTranslate))),
                        (
                            WindowAction::Settings,
                            text(lang, Key::Overlay(OK::OcrTranslationSettings)),
                        ),
                    ],
                    [
                        (WindowAction::Retranslate, text(lang, Key::Overlay(OK::OcrRetranslate))),
                        (
                            WindowAction::Settings,
                            text(lang, Key::Overlay(OK::OcrTranslationSettings)),
                        ),
                    ],
                    [
                        (WindowAction::Cancel, text(lang, Key::Overlay(OK::OcrCancel))),
                        (
                            WindowAction::Settings,
                            text(lang, Key::Overlay(OK::OcrTranslationSettings)),
                        ),
                    ],
                ];
                for specs in states {
                    let buttons: i32 = specs
                        .iter()
                        .map(|(action, label)| button_width(*action, label, 1.0))
                        .sum();
                    let need = buttons + 8 + pw + 8;
                    assert!(
                        need <= footer_w,
                        "{lang:?}「{provider}」底部按钮+服务下拉宽 {need} 超过最小窗口页脚 {footer_w}",
                    );
                }
            }
        }
    }

    #[test]
    fn toast_changes_rendered_pixels() {
        let m = model(OcrBody::Text("Hello".into()), TransPanelBody::Done("你好".into()));
        let (w, h) = window_size(1.0);
        let mut plain = Pixmap::new(w as u32, h as u32).unwrap();
        let mut with_toast = Pixmap::new(w as u32, h as u32).unwrap();
        let _ = paint_unified(
            &mut plain,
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
            OverlayView::default(),
        );
        let out = OverlayView {
            toast: Some("已复制译文".into()),
            ..OverlayView::default()
        };
        let _ = paint_unified(
            &mut with_toast,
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
            out,
        );
        assert_ne!(plain.data(), with_toast.data(), "提示应实际绘制到窗口上");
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
            OverlayView::default(),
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
            OverlayView::default(),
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
            OverlayView::default(),
        );
        assert_ne!(plain.data(), edited.data());
    }
}
