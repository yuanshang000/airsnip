// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口展示模型（ADR 0069 / OCR-07、TR-01/13）：把共享状态与当前设置折算成
//! 可绘制快照；原文与翻译状态彼此独立，翻译失败绝不改写原文。

use crate::i18n::{ExtraSettingsKey, OverlayKey};
use crate::ocr::OcrViewState;
use crate::ocr::result_error::{error_key, hint_key};
use crate::ocr::result_state::shared;
use crate::settings::{Config, ProviderKind};
use crate::translate::{FieldError, TranslateError, TranslateViewState};

pub(super) enum OcrBody {
    Loading,
    Text(String),
    Empty,
    NativeImage,
    Error { title: String, hint: String },
}

pub(super) enum TransPanelBody {
    Idle,
    Loading,
    Done(String),
    Cancelled,
    Error {
        title: String,
        detail: Option<String>,
    },
    /// Google 人机验证（ADR 0079）：`can_open` 为假时只展示提示、不提供浏览器入口。
    Verify {
        title: String,
        detail: String,
        can_open: bool,
    },
}

pub(super) struct UnifiedPaintModel {
    pub ocr_body: OcrBody,
    pub edited: bool,
    pub topmost: bool,
    pub ocr_retry: bool,
    pub ocr_settings: bool,
    pub source_present: bool,
    pub translation_enabled: bool,
    pub translate_reason: Option<String>,
    pub trans_body: TransPanelBody,
    pub cancel_translation: bool,
    pub target_language: String,
    /// 目标语言原始代码（下拉选中项与语言表匹配用）。
    pub target_language_code: String,
    pub provider: String,
    pub provider_kind: ProviderKind,
    pub edit_epoch: u64,
}

pub(super) fn build_unified_model() -> Option<UnifiedPaintModel> {
    let state = shared().lock().ok()?;
    let view = state.model.state();
    if !view.is_open() {
        return None;
    }
    let no_text = OverlayKey::OcrTranslateNoText.text().to_string();
    let off = OverlayKey::OcrTranslateOff.text().to_string();
    let full = Config::load();
    let cfg = full.ocr.translation;
    let (ocr_body, ocr_retry, ocr_settings) = match view {
        OcrViewState::Hidden => return None,
        OcrViewState::Loading { .. } => (OcrBody::Loading, false, false),
        OcrViewState::NativeImage { .. } => (OcrBody::NativeImage, false, false),
        OcrViewState::Text { .. } => {
            let text = state
                .edited
                .clone()
                .or_else(|| state.model.source_text().map(str::to_string))
                .unwrap_or_default();
            (OcrBody::Text(text), false, false)
        }
        OcrViewState::Empty { .. } => (OcrBody::Empty, false, false),
        OcrViewState::Error { kind, .. } => (
            OcrBody::Error {
                title: error_key(*kind).text().to_string(),
                hint: hint_key(*kind).text().to_string(),
            },
            !state.ocr_local_error,
            kind.needs_settings(),
        ),
    };
    let native_image = matches!(view, OcrViewState::NativeImage { .. });
    let source_present =
        state.current_source().is_some() || (native_image && cfg.uses_native_image() && state.model.image().is_some());
    let snapshot = state.translation.snapshot();
    let effective = snapshot.map(|s| s.settings.clone()).unwrap_or_else(|| cfg.clone());
    let provider_kind = effective.provider;
    let target_language = effective.target_language.clone();
    let google_hint = effective.google_verify_hint;
    let google_recovery = effective.google_verify_recovery;
    let retry_failed = crate::translate::google_verify::last_retry_failed();
    let translation_enabled = cfg.enabled;
    let translate_reason = if !translation_enabled {
        Some(off)
    } else if !source_present {
        Some(no_text)
    } else {
        None
    };
    let (trans_body, cancel_translation) = match state.translation.state() {
        TranslateViewState::Hidden => (TransPanelBody::Idle, false),
        TranslateViewState::Loading { .. } => (TransPanelBody::Loading, true),
        TranslateViewState::Done { text, .. } => (TransPanelBody::Done(text.clone()), false),
        TranslateViewState::Cancelled { .. } => (TransPanelBody::Cancelled, false),
        TranslateViewState::Error { error, .. } => (
            error_body(
                error,
                google_hint,
                google_recovery,
                retry_failed,
                provider_kind == ProviderKind::GoogleGtx,
            ),
            false,
        ),
    };
    Some(UnifiedPaintModel {
        ocr_body,
        edited: state.edited.is_some(),
        topmost: state.topmost,
        ocr_retry,
        ocr_settings,
        source_present,
        translation_enabled,
        translate_reason,
        trans_body,
        cancel_translation,
        target_language: language_label(&target_language),
        target_language_code: target_language,
        provider: provider_label(provider_kind).to_string(),
        provider_kind,
        edit_epoch: state.edit_epoch,
    })
}

