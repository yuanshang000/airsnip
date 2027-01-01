// SPDX-License-Identifier: GPL-3.0-only
//! 语音翻译 Provider 回退（ADR 0080 / ADR 0075）：当前 Provider 为内置 Google GTX 时，
//! 若请求失败（网络、超时、HTTP、解析或空译文）自动改用 Bilibili Index-Translate 默认配置
//! 重试一次。仅作用于语音翻译链路，不改变 OCR / 划词翻译的 Provider 行为；回退请求使用
//! 官方默认地址与模型、不携带任何 API Key，不记录原文、译文或响应内容。

use std::sync::Arc;
use std::time::Duration;

use crate::settings::{
    INDEX_TRANSLATE_DEFAULT_BASE_URL, INDEX_TRANSLATE_DEFAULT_MODEL, ProviderKind, ScreenshotTranslateMode,
    TranslationSettings,
};
use crate::translate::{
    HttpTransport, RestTranslationBackend, TranslateError, TranslationRequest, TranslationResult, TranslationToken,
    run_with_timeout,
};

/// 仅 Google GTX 的请求失败（网络、超时、HTTP、解析或空译文）且不是用户取消时需要回退；
/// 配置校验失败回退也不会成功，不触发。
fn should_fallback(settings: &TranslationSettings, error: &TranslateError) -> bool {
    settings.provider == ProviderKind::GoogleGtx
        && !matches!(error, TranslateError::Cancelled | TranslateError::Config(_))
}

/// 构造 Google 失败后的 Index-Translate 回退配置：固定官方默认地址与模型（不继承可能属于
/// 其它 Provider 的 Base URL / 模型 / 请求头），不读取或附带 API Key。
fn index_fallback_settings(settings: &TranslationSettings) -> TranslationSettings {
    let mut fallback = settings.clone();
    fallback.provider = ProviderKind::IndexTranslate;
    fallback.base_url = INDEX_TRANSLATE_DEFAULT_BASE_URL.to_string();
    fallback.model = INDEX_TRANSLATE_DEFAULT_MODEL.to_string();
    fallback.screenshot_mode = ScreenshotTranslateMode::OcrText;
    fallback.headers.clear();
    fallback.request_template.clear();
    fallback.response_pointer.clear();
    fallback.enabled = true;
    fallback
}

/// 执行语音翻译：先按当前设置请求；Google GTX 失败后使用 Index-Translate 默认配置重试一次。
/// 每次尝试使用独立取消令牌，避免 Google 超时置位的令牌导致回退请求被立即取消。
pub(super) fn translate_speech_cancellable(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    api_key: &str,
    transport: Arc<dyn HttpTransport>,
    timeout: Duration,
    token: TranslationToken,
) -> Result<TranslationResult, TranslateError> {
    let primary = run_with_timeout(
        Arc::new(RestTranslationBackend::new(settings.clone(), transport.clone())),
        request.clone(),
        api_key.to_string(),
        token,
        timeout,
    );
    let error = match primary {
        Ok(result) => return Ok(result),
        Err(error) => error,
    };
    if !should_fallback(settings, &error) {
        return Err(error);
    }
    let fallback = index_fallback_settings(settings);
    run_with_timeout(
        Arc::new(RestTranslationBackend::new(fallback, transport)),
        request.clone(),
        String::new(),
        TranslationToken::default(),
        timeout,
    )
}

