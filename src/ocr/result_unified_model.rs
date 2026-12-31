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
    Error { title: String, hint: String },
}

pub(super) enum TransPanelBody {
    Idle,
    Loading,
    Done(String),
    Cancelled,
    Error { title: String, detail: Option<String> },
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
    pub provider: String,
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
    let (ocr_body, ocr_retry, ocr_settings) = match view {
        OcrViewState::Hidden => return None,
        OcrViewState::Loading { .. } => (OcrBody::Loading, false, false),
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
    let source_present = state.current_source().is_some();
    let cfg = Config::load().ocr.translation;
    let snapshot = state.translation.snapshot();
    let provider_kind = snapshot.map(|s| s.settings.provider).unwrap_or(cfg.provider);
    let target_language = snapshot
        .map(|s| s.settings.target_language.clone())
        .unwrap_or_else(|| cfg.target_language.clone());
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
        TranslateViewState::Error { error, .. } => (error_body(error), false),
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
        provider: provider_label(provider_kind).to_string(),
        edit_epoch: state.edit_epoch,
    })
}

fn error_body(error: &TranslateError) -> TransPanelBody {
    match error {
        TranslateError::Config(field) => TransPanelBody::Error {
            title: field_reason(field),
            detail: Some(OverlayKey::OcrHintTranslationConfig.text().to_string()),
        },
        TranslateError::Timeout => simple(OverlayKey::OcrTimeout),
        TranslateError::Cancelled => TransPanelBody::Cancelled,
        TranslateError::Network => simple(OverlayKey::OcrErrorNetwork),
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
    }
}

fn simple(key: OverlayKey) -> TransPanelBody {
    TransPanelBody::Error {
        title: key.text().to_string(),
        detail: None,
    }
}

fn provider_label(provider: ProviderKind) -> &'static str {
    use ExtraSettingsKey as EK;
    match provider {
        ProviderKind::OpenAiCompatible => EK::TransProviderOpenAi.text(),
        ProviderKind::CustomRest => EK::TransProviderCustom.text(),
        ProviderKind::GoogleGtx => EK::TransProviderGoogle.text(),
        ProviderKind::BingWeb => EK::TransProviderBing.text(),
    }
}

fn language_label(code: &str) -> String {
    let key = match code.trim().to_ascii_lowercase().as_str() {
        "" | "auto" | "auto-detect" => OverlayKey::OcrLangAuto,
        "zh-hans" | "zh-cn" | "zh_cn" | "zh" => OverlayKey::OcrLangZhHans,
        "zh-hant" | "zh-tw" | "zh_tw" => OverlayKey::OcrLangZhHant,
        "en" | "en-us" | "en-gb" => OverlayKey::OcrLangEn,
        "ja" | "ja-jp" => OverlayKey::OcrLangJa,
        "ko" | "ko-kr" => OverlayKey::OcrLangKo,
        "fr" | "fr-fr" => OverlayKey::OcrLangFr,
        "de" | "de-de" => OverlayKey::OcrLangDe,
        "es" | "es-es" => OverlayKey::OcrLangEs,
        "ru" | "ru-ru" => OverlayKey::OcrLangRu,
        _ => return code.trim().to_string(),
    };
    key.text().to_string()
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