fn error_body(
    error: &TranslateError,
    google_hint: bool,
    google_recovery: bool,
    retry_failed: bool,
    google_provider: bool,
) -> TransPanelBody {
    match error {
        // 识别为 Google 人机验证：给出可操作提示，而不是笼统的 HTTP 302。
        TranslateError::GoogleVerification if google_hint && google_provider => TransPanelBody::Verify {
            title: OverlayKey::OcrErrorGoogleVerify.text().to_string(),
            detail: if retry_failed {
                OverlayKey::OcrErrorGoogleVerifyStill.text().to_string()
            } else {
                OverlayKey::OcrErrorGoogleVerifyHint.text().to_string()
            },
            can_open: google_recovery,
        },
        // 关闭「Google 验证提示」后恢复原有错误展示流程。
        TranslateError::GoogleVerification => TransPanelBody::Error {
            title: format!("{} (HTTP 302)", OverlayKey::OcrErrorHttp.text()),
            detail: None,
        },
        TranslateError::Config(field) => TransPanelBody::Error {
            title: field_reason(field),
            detail: Some(OverlayKey::OcrHintTranslationConfig.text().to_string()),
        },
        TranslateError::Timeout => simple(OverlayKey::OcrTimeout),
        TranslateError::Cancelled => TransPanelBody::Cancelled,
        TranslateError::Network => simple(OverlayKey::OcrErrorNetwork),
        TranslateError::Tls => simple(OverlayKey::OcrErrorTls),
        TranslateError::Http(429) if google_hint && google_provider => TransPanelBody::Error {
            title: OverlayKey::OcrErrorRateLimited.text().to_string(),
            detail: Some(OverlayKey::OcrErrorRateLimitVerifyHint.text().to_string()),
        },
        TranslateError::Http(429) => simple(OverlayKey::OcrErrorRateLimited),
        TranslateError::Http(500..=599) => simple(OverlayKey::OcrErrorServer),
        TranslateError::Http(status) | TranslateError::Redirect(status) => TransPanelBody::Error {
            title: format!("{} (HTTP {status})", OverlayKey::OcrErrorHttp.text()),
            detail: None,
        },
        TranslateError::ResponseTooLarge => simple(OverlayKey::OcrErrorResponseTooLarge),
        TranslateError::EmptyTranslation => simple(OverlayKey::OcrErrorEmptyTranslation),
        TranslateError::InvalidUtf8
        | TranslateError::InvalidJson
        | TranslateError::InvalidPointer
        | TranslateError::MissingTranslation => simple(OverlayKey::OcrErrorResponseInvalid),
        TranslateError::ImageEncode => simple(OverlayKey::OcrErrorInvalidImage),
    }
}

fn simple(key: OverlayKey) -> TransPanelBody {
    TransPanelBody::Error {
        title: key.text().to_string(),
        detail: None,
    }
}

pub(super) fn provider_label(provider: ProviderKind) -> &'static str {
    use ExtraSettingsKey as EK;
    match provider {
        ProviderKind::OpenAiCompatible => EK::TransProviderOpenAi.text(),
        ProviderKind::CustomRest => EK::TransProviderCustom.text(),
        ProviderKind::GoogleGtx => EK::TransProviderGoogle.text(),
        ProviderKind::BingWeb => EK::TransProviderBing.text(),
        ProviderKind::IndexTranslate => EK::TransProviderIndex.text(),
    }
}

