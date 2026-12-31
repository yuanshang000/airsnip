// SPDX-License-Identifier: GPL-3.0-only
//! OCR 文本翻译边界：DPAPI 凭据与可插拔 REST Provider。

mod backend;
mod builtin;
mod error;
mod http;
pub mod languages;
mod model;
mod pointer;
mod request;
mod secret;
mod service;
mod validation;
mod winhttp;

pub use backend::RestTranslationBackend;
pub use error::{FieldError, TranslateError};
pub use http::{
    HttpMethod, HttpRequest, HttpResponse, HttpTransport, parse_translation_response, send_request, send_translation,
};
pub use model::{
    TranslateViewState, TranslateWindowFontSizes, TranslationModel, TranslationSnapshot, translation_window_font_sizes,
};
pub use pointer::{PointerError, resolve_json_pointer};
pub use request::{RenderedRequest, build_custom_request, build_openai_request};
pub use secret::{SecretError, SecretStore};
pub use service::{TranslationBackend, TranslationToken, run_with_timeout};
pub use validation::{field_error_key, normalize_translation_for_save, validate_translation_settings};
pub use winhttp::WinHttpTransport;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationRequest {
    pub text: String,
    pub source_language: Option<String>,
    pub target_language: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationResult {
    pub text: String,
}
