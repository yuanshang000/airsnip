// SPDX-License-Identifier: GPL-3.0-only
//! Settings driven translation backend using the bounded WinHTTP transport.

use std::sync::Arc;
use std::time::Duration;

use crate::settings::{ProviderKind, TranslationSettings};

use super::{
    HttpRequest, HttpTransport, TranslateError, TranslationBackend, TranslationRequest, TranslationResult,
    TranslationToken, build_custom_request, build_openai_request, send_translation, validate_translation_settings,
};

pub struct RestTranslationBackend {
    settings: TranslationSettings,
    transport: Arc<dyn HttpTransport>,
}

impl RestTranslationBackend {
    pub fn new(settings: TranslationSettings, transport: Arc<dyn HttpTransport>) -> Self {
        Self { settings, transport }
    }
}

impl TranslationBackend for RestTranslationBackend {
    fn translate(
        &self,
        request: &TranslationRequest,
        api_key: &str,
        token: &TranslationToken,
    ) -> Result<TranslationResult, TranslateError> {
        let errors = validate_translation_settings(&self.settings, !api_key.is_empty());
        if let Some(error) = errors.into_iter().next() {
            return Err(TranslateError::Config(error));
        }
        if self.settings.provider.is_builtin() {
            let text = super::builtin::translate_builtin(
                self.settings.provider,
                &self.settings,
                request,
                self.transport.as_ref(),
                token,
            )?;
            return Ok(TranslationResult { text });
        }
        let rendered = match self.settings.provider {
            ProviderKind::OpenAiCompatible => build_openai_request(&self.settings, request, api_key),
            ProviderKind::CustomRest => build_custom_request(&self.settings, request, api_key),
            _ => return Err(TranslateError::Config(super::FieldError::BaseUrlNotHttps)),
        }
        .map_err(TranslateError::Config)?;
        let http_request = HttpRequest {
            method: rendered.method,
            url: rendered.url,
            headers: rendered.headers,
            body: rendered.body,
            timeout: Duration::from_secs(self.settings.timeout_secs as u64),
        };
        let pointer =
            (self.settings.provider == ProviderKind::CustomRest).then_some(self.settings.response_pointer.as_str());
        let text = send_translation(self.transport.as_ref(), &http_request, token, pointer)?;
        Ok(TranslationResult { text })
    }
}
