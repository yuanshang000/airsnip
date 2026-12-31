// SPDX-License-Identifier: GPL-3.0-only
//! 翻译错误类型与配置字段错误（ADR 0069）。

use std::fmt;

/// 翻译配置的字段级校验错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldError {
    BaseUrlNotHttps,
    TargetLanguageEmpty,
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

/// 翻译执行错误。只携带类别、状态码等非敏感信息，不包含请求头、密钥、源文本或响应体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateError {
    Config(FieldError),
    Network,
    /// WinHTTP 报告的 TLS / 证书握手失败（与普通网络错误分开提示）。
    Tls,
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
    /// Google 人机验证（`/sorry` 重定向或验证页 HTML）；验证地址只存在内存，不在错误里携带。
    GoogleVerification,
}

impl TranslateError {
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

    /// WinHTTP 最后错误码 → 错误类别；只区分 TLS / 证书类，其余统一为网络错误。
    pub fn from_winhttp_code(code: u32) -> Self {
        match code {
            12037 | 12038 | 12045 | 12057 | 12157 | 12169 | 12170 | 12175 | 12179 | 12188 => Self::Tls,
            _ => Self::Network,
        }
    }
}

impl fmt::Display for TranslateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "translation configuration error: {error}"),
            Self::Network => f.write_str("translation network error"),
            Self::Tls => f.write_str("translation TLS handshake failed"),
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
            Self::GoogleVerification => f.write_str("google translate requires browser verification"),
        }
    }
}

impl std::error::Error for TranslateError {}

impl From<FieldError> for TranslateError {
    fn from(value: FieldError) -> Self {
        Self::Config(value)
    }
}
