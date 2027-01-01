// SPDX-License-Identifier: GPL-3.0-only
//! 翻译错误类型与配置字段错误（ADR 0069）。

use std::fmt;

/// 翻译配置的字段级校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldError {
    BaseUrlNotHttps,
    TargetLanguageEmpty,
    UnsupportedSourceLanguage,
    UnsupportedTargetLanguage,
    ModelEmpty,
    ApiKeyMissing,
    TimeoutOutOfRange,
    TemplateEmpty,
    PointerEmpty,
    HeaderNameInvalid,
    HeaderValueInvalid,
    HeaderDuplicate(String),
    UnknownPlaceholder(String),
    TemplateInvalidJson,
    TemplateNotObject,
    ModelPlaceholderWithoutModel,
    ApiKeyPlaceholderWithoutKey,
}

impl FieldError {
    /// 配置字段名（稳定技术标识，界面文案由 i18n 映射）。
    pub fn field(&self) -> &'static str {
        match self {
            Self::BaseUrlNotHttps => "base_url",
            Self::TargetLanguageEmpty => "target_language",
            Self::UnsupportedSourceLanguage => "source_language",
            Self::UnsupportedTargetLanguage => "target_language",
            Self::ModelEmpty | Self::ModelPlaceholderWithoutModel => "model",
            Self::ApiKeyMissing | Self::ApiKeyPlaceholderWithoutKey => "api_key",
            Self::TimeoutOutOfRange => "timeout_secs",
            Self::TemplateEmpty | Self::TemplateInvalidJson | Self::TemplateNotObject | Self::UnknownPlaceholder(_) => {
                "request_template"
            }
            Self::PointerEmpty => "response_pointer",
            Self::HeaderNameInvalid | Self::HeaderValueInvalid | Self::HeaderDuplicate(_) => "headers",
        }
    }
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BaseUrlNotHttps => f.write_str("base URL must use https://"),
            Self::TargetLanguageEmpty => f.write_str("target language is required"),
            Self::UnsupportedSourceLanguage => f.write_str("Doubao source language is unsupported"),
            Self::UnsupportedTargetLanguage => f.write_str("Doubao target language is unsupported"),
            Self::ModelEmpty => f.write_str("model is required"),
            Self::ApiKeyMissing => f.write_str("API key is not saved"),
            Self::TimeoutOutOfRange => f.write_str("timeout must be between 5 and 120 seconds"),
            Self::TemplateEmpty => f.write_str("request template is required"),
            Self::PointerEmpty => f.write_str("response pointer is required"),
            Self::HeaderNameInvalid => f.write_str("invalid request header name"),
            Self::HeaderValueInvalid => f.write_str("invalid request header value"),
            Self::HeaderDuplicate(name) => write!(f, "duplicate request header: {name}"),
            Self::UnknownPlaceholder(name) => write!(f, "unknown placeholder: {name}"),
            Self::TemplateInvalidJson => f.write_str("rendered request template is not valid JSON"),
            Self::TemplateNotObject => f.write_str("rendered request template must be a JSON object"),
            Self::ModelPlaceholderWithoutModel => f.write_str("template references model but model is empty"),
            Self::ApiKeyPlaceholderWithoutKey => {
                f.write_str("template or headers reference API key but it is not saved")
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DoubaoFailure {
    RateLimited,
    Language,
    Request,
    Service,
}

/// 翻译执行错误。只携带类别、状态码等非敏感信息，不包含请求头、密钥、源文本或响应体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateError {
    Doubao { kind: DoubaoFailure, code: i64 },
    Config(FieldError),
    Network,
    Timeout,
    Cancelled,
    Http(u16),
    Redirect(u16),
    ResponseTooLarge,
    InvalidUtf8,
    InvalidJson,
    InvalidPointer,
    MissingTranslation,
    EmptyTranslation,
    ImageEncode,
    SourceTextRequired,
}

impl TranslateError {
    pub fn doubao_title(&self) -> &'static str {
        use crate::i18n::{ExtraSettingsKey as E, OverlayKey as O};
        match self {
            Self::Config(FieldError::UnsupportedSourceLanguage) => E::TransErrSourceUnsupported.text(),
            Self::Config(FieldError::UnsupportedTargetLanguage) => E::TransErrTargetUnsupported.text(),
            Self::Doubao {
                kind: DoubaoFailure::Language,
                ..
            } => E::TransErrTargetUnsupported.text(),
            Self::Doubao {
                kind: DoubaoFailure::Request,
                ..
            } => E::TransDoubaoRequestError.text(),
            Self::Doubao {
                kind: DoubaoFailure::RateLimited,
                ..
            }
            | Self::Http(429) => O::OcrErrorRateLimited.text(),
            Self::Timeout => O::OcrTimeout.text(),
            Self::Network => O::OcrErrorNetwork.text(),
            Self::EmptyTranslation => O::OcrErrorEmptyTranslation.text(),
            Self::InvalidUtf8 | Self::InvalidJson | Self::MissingTranslation | Self::InvalidPointer => {
                O::OcrErrorResponseInvalid.text()
            }
            _ => O::OcrErrorServer.text(),
        }
    }

    pub fn retryable(&self) -> bool {
        !matches!(self, Self::Config(_))
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Http(status) | Self::Redirect(status) => Some(*status),
            _ => None,
        }
    }

    /// 可写入日志 / 详情的脱敏文本。
    pub fn sanitized_detail(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for TranslateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "translation configuration error: {error}"),
            Self::Doubao { kind, code } => write!(f, "Doubao translation {kind:?} (code {code})"),
            Self::Network => f.write_str("translation network error"),
            Self::Timeout => f.write_str("translation timed out"),
            Self::Cancelled => f.write_str("translation cancelled"),
            Self::Http(status) => write!(f, "translation service returned HTTP {status}"),
            Self::Redirect(status) => write!(f, "translation service returned redirect HTTP {status}"),
            Self::ResponseTooLarge => f.write_str("translation response exceeds 1 MiB"),
            Self::InvalidUtf8 => f.write_str("translation response is not valid UTF-8"),
            Self::InvalidJson => f.write_str("translation response is not valid JSON"),
            Self::InvalidPointer => f.write_str("translation response pointer is invalid"),
            Self::MissingTranslation => f.write_str("translation response has no valid text"),
            Self::EmptyTranslation => f.write_str("translation response text is empty"),
            Self::ImageEncode => f.write_str("translation image could not be encoded"),
            Self::SourceTextRequired => f.write_str("local OCR text is required for text translation"),
        }
    }
}

impl std::error::Error for TranslateError {}

impl From<FieldError> for TranslateError {
    fn from(value: FieldError) -> Self {
        Self::Config(value)
    }
}
