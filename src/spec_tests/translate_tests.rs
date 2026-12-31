// SPDX-License-Identifier: GPL-3.0-only
//! 翻译配置、请求、HTTP 边界、结果与重试规格测试（TR-01..13）。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ocr::{OcrResultModel, OcrViewState};
use crate::settings::{HeaderEntry, ProviderKind, TranslationSettings};
use crate::translate::{
    FieldError, HttpRequest, HttpResponse, HttpTransport, PointerError, TranslateError, TranslateViewState,
    TranslationBackend, TranslationModel, TranslationRequest, TranslationResult, TranslationToken,
    build_custom_request, build_openai_request, normalize_translation_for_save, parse_translation_response,
    resolve_json_pointer, run_with_timeout, send_translation, validate_translation_settings,
};

use super::support_tests::{custom_settings, ocr_line, openai_settings, temp_dir};

fn request(text: &str) -> TranslationRequest {
    TranslationRequest {
        text: text.to_string(),
        source_language: Some("auto".into()),
        target_language: "zh-Hans".into(),
    }
}

#[test]
fn tr_01_translation_defaults_off_and_never_auto_requests() {
    let defaults = TranslationSettings::default();
    assert!(!defaults.enabled, "翻译默认必须关闭");
    assert_eq!(defaults.provider, ProviderKind::GoogleGtx, "默认使用内置 Google 翻译");

    let mut model = TranslationModel::new();
    assert!(
        model.start("hello".into(), &defaults, true).is_none(),
        "翻译关闭时不得开始请求"
    );
    assert!(!model.is_open());
    assert!(model.snapshot().is_none());

    let mut ocr = OcrResultModel::new();
    let generation = ocr.begin(crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap());
    assert!(ocr.complete(generation, Ok(vec![ocr_line("Hello", 0, 0)])));
    assert!(!ocr.translate_enabled(defaults.enabled), "OCR 成功后按钮可见但禁用");
    let mut off = openai_settings();
    off.enabled = false;
    assert!(model.start("Hello".into(), &off, true).is_none());

    let err_generation = ocr.begin(crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap());
    assert!(ocr.complete(err_generation, Err(crate::ocr::OcrError::WorkerClosed)));
    assert!(!ocr.translate_enabled(true), "OCR 错误态下翻译始终禁用");
}

#[test]
fn tr_02_only_explicit_click_translates_with_snapshot_and_no_duplicate() {
    let settings = openai_settings();
    let mut model = TranslationModel::new();
    assert!(!model.is_open(), "识别完成不得自动打开翻译");

    let (generation, snapshot) = model
        .start("source text".into(), &settings, true)
        .expect("用户点击翻译后应创建请求");
    assert_eq!(snapshot.source_text, "source text");
    assert_eq!(snapshot.settings, settings);
    assert_eq!(model.state(), &TranslateViewState::Loading { generation });
    assert!(model.is_request_in_flight());
    assert!(
        model.start("other".into(), &settings, true).is_none(),
        "请求进行中不得重复触发"
    );

    let mut ocr = OcrResultModel::new();
    let g = ocr.begin(crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap());
    assert!(ocr.complete(g, Ok(vec![ocr_line("source text", 0, 0)])));
    assert!(model.complete(generation, Ok(TranslationResult { text: "译文".into() })));
    assert_eq!(
        model.state(),
        &TranslateViewState::Done {
            generation,
            text: "译文".into()
        }
    );
    assert_eq!(ocr.source_text(), Some("source text"), "翻译不得改写 OCR 源文本");
}

