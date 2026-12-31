// SPDX-License-Identifier: GPL-3.0-only
//! Bilibili Index-Translate 文本 / 原生图片翻译规格测试（ADR 0075）。

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::ocr::{OcrResultModel, OcrViewState, RgbImage};
use crate::settings::{
    Config, INDEX_TRANSLATE_DEFAULT_BASE_URL, INDEX_TRANSLATE_DEFAULT_MODEL, INDEX_TRANSLATE_USER_AGENT, ProviderKind,
    ScreenshotTranslateMode, TranslationSettings,
};
use crate::translate::{
    FieldError, HttpRequest, HttpResponse, HttpTransport, ImageTranslationBackend, RestTranslationBackend,
    TranslateError, TranslateViewState, TranslationBackend, TranslationModel, TranslationRequest, TranslationResult,
    TranslationToken, base64_encode, build_image_prompt, build_index_image_payload, build_index_text_request,
    build_text_prompt, encode_png, parse_index_response, png_data_url, run_with_timeout, strip_thinking,
    validate_translation_settings,
};

const INDEX_BODY: &[u8] = r#"{"choices":[{"message":{"content":"你好"}}]}"#.as_bytes();

fn index_settings() -> TranslationSettings {
    TranslationSettings {
        enabled: true,
        provider: ProviderKind::IndexTranslate,
        source_language: "auto".into(),
        target_language: "zh-CN".into(),
        timeout_secs: 30,
        ..TranslationSettings::default()
    }
}

fn request(source: Option<&str>, target: &str, text: &str) -> TranslationRequest {
    TranslationRequest {
        text: text.into(),
        source_language: source.map(str::to_string),
        target_language: target.into(),
    }
}

fn header<'a>(rendered: &'a crate::translate::RenderedRequest, name: &str) -> Option<&'a str> {
    rendered
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

struct RecordingTransport {
    requests: Mutex<Vec<HttpRequest>>,
    response: Result<HttpResponse, TranslateError>,
}

impl RecordingTransport {
    fn ok(body: &[u8]) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            response: Ok(HttpResponse {
                status: 200,
                location: None,
                body: body.to_vec(),
            }),
        })
    }

    fn status(status: u16) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            response: Ok(HttpResponse {
                status,
                location: None,
                body: b"error".to_vec(),
            }),
        })
    }
}

impl HttpTransport for RecordingTransport {
    fn send(&self, request: &HttpRequest, _cancel: &TranslationToken) -> Result<HttpResponse, TranslateError> {
        self.requests.lock().unwrap().push(request.clone());
        self.response.clone()
    }
}

fn translate(
    settings: &TranslationSettings,
    req: &TranslationRequest,
    api_key: &str,
    transport: Arc<RecordingTransport>,
) -> Result<TranslationResult, TranslateError> {
    let backend = RestTranslationBackend::new(settings.clone(), transport);
    backend.translate(req, api_key, &TranslationToken::default())
}

#[test]
fn index_provider_needs_no_api_key_and_sends_official_text_request() {
    let settings = index_settings();
    assert!(
        validate_translation_settings(&settings, false).is_empty(),
        "Index-Translate 无 API Key 也必须可保存/启用"
    );
    assert_eq!(settings.effective_base_url(), INDEX_TRANSLATE_DEFAULT_BASE_URL);
    assert_eq!(settings.effective_model(), INDEX_TRANSLATE_DEFAULT_MODEL);

    let transport = RecordingTransport::ok(INDEX_BODY);
    // 即使旧配置残留 API Key，也不得进入请求头或请求体。
    let result = translate(
        &settings,
        &request(None, "zh-CN", "Hello world."),
        "sk-legacy-key-must-not-leak",
        transport.clone(),
    )
    .expect("Index-Translate 请求应成功");
    assert_eq!(result.text, "你好");
    let requests = transport.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!(sent.url, "https://index-translate.bilibili.com/v1/chat/completions");
    assert_eq!(sent.method, crate::translate::HttpMethod::Post);
    let raw = String::from_utf8(sent.body.clone()).unwrap();
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(body["model"], "Index-Translate-35B-A3B");
    assert_eq!(body["temperature"], 0);
    assert_eq!(body["stream"], false);
    assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
    assert_eq!(
        body["messages"][0]["content"],
        "请将以下文本翻译为简体中文，只输出译文，不要解释：\n\nHello world."
    );
    let headers = &sent.headers;
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("User-Agent") && v == INDEX_TRANSLATE_USER_AGENT)
    );
    assert!(
        headers
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("Content-Type") && v == "application/json")
    );
    assert!(
        !headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Authorization")),
        "Index-Translate 不得携带 Authorization"
    );
    assert!(!raw.contains("sk-legacy-key-must-not-leak"));
}