#[cfg(test)]
fn translate_speech(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    api_key: &str,
    transport: Arc<dyn HttpTransport>,
    timeout: Duration,
) -> Result<TranslationResult, TranslateError> {
    translate_speech_cancellable(
        settings,
        request,
        api_key,
        transport,
        timeout,
        TranslationToken::default(),
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use super::*;
    use crate::settings::INDEX_TRANSLATE_USER_AGENT;
    use crate::translate::{HttpRequest, HttpResponse};

    #[derive(Clone, Copy)]
    enum GoogleMode {
        Ok,
        NetworkError,
        Delay(Duration),
        RateLimitThenServerError,
    }

    struct MockTransport {
        requests: Mutex<Vec<HttpRequest>>,
        google: GoogleMode,
        index_body: Vec<u8>,
        index_status: u16,
    }

    impl MockTransport {
        fn google(mode: GoogleMode, index_body: &[u8]) -> Arc<Self> {
            Arc::new(Self {
                requests: Mutex::new(Vec::new()),
                google: mode,
                index_body: index_body.to_vec(),
                index_status: 200,
            })
        }

        fn failing_index() -> Arc<Self> {
            Arc::new(Self {
                requests: Mutex::new(Vec::new()),
                google: GoogleMode::NetworkError,
                index_body: b"error".to_vec(),
                index_status: 503,
            })
        }
    }

    impl HttpTransport for MockTransport {
        fn send(&self, request: &HttpRequest, _cancel: &TranslationToken) -> Result<HttpResponse, TranslateError> {
            self.requests.lock().unwrap().push(request.clone());
            if request.url.contains("google") {
                let legacy = request.url.contains("translate.googleapis");
                match self.google {
                    GoogleMode::Ok => Ok(HttpResponse {
                        status: 200,
                        location: None,
                        body: br#"[["Hello"]]"#.to_vec(),
                    }),
                    GoogleMode::NetworkError => Err(TranslateError::Network),
                    GoogleMode::Delay(delay) => {
                        std::thread::sleep(delay);
                        Ok(HttpResponse {
                            status: 200,
                            location: None,
                            body: br#"[["Hello"]]"#.to_vec(),
                        })
                    }
                    GoogleMode::RateLimitThenServerError => Ok(HttpResponse {
                        status: if legacy { 500 } else { 429 },
                        location: None,
                        body: b"error".to_vec(),
                    }),
                }
            } else if request.url.contains("bilibili") {
                Ok(HttpResponse {
                    status: self.index_status,
                    location: None,
                    body: self.index_body.clone(),
                })
            } else {
                Err(TranslateError::Network)
            }
        }
    }

    fn google_settings() -> TranslationSettings {
        let mut settings = TranslationSettings::default();
        settings.enabled = true;
        settings.provider = ProviderKind::GoogleGtx;
        settings.target_language = "ja".into();
        settings
    }

    fn speech_request() -> TranslationRequest {
        TranslationRequest {
            text: "Hello".into(),
            source_language: Some("auto".into()),
            target_language: "ja".into(),
        }
    }

    fn run(
        settings: &TranslationSettings,
        transport: Arc<MockTransport>,
        timeout: Duration,
    ) -> Result<TranslationResult, TranslateError> {
        translate_speech(settings, &speech_request(), "sk-legacy-key", transport, timeout)
    }

    #[test]
    fn speech_google_failure_falls_back_to_index_with_official_defaults_and_no_key() {
        let transport = MockTransport::google(
            GoogleMode::NetworkError,
            r#"{"choices":[{"message":{"content":"こんにちは"}}]}"#.as_bytes(),
        );
        let result = run(&google_settings(), transport.clone(), Duration::from_secs(2)).expect("回退应成功");
        assert_eq!(result.text, "こんにちは");

        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "先 Google 再 Index 各一次");
        assert!(requests[0].url.contains("google"));
        let fallback = &requests[1];
        assert_eq!(
            fallback.url, "https://index-translate.bilibili.com/v1/chat/completions",
            "回退固定使用官方默认地址"
        );
        assert!(
            fallback
                .headers
                .iter()
                .any(|(k, v)| k.eq_ignore_ascii_case("User-Agent") && v == INDEX_TRANSLATE_USER_AGENT)
        );
        assert!(
            !fallback
                .headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("Authorization")),
            "回退不得携带旧 API Key"
        );
        let body = String::from_utf8(fallback.body.clone()).unwrap();
        assert!(!body.contains("sk-legacy-key"), "旧密钥不得进入回退请求体");
        let json: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(json["model"], INDEX_TRANSLATE_DEFAULT_MODEL);
        assert_eq!(
            json["messages"][0]["content"],
            "请将以下文本翻译为日语，只输出译文，不要解释：\n\nHello"
        );
    }

    #[test]
    fn speech_google_success_does_not_call_index() {
        let transport = MockTransport::google(
            GoogleMode::Ok,
            r#"{"choices":[{"message":{"content":"不应使用"}}]}"#.as_bytes(),
        );
        let result = run(&google_settings(), transport.clone(), Duration::from_secs(2)).expect("Google 应成功");
        assert_eq!(result.text, "Hello");
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "Google 成功时不得访问 Index");
        assert!(requests[0].url.contains("google"));
    }

    #[test]
    fn speech_google_timeout_uses_fresh_token_for_index_fallback() {
        let transport = MockTransport::google(
            GoogleMode::Delay(Duration::from_millis(250)),
            r#"{"choices":[{"message":{"content":"你好"}}]}"#.as_bytes(),
        );
        let started = Instant::now();
        let result = run(&google_settings(), transport.clone(), Duration::from_millis(60)).expect("超时后应回退成功");
        assert_eq!(result.text, "你好");
        assert!(
            started.elapsed() < Duration::from_millis(220),
            "超时后应立即回退，不能复用已取消令牌"
        );
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].url.contains("bilibili"));
    }

    #[test]
    fn speech_non_google_provider_never_falls_back_to_index_or_google() {
        let mut settings = google_settings();
        settings.provider = ProviderKind::IndexTranslate;
        let transport = MockTransport::failing_index();
        let error = run(&settings, transport.clone(), Duration::from_secs(2)).unwrap_err();
        assert_eq!(error, TranslateError::Http(503));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "Index 失败不得改试其它 Provider");
        assert!(requests[0].url.contains("bilibili"));
    }

    #[test]
    fn speech_doubao_failure_never_uses_another_provider() {
        let mut settings = google_settings();
        settings.provider = ProviderKind::DoubaoIme;
        let transport = MockTransport::failing_index();
        assert_eq!(
            run(&settings, transport.clone(), Duration::from_secs(2)),
            Err(TranslateError::Network)
        );
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url, "https://ime.doubao.com/api/v2/tools/translate");
    }

    #[test]
    fn speech_google_internal_retry_runs_before_index_fallback() {
        let transport = MockTransport::google(
            GoogleMode::RateLimitThenServerError,
            r#"{"choices":[{"message":{"content":"こんにちは"}}]}"#.as_bytes(),
        );
        let result = run(&google_settings(), transport.clone(), Duration::from_secs(2)).expect("回退应成功");
        assert_eq!(result.text, "こんにちは");
        let requests = transport.requests.lock().unwrap();
        let urls: Vec<&str> = requests.iter().map(|r| r.url.as_str()).collect();
        assert_eq!(urls.len(), 3, "Google 主接口 + Google 旧接口 + Index 回退");
        assert!(urls[0].contains("clients5"));
        assert!(urls[1].contains("translate.googleapis"));
        assert!(urls[2].contains("bilibili"));
    }

    #[test]
    fn speech_google_and_index_both_fail_returns_index_error() {
        let transport = MockTransport::failing_index();
        let error = run(&google_settings(), transport.clone(), Duration::from_secs(2)).unwrap_err();
        assert_eq!(error, TranslateError::Http(503));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "Google 失败一次后仍应尝试 Index");
        assert!(requests[1].url.contains("bilibili"));
    }
}