#[test]
fn tr_03_openai_request_and_response_parse() {
    let settings = openai_settings();
    let text = "He said \"hi\"\nline2";
    let rendered = build_openai_request(&settings, &request(text), "sk-secret-key").expect("openai request");
    assert_eq!(rendered.url, "https://api.example.com/v1/chat/completions");
    let header = |name: &str| {
        rendered
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(header("Authorization"), Some("Bearer sk-secret-key"));
    assert!(header("Content-Type").is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json")));
    let body: Value = serde_json::from_slice(&rendered.body).expect("request body json");
    assert_eq!(body["model"], "m");
    let messages = body["messages"].as_array().expect("messages");
    let user = messages
        .iter()
        .find(|message| message["role"] == "user")
        .expect("user message");
    assert_eq!(user["content"], text, "用户消息内容必须与源文本逐字符相同");
    let raw = String::from_utf8_lossy(&rendered.body);
    assert!(raw.contains("zh-Hans"), "请求体应包含目标语言");
    assert!(!raw.contains("sk-secret-key"), "API Key 只应出现在 Authorization 头");
    for forbidden in ["image", "base64", "screenshot", "clipboard", "data:image"] {
        assert!(
            !raw.to_ascii_lowercase().contains(forbidden),
            "请求不得包含 {forbidden}"
        );
    }

    assert_eq!(
        parse_translation_response(
            br#"{"choices":[{"message":{"content":"  \u4f60\u597d  "}}]}"#,
            Some("/choices/0/message/content")
        ),
        Ok("你好".into())
    );
}

#[test]
fn tr_04_custom_rest_headers_template_escaping_and_errors() {
    let settings = custom_settings();
    let nasty = "quote\" back\\ newline\n tab\t ctrl\u{1}";
    let rendered = build_custom_request(&settings, &request(nasty), "sk-key").expect("custom request");
    assert_eq!(rendered.url, settings.base_url);
    let body: Value = serde_json::from_slice(&rendered.body).expect("rendered template is valid JSON");
    assert!(body.is_object(), "模板替换后必须是 JSON 对象");
    assert_eq!(body["model"], "m");
    assert_eq!(body["text"], nasty, "JSON 字符串转义后值必须与输入一致");
    assert_eq!(body["from"], "auto");
    assert_eq!(body["to"], "zh-Hans");
    let header = |name: &str| {
        rendered
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    };
    assert_eq!(header("X-Api-Key"), Some("sk-key"));
    assert!(header("Authorization").is_none(), "未引用时不得额外添加 Authorization");
    for (name, value) in &rendered.headers {
        assert!(!name.contains('\r') && !name.contains('\n'), "请求头名不得含 CR/LF");
        assert!(!value.contains('\r') && !value.contains('\n'), "请求头值不得含 CR/LF");
    }

    let mut bad = custom_settings();
    bad.request_template = r#"{"x":"{{unknown}}"}"#.into();
    assert!(matches!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::UnknownPlaceholder(_))
    ));

    let mut bad = custom_settings();
    bad.headers = vec![HeaderEntry {
        name: "Bad\r\nName".into(),
        value: "x".into(),
    }];
    assert_eq!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::HeaderNameInvalid)
    );

    let mut bad = custom_settings();
    bad.headers = vec![HeaderEntry {
        name: "X-Test".into(),
        value: "line\r\nbreak".into(),
    }];
    assert_eq!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::HeaderValueInvalid)
    );

    let mut bad = custom_settings();
    bad.headers = vec![
        HeaderEntry {
            name: "X-Dup".into(),
            value: "a".into(),
        },
        HeaderEntry {
            name: "X-Dup".into(),
            value: "b".into(),
        },
    ];
    assert_eq!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::HeaderDuplicate("X-Dup".into()))
    );

    let mut bad = custom_settings();
    bad.request_template = r#"{"x":"{{text}}""#.into();
    assert_eq!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::TemplateInvalidJson)
    );

    let mut bad = custom_settings();
    bad.request_template = r#"["{{text}}"]"#.into();
    assert_eq!(
        build_custom_request(&bad, &request("x"), "k"),
        Err(FieldError::TemplateNotObject)
    );
}

#[test]
fn tr_05_response_json_pointer_rfc6901_and_errors() {
    let value: Value = serde_json::json!({
        "data": [{"translation": "  \u{4f60}\u{597d}  "}],
        "a/b": "slash",
        "m~n": "tilde",
        "num": 5,
        "obj": {},
        "arr": [],
        "null": null
    });
    assert_eq!(resolve_json_pointer(&value, "/data/0/translation"), Ok("  你好  "));
    assert_eq!(resolve_json_pointer(&value, "/a~1b"), Ok("slash"));
    assert_eq!(resolve_json_pointer(&value, "/m~0n"), Ok("tilde"));

    assert_eq!(resolve_json_pointer(&value, ""), Err(PointerError::Empty));
    assert_eq!(resolve_json_pointer(&value, "data"), Err(PointerError::NotAbsolute));
    assert_eq!(resolve_json_pointer(&value, "/missing"), Err(PointerError::NotFound));
    for pointer in ["/num", "/obj", "/arr", "/null"] {
        assert_eq!(
            resolve_json_pointer(&value, pointer),
            Err(PointerError::NotString),
            "{pointer}"
        );
    }
    for pointer in ["/a~2b", "/a~"] {
        assert_eq!(
            resolve_json_pointer(&value, pointer),
            Err(PointerError::InvalidEscape),
            "{pointer}"
        );
    }
    assert_eq!(
        parse_translation_response(
            br#"{"data":[{"translation":"  \u4f60\u597d  "}]}"#,
            Some("/data/0/translation")
        ),
        Ok("你好".into())
    );
}

