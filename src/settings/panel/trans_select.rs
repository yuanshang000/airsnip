// SPDX-License-Identifier: GPL-3.0-only
//! 翻译设置页下拉选项（Provider / 截图翻译方式 / 目标语言）：候选、当前下标与写回。
//! 从 `savepage::select` 拆出，避免该文件超出单文件规模上限。

use crate::i18n::ExtraSettingsKey as EK;
use crate::settings::{
    INDEX_TRANSLATE_DEFAULT_BASE_URL, INDEX_TRANSLATE_DEFAULT_MODEL, ProviderKind, ScreenshotTranslateMode,
};

use super::Panel;
use super::controls::RowId;

pub(super) fn image_mode_options() -> Vec<&'static str> {
    ScreenshotTranslateMode::ALL
        .iter()
        .map(|mode| match mode {
            ScreenshotTranslateMode::OcrText => EK::TransImageModeOcr.text(),
            ScreenshotTranslateMode::NativeImage => EK::TransImageModeNative.text(),
        })
        .collect()
}

pub(super) fn options(panel: &Panel, id: RowId) -> Option<Vec<&'static str>> {
    match id {
        RowId::TransProvider => Some(super::transpage::provider_options()),
        RowId::TransImageMode => Some(image_mode_options()),
        RowId::TransTargetLang => Some(crate::translate::languages::names_for(
            panel.config.ocr.translation.provider,
        )),
        _ => None,
    }
}

pub(super) fn index(panel: &Panel, id: RowId) -> Option<usize> {
    let settings = &panel.config.ocr.translation;
    match id {
        RowId::TransProvider => Some(super::transpage::provider_index(settings.provider)),
        RowId::TransImageMode => Some(
            ScreenshotTranslateMode::ALL
                .iter()
                .position(|m| *m == settings.screenshot_mode)
                .unwrap_or(0),
        ),
        RowId::TransTargetLang => Some(
            crate::translate::languages::index_for(settings.provider, &settings.target_language).unwrap_or(usize::MAX),
        ),
        _ => None,
    }
}

pub(super) fn apply(panel: &mut Panel, id: RowId, index: usize) -> Option<()> {
    match id {
        RowId::TransProvider => {
            let provider = super::transpage::provider_from_index(index)?;
            if panel.config.ocr.translation.provider != provider {
                panel.config.ocr.translation.provider = provider;
                // 切到 Index-Translate 时预置官方地址与模型，仍可在输入框修改。
                if provider == ProviderKind::IndexTranslate {
                    panel.config.ocr.translation.base_url = INDEX_TRANSLATE_DEFAULT_BASE_URL.to_string();
                    panel.config.ocr.translation.model = INDEX_TRANSLATE_DEFAULT_MODEL.to_string();
                }
                super::trans_test::reset(panel);
            }
            Some(())
        }
        RowId::TransImageMode => {
            let mode = *ScreenshotTranslateMode::ALL.get(index)?;
            if panel.config.ocr.translation.screenshot_mode != mode {
                panel.config.ocr.translation.screenshot_mode = mode;
                super::trans_test::reset(panel);
            }
            Some(())
        }
        RowId::TransTargetLang => {
            let code = *crate::translate::languages::codes_for(panel.config.ocr.translation.provider).get(index)?;
            if panel.config.ocr.translation.target_language != code {
                panel.config.ocr.translation.target_language = code.to_string();
                super::trans_test::reset(panel);
            }
            Some(())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    fn panel() -> Panel {
        Panel::for_test(super::super::controls::Section::Translation, Theme::Dark)
    }

    #[test]
    fn provider_preset_fills_index_defaults_and_image_mode_roundtrips() {
        let mut p = panel();
        let opts = options(&p, RowId::TransProvider).unwrap();
        assert_eq!(opts.len(), ProviderKind::ALL.len());
        let index = super::super::transpage::provider_index(ProviderKind::IndexTranslate);
        assert_eq!(apply(&mut p, RowId::TransProvider, index), Some(()));
        assert_eq!(p.config.ocr.translation.provider, ProviderKind::IndexTranslate);
        assert_eq!(p.config.ocr.translation.base_url, INDEX_TRANSLATE_DEFAULT_BASE_URL);
        assert_eq!(p.config.ocr.translation.model, INDEX_TRANSLATE_DEFAULT_MODEL);

        assert_eq!(image_mode_options().len(), 2);
        assert_eq!(index_option(&p), 0);
        assert_eq!(apply(&mut p, RowId::TransImageMode, 1), Some(()));
        assert_eq!(
            p.config.ocr.translation.screenshot_mode,
            ScreenshotTranslateMode::NativeImage
        );
        assert_eq!(index_option(&p), 1);
        assert_eq!(apply(&mut p, RowId::TransImageMode, 99), None);
    }

    fn index_option(panel: &Panel) -> usize {
        index(panel, RowId::TransImageMode).unwrap()
    }

    #[test]
    fn doubao_language_menu_preserves_unsupported_target_and_other_settings() {
        let mut p = panel();
        p.config.ocr.translation.base_url = "https://existing.invalid".into();
        p.config.ocr.translation.model = "existing-model".into();
        p.config.ocr.translation.target_language = "zh-TW".into();
        let provider = super::super::transpage::provider_index(ProviderKind::DoubaoIme);
        assert_eq!(apply(&mut p, RowId::TransProvider, provider), Some(()));
        assert_eq!(options(&p, RowId::TransTargetLang).unwrap().len(), 31);
        assert_eq!(index(&p, RowId::TransTargetLang), Some(usize::MAX));
        assert_eq!(p.config.ocr.translation.target_language, "zh-TW");
        assert_eq!(p.config.ocr.translation.base_url, "https://existing.invalid");
        assert_eq!(p.config.ocr.translation.model, "existing-model");
        assert!(
            crate::translate::validate_translation_settings(&p.config.ocr.translation, false)
                .contains(&crate::translate::FieldError::UnsupportedTargetLanguage)
        );
        assert_eq!(apply(&mut p, RowId::TransTargetLang, 0), Some(()));
        assert_eq!(p.config.ocr.translation.target_language, "zh");
    }
}