#[test]
fn index_base_url_and_model_are_editable_and_validated() {
    let mut settings = index_settings();
    settings.base_url = "https://mirror.example.test/custom/v1/".into();
    settings.model = "my-index-model".into();
    let rendered = build_index_text_request(&settings, &request(None, "en", "hi")).unwrap();
    assert_eq!(rendered.url, "https://mirror.example.test/custom/v1/chat/completions");
    let body: Value = serde_json::from_slice(&rendered.body).unwrap();
    assert_eq!(body["model"], "my-index-model");

    settings.base_url = "https://mirror.example.test/v1/chat/completions".into();
    let rendered = build_index_text_request(&settings, &request(None, "en", "hi")).unwrap();
    assert_eq!(rendered.url, "https://mirror.example.test/v1/chat/completions");

    let mut bad = settings.clone();
    bad.base_url = "http://insecure.example.test/v1".into();
    assert_eq!(
        validate_translation_settings(&bad, false),
        vec![FieldError::BaseUrlNotHttps]
    );
    assert_eq!(
        build_index_text_request(&bad, &request(None, "en", "hi")).unwrap_err(),
        FieldError::BaseUrlNotHttps
    );
    // 空地址与空模型按官方默认值回落（兼容旧配置）。
    let mut empty = index_settings();
    empty.base_url = " ".into();
    empty.model = "".into();
    assert!(validate_translation_settings(&empty, false).is_empty());
    let rendered = build_index_text_request(&empty, &request(None, "en", "hi")).unwrap();
    assert_eq!(rendered.url, "https://index-translate.bilibili.com/v1/chat/completions");
    let body: Value = serde_json::from_slice(&rendered.body).unwrap();
    assert_eq!(body["model"], INDEX_TRANSLATE_DEFAULT_MODEL);
}

#[test]
fn index_prompts_switch_target_and_detect_source_for_zh_en_ja() {
    assert_eq!(
        build_text_prompt(None, "zh-CN", "Hello world."),
        "请将以下文本翻译为简体中文，只输出译文，不要解释：\n\nHello world."
    );
    assert_eq!(
        build_text_prompt(Some("auto"), "en", "你好"),
        "请将以下文本翻译为英语，只输出译文，不要解释：\n\n你好"
    );
    assert_eq!(
        build_text_prompt(Some("auto-detect"), "ja", "Hello"),
        "请将以下文本翻译为日语，只输出译文，不要解释：\n\nHello"
    );
    assert_eq!(
        build_text_prompt(Some("zh-CN"), "en", "你好"),
        "请将以下简体中文文本翻译为英语，只输出译文，不要解释：\n\n你好"
    );
    assert_eq!(
        build_text_prompt(Some("en"), "ja", "Hello"),
        "请将以下英语文本翻译为日语，只输出译文，不要解释：\n\nHello"
    );
    assert_eq!(
        build_text_prompt(Some("ja"), "zh-CN", "こんにちは"),
        "请将以下日语文本翻译为简体中文，只输出译文，不要解释：\n\nこんにちは"
    );
    assert_eq!(
        build_text_prompt(Some("zh-TW"), "en", "你好")
            .split('，')
            .next()
            .unwrap(),
        "请将以下繁體中文文本翻译为英语"
    );
    for target in ["zh-CN", "en", "ja"] {
        let settings = index_settings();
        let rendered = build_index_text_request(&settings, &request(Some("en"), target, "Hello")).unwrap();
        let body: Value = serde_json::from_slice(&rendered.body).unwrap();
        let content = body["messages"][0]["content"].as_str().unwrap();
        assert!(content.contains(&format!("翻译为{}", crate::translate::language_name_zh(target))));
        assert!(content.ends_with("\n\nHello"));
    }
}