#[test]
fn tr_06_response_format_size_and_empty_errors() {
    let json_pointer = Some("/translation");
    let invalid_json = parse_translation_response(b"{not json", json_pointer).expect_err("bad json");
    assert_eq!(invalid_json, TranslateError::InvalidJson);
    let invalid_utf8 = parse_translation_response(&[0xff, 0xfe, 0xfd], json_pointer).expect_err("bad utf8");
    assert_eq!(invalid_utf8, TranslateError::InvalidUtf8);
    let mut huge = vec![b'a'; 1024 * 1024 + 1];
    let too_large = parse_translation_response(&huge, json_pointer).expect_err("too large");
    assert_eq!(too_large, TranslateError::ResponseTooLarge);
    huge.clear();

    assert_eq!(
        parse_translation_response(br#"{"translation":"   "}"#, json_pointer),
        Err(TranslateError::EmptyTranslation)
    );
    assert_eq!(
        parse_translation_response(br#"{"other":"x"}"#, json_pointer),
        Err(TranslateError::MissingTranslation)
    );
    for error in [invalid_json, invalid_utf8, too_large] {
        let detail = error.sanitized_detail();
        assert!(!detail.contains("not json"), "错误不得回显响应体");
    }
}

struct FakeTransport {
    requests: Mutex<Vec<HttpRequest>>,
    response: Result<HttpResponse, TranslateError>,
}

impl FakeTransport {
    fn new(response: Result<HttpResponse, TranslateError>) -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            response,
        }
    }
}

impl HttpTransport for FakeTransport {
    fn send(&self, request: &HttpRequest, _cancel: &TranslationToken) -> Result<HttpResponse, TranslateError> {
        self.requests.lock().unwrap().push(request.clone());
        self.response.clone()
    }
}

fn assert_no_sensitive_leak(error: &TranslateError) {
    let texts = [error.to_string(), error.sanitized_detail(), format!("{error:?}")];
    for text in texts {
        for secret in [
            "sk-super-secret-key",
            "Authorization",
            "Bearer",
            "X-Custom-Header",
            "secret-header-value",
            "TOP SECRET SOURCE",
            "TOP SECRET RESPONSE",
            "evil.example",
        ] {
            assert!(!text.contains(secret), "错误/日志泄露敏感内容 {secret}: {text}");
        }
    }
}

#[test]
fn tr_07_http_errors_and_redirects_do_not_follow_or_leak_credentials() {
    let http_request = HttpRequest {
        method: crate::translate::HttpMethod::Post,
        url: "https://api.example.com/v1/translate".into(),
        headers: vec![
            ("Authorization".into(), "Bearer sk-super-secret-key".into()),
            ("X-Custom-Header".into(), "secret-header-value".into()),
        ],
        body: b"{\"text\":\"TOP SECRET SOURCE\"}".to_vec(),
        timeout: Duration::from_secs(30),
    };
    let token = TranslationToken::default();
    let body = b"{\"error\":\"TOP SECRET RESPONSE\"}".to_vec();

    for status in [401u16, 403, 429, 500] {
        let transport = FakeTransport::new(Ok(HttpResponse {
            status,
            location: None,
            body: body.clone(),
        }));
        let error = send_translation(&transport, &http_request, &token, None).expect_err("non-2xx must fail");
        assert_eq!(error, TranslateError::Http(status));
        assert!(error.status() == Some(status));
        assert_eq!(transport.requests.lock().unwrap().len(), 1, "不得重试/重发");
        assert_no_sensitive_leak(&error);
    }

    for status in [301u16, 302, 307, 308] {
        let transport = FakeTransport::new(Ok(HttpResponse {
            status,
            location: Some("http://evil.example/steal".into()),
            body: body.clone(),
        }));
        let error = send_translation(&transport, &http_request, &token, None).expect_err("redirect must fail");
        assert_eq!(error, TranslateError::Redirect(status));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "不得跟随重定向向新地址重发");
        assert_eq!(requests[0].url, http_request.url);
        drop(requests);
        assert_no_sensitive_leak(&error);
    }

    let transport = FakeTransport::new(Err(TranslateError::Network));
    let error = send_translation(&transport, &http_request, &token, None).expect_err("network failure");
    assert_eq!(error, TranslateError::Network);
    assert!(error.retryable());
    assert_no_sensitive_leak(&error);
}