fn language_label(code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("auto-detect") {
        return OverlayKey::OcrLangAuto.text().to_string();
    }
    // 语言表内的代码按当前界面语言显示本地化名称（与设置页下拉一致）；未知代码原样显示
    crate::translate::languages::display_name(trimmed)
}

fn field_reason(field: &FieldError) -> String {
    let key = match field {
        FieldError::BaseUrlNotHttps => OverlayKey::OcrFieldBaseUrl,
        FieldError::TargetLanguageEmpty => OverlayKey::OcrFieldTargetLanguage,
        FieldError::ModelEmpty | FieldError::ModelPlaceholderWithoutModel => OverlayKey::OcrFieldModel,
        FieldError::ApiKeyMissing | FieldError::ApiKeyPlaceholderWithoutKey => OverlayKey::OcrFieldApiKey,
        FieldError::TimeoutOutOfRange => OverlayKey::OcrFieldTimeout,
        FieldError::TemplateEmpty
        | FieldError::TemplateInvalidJson
        | FieldError::TemplateNotObject
        | FieldError::UnknownPlaceholder(_) => OverlayKey::OcrFieldTemplate,
        FieldError::PointerEmpty => OverlayKey::OcrFieldPointer,
        FieldError::HeaderNameInvalid | FieldError::HeaderValueInvalid | FieldError::HeaderDuplicate(_) => {
            OverlayKey::OcrFieldHeaders
        }
    };
    key.text().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn title(error: &TranslateError) -> String {
        match error_body(error, true, true, false, false) {
            TransPanelBody::Error { title, .. } => title,
            _ => panic!("expected error body for {error:?}"),
        }
    }

    #[test]
    fn google_verification_has_dedicated_prompt_and_can_be_disabled() {
        match error_body(&TranslateError::GoogleVerification, true, true, false, true) {
            TransPanelBody::Verify {
                title,
                detail,
                can_open,
            } => {
                assert_eq!(title, OverlayKey::OcrErrorGoogleVerify.text());
                assert_eq!(detail, OverlayKey::OcrErrorGoogleVerifyHint.text());
                assert!(can_open);
            }
            _ => panic!("应展示 Google 验证提示"),
        }
        match error_body(&TranslateError::GoogleVerification, true, false, false, true) {
            TransPanelBody::Verify { can_open, .. } => assert!(!can_open, "关闭恢复后不提供浏览器按钮"),
            _ => panic!("应展示 Google 验证提示"),
        }
        match error_body(&TranslateError::GoogleVerification, false, true, false, true) {
            TransPanelBody::Error { title, .. } => assert!(title.contains("HTTP 302")),
            _ => panic!("关闭提示后应回落到原有错误展示"),
        }
        match error_body(&TranslateError::Http(429), true, true, false, true) {
            TransPanelBody::Error { detail, .. } => {
                assert_eq!(detail.as_deref(), Some(OverlayKey::OcrErrorRateLimitVerifyHint.text()))
            }
            _ => panic!("Google 429 应附带验证提示"),
        }
    }

    #[test]
    fn rate_limit_and_server_errors_have_dedicated_localized_titles() {
        assert_eq!(
            title(&TranslateError::Http(429)),
            OverlayKey::OcrErrorRateLimited.text()
        );
        for status in [500u16, 502, 503, 504] {
            assert_eq!(title(&TranslateError::Http(status)), OverlayKey::OcrErrorServer.text());
        }
        assert!(title(&TranslateError::Http(400)).contains("HTTP 400"));
        assert_eq!(title(&TranslateError::Timeout), OverlayKey::OcrTimeout.text());
        assert_eq!(
            title(&TranslateError::EmptyTranslation),
            OverlayKey::OcrErrorEmptyTranslation.text()
        );
        assert_eq!(
            title(&TranslateError::InvalidJson),
            OverlayKey::OcrErrorResponseInvalid.text()
        );
        assert_eq!(
            title(&TranslateError::ImageEncode),
            OverlayKey::OcrErrorInvalidImage.text()
        );
    }
}