#[test]
fn index_long_text_is_preserved_verbatim_in_request() {
    let mut long = String::new();
    for i in 0..1200 {
        long.push_str(&format!("第{i}行 long line with \"quotes\" and \\ slash & symbols\n"));
    }
    let settings = index_settings();
    let rendered = build_index_text_request(&settings, &request(Some("zh-CN"), "en", &long)).unwrap();
    let body: Value = serde_json::from_slice(&rendered.body).unwrap();
    let content = body["messages"][0]["content"].as_str().unwrap();
    let expected = format!(
        "请将以下简体中文文本翻译为英语，只输出译文，不要解释：\n\n{}",
        long.trim()
    );
    assert_eq!(content, expected, "长文本不得截断或改写");
    assert!(rendered.body.len() > 60_000);
    assert_eq!(
        parse_index_response(br#"{"choices":[{"message":{"content":"translated"}}]}"#),
        Ok("translated".into())
    );
}

#[test]
fn index_response_parse_thinking_empty_invalid_json_and_http_errors() {
    assert_eq!(
        parse_index_response(r#"{"choices":[{"message":{"content":"<think>推理过程</think>\n你好"}}]}"#.as_bytes()),
        Ok("你好".into())
    );
    assert_eq!(strip_thinking("  <think>a</think> b <think>c</think> "), "b");
    assert_eq!(strip_thinking("answer</think>"), "answer");
    assert_eq!(strip_thinking("<think>never closed"), "");
    for body in [
        &br#"{"choices":[{"message":{"content":"   "}}]}"#[..],
        &br#"{"choices":[{"message":{"content":"<think>only</think>"}}]}"#[..],
    ] {
        assert_eq!(parse_index_response(body), Err(TranslateError::EmptyTranslation));
    }
    assert_eq!(
        parse_index_response(br#"{"choices":[{"message":{"content":""}}]}"#),
        Err(TranslateError::EmptyTranslation)
    );
    assert_eq!(
        parse_index_response(br#"{"choices":[{"message":{}}]}"#),
        Err(TranslateError::MissingTranslation)
    );
    assert_eq!(parse_index_response(b"{not json"), Err(TranslateError::InvalidJson));
    assert_eq!(parse_index_response(&[0xff, 0xfe]), Err(TranslateError::InvalidUtf8));

    let settings = index_settings();
    let req = request(None, "zh-CN", "Hello");
    assert_eq!(
        translate(&settings, &req, "", RecordingTransport::status(429)),
        Err(TranslateError::Http(429))
    );
    assert_eq!(
        translate(&settings, &req, "", RecordingTransport::status(500)),
        Err(TranslateError::Http(500))
    );
    assert_eq!(
        translate(&settings, &req, "", RecordingTransport::status(503)),
        Err(TranslateError::Http(503))
    );
    assert_eq!(
        translate(&settings, &req, "", RecordingTransport::ok(br#"{"choices":[]}"#)),
        Err(TranslateError::MissingTranslation)
    );
    assert_eq!(
        translate(&settings, &req, "", RecordingTransport::ok(b"<html>bad</html>")),
        Err(TranslateError::InvalidJson)
    );
}

struct SlowTransport {
    delay: Duration,
    saw_cancel: Arc<AtomicBool>,
    calls: AtomicUsize,
}

impl HttpTransport for SlowTransport {
    fn send(&self, _request: &HttpRequest, cancel: &TranslationToken) -> Result<HttpResponse, TranslateError> {
        self.calls.fetch_add(1, Ordering::AcqRel);
        let start = Instant::now();
        while start.elapsed() < self.delay {
            if cancel.is_cancelled() {
                self.saw_cancel.store(true, Ordering::Release);
                return Err(TranslateError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(HttpResponse {
            status: 200,
            location: None,
            body: INDEX_BODY.to_vec(),
        })
    }
}

#[test]
fn index_timeout_cancels_request_and_late_response_is_ignored() {
    let transport = Arc::new(SlowTransport {
        delay: Duration::from_millis(400),
        saw_cancel: Arc::new(AtomicBool::new(false)),
        calls: AtomicUsize::new(0),
    });
    let backend = RestTranslationBackend::new(index_settings(), transport.clone());
    let token = TranslationToken::default();
    let start = Instant::now();
    let result = run_with_timeout(
        Arc::new(backend),
        request(None, "zh-CN", "Hello"),
        String::new(),
        token.clone(),
        Duration::from_millis(30),
    );
    assert_eq!(result, Err(TranslateError::Timeout));
    assert!(start.elapsed() < Duration::from_millis(250));
    assert!(token.is_cancelled());
    assert_eq!(transport.calls.load(Ordering::Acquire), 1);
    std::thread::sleep(Duration::from_millis(80));
    assert!(transport.saw_cancel.load(Ordering::Acquire), "超时必须取消底层请求");
}

fn rgb_image() -> RgbImage {
    RgbImage::new(2, 2, vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]).unwrap()
}

fn decode_base64(input: &str) -> Vec<u8> {
    let table = |c: u8| -> u8 {
        match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 0,
        }
    };
    let bytes: Vec<u8> = input.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            n |= (table(*b) as u32) << (18 - 6 * i);
        }
        out.push((n >> 16) as u8);
        if chunk.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

#[test]
fn base64_and_png_encoding_round_trip() {
    assert_eq!(base64_encode(b""), "");
    assert_eq!(base64_encode(b"f"), "Zg==");
    assert_eq!(base64_encode(b"fo"), "Zm8=");
    assert_eq!(base64_encode(b"foo"), "Zm9v");
    assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    assert_eq!(base64_encode(&[0xff, 0xfe]), "//4=");

    let image = rgb_image();
    let png = encode_png(&image).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let data_url = png_data_url(&image).unwrap();
    let encoded = data_url.strip_prefix("data:image/png;base64,").unwrap();
    let decoded = decode_base64(encoded);
    assert_eq!(decoded, png);
    let mut decoder = png::Decoder::new(std::io::Cursor::new(decoded));
    decoder.set_transformations(png::Transformations::IDENTITY);
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (2, 2));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(&buf[..info.buffer_size()], image.rgb());
}

#[test]
fn index_native_image_request_builds_openai_image_url_payload_without_authorization() {
    let settings = index_settings();
    let image = rgb_image();
    let data_url = png_data_url(&image).unwrap();
    let rendered = build_index_image_payload(&settings, "zh-CN", &data_url).unwrap();
    assert_eq!(rendered.url, "https://index-translate.bilibili.com/v1/chat/completions");
    let body: Value = serde_json::from_slice(&rendered.body).unwrap();
    assert_eq!(body["model"], INDEX_TRANSLATE_DEFAULT_MODEL);
    assert_eq!(body["temperature"], 0);
    assert_eq!(body["stream"], false);
    assert_eq!(body["chat_template_kwargs"]["enable_thinking"], false);
    assert_eq!(body["messages"][0]["role"], "user");
    let content = body["messages"][0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[0]["text"], "请将图片中的文字翻译为简体中文，只输出译文。");
    assert_eq!(content[1]["type"], "image_url");
    assert_eq!(content[1]["image_url"]["url"], data_url);
    assert!(data_url.starts_with("data:image/png;base64,"));
    assert_eq!(header(&rendered, "User-Agent"), Some(INDEX_TRANSLATE_USER_AGENT));
    assert_eq!(header(&rendered, "Content-Type"), Some("application/json"));
    assert!(header(&rendered, "Authorization").is_none());

    assert_eq!(build_image_prompt("en"), "请将图片中的文字翻译为英语，只输出译文。");
    assert_eq!(build_image_prompt("ja"), "请将图片中的文字翻译为日语，只输出译文。");
    let rendered_en = build_index_image_payload(&settings, "en", &data_url).unwrap();
    let body_en: Value = serde_json::from_slice(&rendered_en.body).unwrap();
    assert_eq!(
        body_en["messages"][0]["content"][0]["text"],
        "请将图片中的文字翻译为英语，只输出译文。"
    );
}

#[test]
fn native_image_backend_uploads_png_and_never_sends_api_key() {
    let mut settings = index_settings();
    settings.screenshot_mode = ScreenshotTranslateMode::NativeImage;
    assert!(settings.uses_native_image());
    let transport = RecordingTransport::ok(r#"{"choices":[{"message":{"content":"图片译文"}}]}"#.as_bytes());
    let backend = ImageTranslationBackend::new(settings.clone(), rgb_image(), transport.clone());
    let result = backend
        .translate(
            &request(None, "zh-CN", ""),
            "sk-legacy-key-must-not-leak",
            &TranslationToken::default(),
        )
        .expect("图片翻译应成功");
    assert_eq!(result.text, "图片译文");
    let requests = transport.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let raw = String::from_utf8(requests[0].body.clone()).unwrap();
    assert!(!raw.contains("sk-legacy-key-must-not-leak"));
    assert!(
        !requests[0]
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("Authorization"))
    );
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert!(
        body["messages"][0]["content"][1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );

    // 非原生模式或非 Index Provider 不得构造图片请求，也不得发网络请求。
    let mut ocr_mode = settings.clone();
    ocr_mode.screenshot_mode = ScreenshotTranslateMode::OcrText;
    assert!(!ocr_mode.uses_native_image());
    let transport = RecordingTransport::ok(INDEX_BODY);
    let backend = ImageTranslationBackend::new(ocr_mode, rgb_image(), transport.clone());
    let err = backend
        .translate(&request(None, "zh-CN", ""), "", &TranslationToken::default())
        .expect_err("OCR 文本模式不得发送图片");
    assert!(matches!(err, TranslateError::Config(_)));
    assert!(transport.requests.lock().unwrap().is_empty());

    let mut other = settings.clone();
    other.provider = ProviderKind::GoogleGtx;
    assert!(!other.uses_native_image());
    assert!(build_index_image_payload(&other, "zh-CN", "data:image/png;base64,AA==").is_err());
}

#[test]
fn native_image_model_skips_local_ocr_and_keeps_image_snapshot() {
    let image = rgb_image();
    let mut ocr = OcrResultModel::new();
    let generation = ocr.begin_native_image(image.clone());
    assert_eq!(ocr.state(), &OcrViewState::NativeImage { generation });
    assert_eq!(ocr.source_text(), None, "原生图片态不产生 OCR 文本");
    assert_eq!(ocr.image(), Some(&image));
    assert!(!ocr.translate_enabled(true), "原生图片不使用本地识别按钮");
    assert!(ocr.begin_retry().is_none(), "原生图片态不得回退到本地 OCR 重试");
    assert!(!ocr.complete(
        generation,
        Ok(vec![crate::spec_tests::support_tests::ocr_line("x", 0, 0)])
    ));
    assert_eq!(ocr.state(), &OcrViewState::NativeImage { generation });

    let mut settings = index_settings();
    settings.screenshot_mode = ScreenshotTranslateMode::NativeImage;
    let mut model = TranslationModel::new();
    assert!(
        model.start_image(image.clone(), &settings, false).is_some(),
        "无 API Key 应可发起原生图片翻译"
    );
    let (generation, snapshot) = {
        let mut fresh = TranslationModel::new();
        let pair = fresh.start_image(image.clone(), &settings, false).unwrap();
        assert_eq!(pair.1.source_text, "");
        assert_eq!(pair.1.source_image.as_ref(), Some(&image));
        pair
    };
    let mut fresh = TranslationModel::new();
    let (g, _) = fresh.start_image(image.clone(), &settings, false).unwrap();
    assert!(
        fresh.start("text".into(), &settings, false).is_none(),
        "请求进行中不得重复触发"
    );
    assert!(fresh.complete(g, Err(TranslateError::Network)));
    let (retry_gen, retry_snapshot) = fresh.retry().expect("网络错误后应可重试");
    assert!(retry_gen > g);
    assert_eq!(
        retry_snapshot.source_image.as_ref(),
        Some(&image),
        "重试必须沿用同一截图"
    );
    assert!(fresh.complete(retry_gen, Ok(TranslationResult { text: "图译".into() })));
    assert_eq!(
        fresh.state(),
        &TranslateViewState::Done {
            generation: retry_gen,
            text: "图译".into()
        }
    );
    let _ = (generation, snapshot);

    let mut text_only = settings.clone();
    text_only.screenshot_mode = ScreenshotTranslateMode::OcrText;
    assert!(
        TranslationModel::new()
            .start_image(image.clone(), &text_only, false)
            .is_none()
    );
    assert!(TranslationModel::new().start_image(image, &settings, false).is_some());

    let mut bad = settings.clone();
    bad.base_url = "http://insecure.example.test".into();
    let mut invalid = TranslationModel::new();
    let (g, _) = invalid.start_image(rgb_image(), &settings, false).unwrap();
    assert!(invalid.complete(g, Err(TranslateError::Network)));
    assert!(invalid.retry_image_with(rgb_image(), &bad, false).is_none());
    assert!(matches!(
        invalid.state(),
        TranslateViewState::Error {
            error: TranslateError::Config(FieldError::BaseUrlNotHttps),
            retryable: false,
            ..
        }
    ));
}

#[test]
fn index_config_saves_restores_and_old_config_defaults_to_ocr_text() {
    let mut cfg = Config::default();
    cfg.ocr.translation = index_settings();
    cfg.ocr.translation.screenshot_mode = ScreenshotTranslateMode::NativeImage;
    cfg.ocr.translation.base_url = "https://custom.index.example/v1".into();
    cfg.ocr.translation.model = "custom-index".into();
    cfg.ocr.translation.source_language = "ja".into();
    cfg.ocr.translation.target_language = "en".into();
    cfg.ocr.translation.timeout_secs = 45;
    let text = toml::to_string(&cfg).unwrap();
    let loaded = Config::parse_with_migrations(&text);
    let t = &loaded.ocr.translation;
    assert_eq!(t.provider, ProviderKind::IndexTranslate);
    assert_eq!(t.screenshot_mode, ScreenshotTranslateMode::NativeImage);
    assert_eq!(t.base_url, "https://custom.index.example/v1");
    assert_eq!(t.model, "custom-index");
    assert_eq!(t.source_language, "ja");
    assert_eq!(t.target_language, "en");
    assert_eq!(t.timeout_secs, 45);
    assert!(t.enabled);

    let old = Config::parse_with_migrations(
        "[ocr.translation]\nprovider = \"index_translate\"\nenabled = true\ntarget_language = \"ja\"\n",
    );
    assert_eq!(old.ocr.translation.provider, ProviderKind::IndexTranslate);
    assert_eq!(old.ocr.translation.screenshot_mode, ScreenshotTranslateMode::OcrText);
    assert_eq!(
        old.ocr.translation.effective_base_url(),
        INDEX_TRANSLATE_DEFAULT_BASE_URL
    );
    assert_eq!(old.ocr.translation.effective_model(), INDEX_TRANSLATE_DEFAULT_MODEL);
    assert!(validate_translation_settings(&old.ocr.translation, false).is_empty());
    assert_eq!(ScreenshotTranslateMode::default(), ScreenshotTranslateMode::OcrText);
}

#[test]
fn native_image_cancel_and_close_discard_late_results() {
    let image = rgb_image();
    let mut settings = index_settings();
    settings.screenshot_mode = ScreenshotTranslateMode::NativeImage;
    let mut model = TranslationModel::new();
    let (generation, snapshot) = model.start_image(image.clone(), &settings, false).unwrap();
    assert_eq!(snapshot.source_image.as_ref(), Some(&image));
    assert!(model.cancel(generation));
    assert_eq!(model.state(), &TranslateViewState::Cancelled { generation });
    assert!(!model.complete(generation, Ok(TranslationResult { text: "late".into() })));
    assert_eq!(model.state(), &TranslateViewState::Cancelled { generation });

    let (retried, snapshot) = model.retry().expect("取消后应可使用原截图重试");
    assert!(retried > generation);
    assert_eq!(snapshot.source_image.as_ref(), Some(&image));
    model.close();
    assert!(!model.complete(retried, Ok(TranslationResult { text: "late2".into() })));
    assert_eq!(model.state(), &TranslateViewState::Hidden);
}