#[test]
fn tr_14_google_verification_is_detected_without_following_or_leaking() {
    let http_request = HttpRequest {
        method: crate::translate::HttpMethod::Get,
        url: "https://clients5.google.com/translate_a/t?client=dict-chrome-ex".into(),
        headers: vec![],
        body: Vec::new(),
        timeout: Duration::from_secs(30),
    };
    let token = TranslationToken::default();

    // 302 → Google 官方 /sorry：识别为人工验证，不跟随重定向。
    for location in [
        "https://www.google.com/sorry/index?continue=https://translate.google.com/&q=TOP+SECRET+SOURCE",
        "https://google.com/sorry/",
        "https://consent.google.com/sorry?x=1",
    ] {
        let transport = FakeTransport::new(Ok(HttpResponse {
            status: 302,
            location: Some(location.into()),
            body: Vec::new(),
        }));
        let error = send_translation(&transport, &http_request, &token, None).expect_err("verification");
        assert_eq!(error, TranslateError::GoogleVerification);
        assert!(error.retryable(), "人工验证可手动重试");
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1, "不得跟随重定向");
        assert_eq!(requests[0].url, http_request.url);
        drop(requests);
        let texts = [error.to_string(), error.sanitized_detail(), format!("{error:?}")];
        for text in texts {
            assert!(!text.contains("sorry"), "错误不得携带验证地址：{text}");
            assert!(!text.contains("TOP SECRET"), "错误不得携带源文本：{text}");
        }
    }

    // 其它 3xx（非 Google /sorry）仍保持普通重定向错误。
    for location in [
        Some("https://www.google.com/translate_a/t"),
        Some("https://evil.example/sorry/index"),
        Some("http://www.google.com/sorry/index"),
        Some("https://evilgoogle.com/sorry/index"),
        None,
    ] {
        let transport = FakeTransport::new(Ok(HttpResponse {
            status: 302,
            location: location.map(str::to_string),
            body: Vec::new(),
        }));
        let error = send_translation(&transport, &http_request, &token, None).expect_err("redirect");
        assert_eq!(error, TranslateError::Redirect(302), "location={location:?}");
    }

    // 200 却是验证页 HTML：不得当译文解析。
    let html = b"<!doctype html><html><head><title>https://www.google.com/sorry/index</title></head><body>Our systems have detected unusual traffic. Google</body></html>";
    let transport = FakeTransport::new(Ok(HttpResponse {
        status: 200,
        location: None,
        body: html.to_vec(),
    }));
    let error = send_translation(&transport, &http_request, &token, None).expect_err("html verification");
    assert_eq!(error, TranslateError::GoogleVerification);

    // 正常 JSON 仍可解析。
    let transport = FakeTransport::new(Ok(HttpResponse {
        status: 200,
        location: None,
        body: br#"{"translated":"hi"}"#.to_vec(),
    }));
    let text = send_translation(&transport, &http_request, &token, Some("/translated")).expect("json");
    assert_eq!(text, "hi");

    // 429 仍是限流而不是验证码。
    let transport = FakeTransport::new(Ok(HttpResponse {
        status: 429,
        location: None,
        body: b"Too Many Requests".to_vec(),
    }));
    let error = send_translation(&transport, &http_request, &token, None).expect_err("429");
    assert_eq!(error, TranslateError::Http(429));

    // TLS / 证书握手失败与普通网络错误分开。
    for code in [12037u32, 12038, 12045, 12057, 12157, 12169, 12170, 12175, 12179, 12188] {
        assert_eq!(
            TranslateError::from_winhttp_code(code),
            TranslateError::Tls,
            "code={code}"
        );
    }
    for code in [0u32, 12002, 12007, 12029, 12152] {
        assert_eq!(
            TranslateError::from_winhttp_code(code),
            TranslateError::Network,
            "code={code}"
        );
    }
    assert!(TranslateError::Tls.to_string().contains("TLS"));
    assert!(TranslateError::Tls.retryable());
    let _ = crate::translate::google_verify::verification_url();
}

#[test]
fn tr_15_google_defaults_keep_verification_recovery_switches_compatible() {
    let defaults = TranslationSettings::default();
    assert!(defaults.google_verify_hint, "默认启用验证提示");
    assert!(defaults.google_verify_recovery, "默认允许浏览器验证恢复");
    // 旧配置缺字段时反序列化回落默认（ADR 0047 容错）
    let toml = r#"
enabled = true
provider = "GoogleGtx"
"#;
    let parsed: TranslationSettings = toml::from_str(toml).expect("old config parses");
    assert!(parsed.google_verify_hint);
    assert!(parsed.google_verify_recovery);
    let off = r#"
enabled = true
provider = "GoogleGtx"
google_verify_hint = false
google_verify_recovery = false
"#;
    let parsed: TranslationSettings = toml::from_str(off).expect("flags parse");
    assert!(!parsed.google_verify_hint);
    assert!(!parsed.google_verify_recovery);
}

struct SlowBackend {
    delay: Duration,
    calls: AtomicUsize,
    saw_cancel: AtomicBool,
}

impl TranslationBackend for SlowBackend {
    fn translate(
        &self,
        _request: &TranslationRequest,
        _api_key: &str,
        token: &TranslationToken,
    ) -> Result<TranslationResult, TranslateError> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        let start = Instant::now();
        while start.elapsed() < self.delay {
            if token.is_cancelled() {
                self.saw_cancel.store(true, Ordering::Release);
                return Err(TranslateError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(TranslationResult {
            text: "late translation".into(),
        })
    }
}

#[test]
fn tr_08_timeout_cancels_background_and_late_response_is_ignored() {
    let backend = Arc::new(SlowBackend {
        delay: Duration::from_millis(400),
        calls: AtomicUsize::new(0),
        saw_cancel: AtomicBool::new(false),
    });
    let token = TranslationToken::default();
    let start = Instant::now();
    let result = run_with_timeout(
        Arc::clone(&backend) as Arc<dyn TranslationBackend>,
        request("TOP SECRET SOURCE"),
        "sk-super-secret-key".into(),
        token.clone(),
        Duration::from_millis(30),
    );
    assert_eq!(result, Err(TranslateError::Timeout));
    assert!(
        start.elapsed() < Duration::from_millis(250),
        "超时应尽快返回，不得等待后台请求完成"
    );
    assert!(token.is_cancelled(), "超时后后台令牌必须被取消");
    assert_eq!(backend.calls.load(Ordering::Acquire), 1);
    std::thread::sleep(Duration::from_millis(80));
    assert!(backend.saw_cancel.load(Ordering::Acquire), "后台请求应观察到取消");

    let settings = openai_settings();
    let mut model = TranslationModel::new();
    let (generation, _) = model.start("source".into(), &settings, true).unwrap();
    assert!(model.complete(generation, Err(TranslateError::Timeout)));
    assert!(matches!(
        model.state(),
        TranslateViewState::Error {
            error: TranslateError::Timeout,
            retryable: true,
            ..
        }
    ));
    assert!(
        !model.complete(generation, Ok(TranslationResult { text: "late".into() })),
        "超时后到达的响应绝不能更新窗口"
    );
    assert!(matches!(model.state(), TranslateViewState::Error { .. }));
}

#[test]
fn tr_09_cancel_and_close_ignore_late_results() {
    let settings = openai_settings();
    let mut model = TranslationModel::new();
    let (generation, _) = model.start("source".into(), &settings, true).unwrap();
    assert!(model.cancel(generation));
    assert_eq!(model.state(), &TranslateViewState::Cancelled { generation });
    assert!(!model.is_request_in_flight());
    assert!(
        !model.complete(generation, Ok(TranslationResult { text: "late".into() })),
        "取消后迟到成功不得更新界面"
    );
    assert!(
        !model.complete(generation, Err(TranslateError::Network)),
        "取消后迟到失败不得更新界面"
    );
    assert_eq!(model.state(), &TranslateViewState::Cancelled { generation });

    let (retried, _) = model.retry().expect("已取消后可重试");
    assert!(retried > generation);
    model.close();
    assert_eq!(model.state(), &TranslateViewState::Hidden);
    assert!(!model.is_open());
    assert!(!model.complete(retried, Ok(TranslationResult { text: "late2".into() })));
    assert_eq!(model.state(), &TranslateViewState::Hidden);
}

#[test]
fn tr_10_retry_after_retryable_error_but_config_error_requires_settings() {
    let settings = openai_settings();
    let mut model = TranslationModel::new();
    let (generation, snapshot) = model.start("source".into(), &settings, true).unwrap();
    assert!(model.complete(generation, Err(TranslateError::Network)));
    assert!(matches!(
        model.state(),
        TranslateViewState::Error {
            error: TranslateError::Network,
            retryable: true,
            ..
        }
    ));

    let (retry_generation, retry_snapshot) = model.retry().expect("网络错误应可重试");
    assert!(retry_generation > generation);
    assert_eq!(retry_snapshot, snapshot);
    assert_eq!(
        model.state(),
        &TranslateViewState::Loading {
            generation: retry_generation
        }
    );
    assert!(model.retry().is_none(), "重试进行中不得并发重复请求");
    assert!(model.complete(
        retry_generation,
        Ok(TranslationResult {
            text: "新译文".into()
        })
    ));
    assert_eq!(
        model.state(),
        &TranslateViewState::Done {
            generation: retry_generation,
            text: "新译文".into()
        }
    );

    let mut config_error = TranslationModel::new();
    let (g, _) = config_error.start("source".into(), &settings, true).unwrap();
    assert!(config_error.complete(g, Err(TranslateError::Config(FieldError::TimeoutOutOfRange))));
    assert!(matches!(
        config_error.state(),
        TranslateViewState::Error {
            error: TranslateError::Config(_),
            retryable: false,
            ..
        }
    ));
    assert!(config_error.retry().is_none(), "配置错误必须先到设置修正，不在此重试");
    assert!(matches!(
        config_error.state(),
        TranslateViewState::Error {
            error: TranslateError::Config(_),
            ..
        }
    ));

    let mut no_key = TranslationModel::new();
    assert!(
        no_key.start("source".into(), &settings, false).is_none(),
        "缺少已保存密钥时不得发起请求"
    );
}

#[test]
fn tr_11_new_ocr_invalidates_old_translation_and_only_sends_new_text() {
    let settings = openai_settings();
    let mut translation = TranslationModel::new();
    let (gen_a, snapshot_a) = translation.start("OCR A".into(), &settings, true).unwrap();
    assert_eq!(snapshot_a.source_text, "OCR A");

    let mut ocr = OcrResultModel::new();
    let image = crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
    let gen_b = ocr.begin(image);
    assert!(ocr.complete(gen_b, Ok(vec![ocr_line("OCR B", 0, 0)])));
    assert_eq!(ocr.source_text(), Some("OCR B"));

    translation.invalidate();
    assert!(!translation.is_open(), "新 OCR 使旧翻译立即关闭/重置");
    assert!(
        !translation.complete(gen_a, Ok(TranslationResult { text: "A late".into() })),
        "A 的迟到响应不得显示"
    );
    let (gen_b_translation, snapshot_b) = translation
        .start(ocr.source_text().unwrap().to_string(), &settings, true)
        .expect("B 的结果应可翻译");
    assert_eq!(snapshot_b.source_text, "OCR B");
    assert!(translation.complete(gen_b_translation, Ok(TranslationResult { text: "B 译".into() })));
    assert_eq!(
        translation.state(),
        &TranslateViewState::Done {
            generation: gen_b_translation,
            text: "B 译".into()
        }
    );
}

#[test]
fn tr_12_translation_failure_is_isolated_from_ocr() {
    let dir = temp_dir("tr12");
    let sentinel = dir.join("untouched.txt");
    std::fs::write(&sentinel, b"keep me").unwrap();

    let mut ocr = OcrResultModel::new();
    let image = crate::ocr::RgbImage::new(1, 1, vec![0, 0, 0]).unwrap();
    let g = ocr.begin(image);
    assert!(ocr.complete(g, Ok(vec![ocr_line("原文 exact", 0, 0)])));
    let original_ocr_state = ocr.state().clone();

    let settings = openai_settings();
    let mut translation = TranslationModel::new();
    let (tg, _) = translation.start("原文 exact".into(), &settings, true).unwrap();
    assert!(translation.complete(tg, Err(TranslateError::Timeout)));

    assert!(matches!(translation.state(), TranslateViewState::Error { .. }));
    assert_eq!(ocr.state(), &original_ocr_state, "翻译失败不得改变 OCR 状态");
    assert_eq!(ocr.source_text(), Some("原文 exact"));
    assert!(!matches!(ocr.state(), OcrViewState::Error { .. }));
    assert!(!ocr.is_modal(), "不得因翻译错误弹系统对话框");
    assert_eq!(std::fs::read(&sentinel).unwrap(), b"keep me");
}

fn assert_has_error(errors: &[FieldError], expected: &FieldError) {
    assert!(
        errors.iter().any(|error| error == expected),
        "expected {expected:?}, got {errors:?}"
    );
}

#[test]
fn tr_13_config_validation_boundaries() {
    let valid = openai_settings();
    assert!(
        validate_translation_settings(&valid, true).is_empty(),
        "{:?}",
        validate_translation_settings(&valid, true)
    );

    let mut s = valid.clone();
    s.base_url = "http://example.com".into();
    assert_has_error(&validate_translation_settings(&s, true), &FieldError::BaseUrlNotHttps);

    let mut s = valid.clone();
    s.target_language = "  ".into();
    assert_has_error(
        &validate_translation_settings(&s, true),
        &FieldError::TargetLanguageEmpty,
    );

    let mut s = valid.clone();
    s.model = "  ".into();
    assert_has_error(&validate_translation_settings(&s, true), &FieldError::ModelEmpty);

    assert_has_error(
        &validate_translation_settings(&valid, false),
        &FieldError::ApiKeyMissing,
    );

    for timeout in [4u32, 121] {
        let mut s = valid.clone();
        s.timeout_secs = timeout;
        assert_has_error(&validate_translation_settings(&s, true), &FieldError::TimeoutOutOfRange);
    }
    for timeout in [5u32, 120] {
        let mut s = valid.clone();
        s.timeout_secs = timeout;
        assert!(
            validate_translation_settings(&s, true).is_empty(),
            "timeout {timeout} 应合法"
        );
    }

    let custom = custom_settings();
    assert!(
        validate_translation_settings(&custom, true).is_empty(),
        "{:?}",
        validate_translation_settings(&custom, true)
    );

    let mut s = custom.clone();
    s.request_template.clear();
    assert_has_error(&validate_translation_settings(&s, true), &FieldError::TemplateEmpty);

    let mut s = custom.clone();
    s.response_pointer.clear();
    assert_has_error(&validate_translation_settings(&s, true), &FieldError::PointerEmpty);

    let mut s = custom.clone();
    s.request_template = r#"{"key":"{{api_key}}","text":"{{text}}"}"#.into();
    assert_has_error(
        &validate_translation_settings(&s, false),
        &FieldError::ApiKeyPlaceholderWithoutKey,
    );

    let mut s = custom.clone();
    s.headers = vec![HeaderEntry {
        name: "X-Api-Key".into(),
        value: "{{api_key}}".into(),
    }];
    assert_has_error(
        &validate_translation_settings(&s, false),
        &FieldError::ApiKeyPlaceholderWithoutKey,
    );

    let mut s = custom.clone();
    s.model.clear();
    assert_has_error(
        &validate_translation_settings(&s, true),
        &FieldError::ModelPlaceholderWithoutModel,
    );

    for source in ["auto", "en"] {
        let mut s = valid.clone();
        s.source_language = source.into();
        s.target_language = "ja".into();
        assert!(validate_translation_settings(&s, true).is_empty(), "source {source}");
    }

    let mut save = valid.clone();
    let errors = normalize_translation_for_save(&mut save, true);
    assert!(errors.is_empty());
    assert!(save.enabled, "合法配置应保留 enabled = true");

    let mut bad = valid.clone();
    bad.base_url = "http://example.com".into();
    bad.enabled = true;
    let errors = normalize_translation_for_save(&mut bad, true);
    assert!(!errors.is_empty(), "非法配置保存前必须报字段错误");
    assert!(!bad.enabled, "非法配置必须把翻译开关持久化为关");

    let mut off_bad = valid.clone();
    off_bad.target_language.clear();
    off_bad.enabled = false;
    let errors = normalize_translation_for_save(&mut off_bad, true);
    assert!(!errors.is_empty());
    assert!(!off_bad.enabled);
}
