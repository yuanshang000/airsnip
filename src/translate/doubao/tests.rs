// SPDX-License-Identifier: GPL-3.0-only
//! DBT-002..008：合成数据离线验收，不发真实网络请求。

use super::*;
use crate::settings::{HeaderEntry, ProviderKind};
use crate::translate::{HttpResponse, RestTranslationBackend, TranslationBackend};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<HttpRequest>>,
    replies: Mutex<std::collections::VecDeque<HttpResponse>>,
    cancel_after: AtomicUsize,
}

impl HttpTransport for Fake {
    fn send(&self, request: &HttpRequest, token: &TranslationToken) -> Result<HttpResponse, TranslateError> {
        let mut calls = self.calls.lock().unwrap();
        calls.push(request.clone());
        if self.cancel_after.load(Ordering::Relaxed) == calls.len() {
            token.cancel();
        }
        if let Some(response) = self.replies.lock().unwrap().pop_front() {
            return Ok(response);
        }
        let input: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        let list: Vec<_> = input["text_list"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| serde_json::json!({"translation":item}))
            .collect();
        Ok(response(serde_json::json!({"code":0,"data":{"translation_list":list}})))
    }
}

fn response(value: serde_json::Value) -> HttpResponse {
    HttpResponse {
        status: 200,
        location: None,
        body: serde_json::to_vec(&value).unwrap(),
    }
}

fn request(text: &str) -> TranslationRequest {
    TranslationRequest {
        text: text.into(),
        source_language: Some("auto".into()),
        target_language: "en".into(),
    }
}

fn settings() -> TranslationSettings {
    TranslationSettings {
        provider: ProviderKind::DoubaoIme,
        enabled: true,
        ..Default::default()
    }
}

fn run(text: &str, fake: &Fake) -> Result<TranslationResult, TranslateError> {
    translate(&settings(), &request(text), fake, &TranslationToken::default())
}

#[test]
fn unicode_split_is_lossless_bounded_and_preserves_whitespace() {
    let fake = Fake::default();
    for text in [
        "  alpha\r\n\n\tbeta \n尾部  ".to_owned(),
        "🙂".repeat(10_001),
        "界".repeat(10_001),
        format!("{}。{}", "字".repeat(2000), "尾".repeat(5001)),
    ] {
        assert_eq!(run(&text, &fake).unwrap().text, text);
    }
    for call in fake.calls.lock().unwrap().iter() {
        let body: serde_json::Value = serde_json::from_slice(&call.body).unwrap();
        for item in body["text_list"].as_array().unwrap() {
            let text = item.as_str().unwrap();
            assert!(!text.trim().is_empty());
            assert!(text.chars().count() <= 3000);
        }
    }
    let empty = Fake::default();
    for text in ["", " \t\r\n\u{3000}"] {
        assert!(run(text, &empty).is_err());
    }
    assert!(empty.calls.lock().unwrap().is_empty());
}

#[test]
fn batches_keep_order_and_do_not_expose_credentials_or_provider_settings() {
    for (count, batches) in [(100, 1), (101, 2), (201, 3)] {
        let fake = Arc::new(Fake::default());
        let mut cfg = settings();
        cfg.base_url = "https://private.invalid".into();
        cfg.model = "private-model".into();
        cfg.headers = vec![HeaderEntry {
            name: "Authorization".into(),
            value: "private-header".into(),
        }];
        let text = (0..count).map(|index| format!("item{index}\n")).collect::<String>();
        let backend = RestTranslationBackend::new(cfg, fake.clone());
        assert_eq!(
            backend
                .translate(&request(&text), "private-key", &TranslationToken::default())
                .unwrap()
                .text,
            text
        );
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), batches);
        for call in calls.iter() {
            assert_eq!(call.url, URL);
            assert_eq!(call.method, HttpMethod::Post);
            assert_eq!(call.headers, [("Content-Type".into(), "application/json".into())]);
            let body: serde_json::Value = serde_json::from_slice(&call.body).unwrap();
            assert_eq!(body.as_object().unwrap().len(), 3);
            assert_eq!(body["source_language"], 0);
            assert_eq!(body["target_language"], 38);
            assert!(body["text_list"].as_array().unwrap().len() <= 100);
        }
    }
}

#[test]
fn malformed_responses_and_partial_batches_never_return_success() {
    for value in [
        serde_json::json!({}),
        serde_json::json!({"code":"0"}),
        serde_json::json!({"code":0,"data":{"translation_list":[]}}),
        serde_json::json!({"code":0,"data":{"translation_list":[{"translation":" "}]}}),
        serde_json::json!({"code":0,"data":{"translation_list":[{"translation":4}]}}),
        serde_json::json!({"code":0,"data":{"translation_list":[{"translation":"one"},{"translation":"two"}]}}),
    ] {
        assert!(parse(&serde_json::to_vec(&value).unwrap(), 1).is_err());
    }
    assert!(parse(b"not json", 1).is_err());
    assert!(parse(&[255], 1).is_err());
    let fake = Fake::default();
    let first: Vec<_> = (0..100).map(|_| serde_json::json!({"translation":"partial"})).collect();
    fake.replies.lock().unwrap().extend([
        response(serde_json::json!({"code":0,"data":{"translation_list":first}})),
        response(serde_json::json!({"code":400,"msg":"private input must not leak"})),
    ]);
    let error = run(&"source\n".repeat(201), &fake).unwrap_err();
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    assert!(!format!("{error:?} {error}").contains("private input"));
}

#[test]
fn transient_retry_is_bounded_and_rejection_is_not_retried() {
    let fake = Fake::default();
    fake.replies
        .lock()
        .unwrap()
        .push_back(response(serde_json::json!({"code":900102022,"msg":"service"})));
    assert!(run("source", &fake).is_ok());
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
    let fail = Fake::default();
    for _ in 0..4 {
        fail.replies
            .lock()
            .unwrap()
            .push_back(response(serde_json::json!({"code":900102022})));
    }
    assert!(run("source", &fail).is_err());
    assert_eq!(fail.calls.lock().unwrap().len(), 3);
    for (code, message, kind) in [
        (900102022, "rejection", DoubaoFailure::RateLimited),
        (900102019, "", DoubaoFailure::RateLimited),
        (900102021, "", DoubaoFailure::RateLimited),
        (900102020, "", DoubaoFailure::Language),
        (900102005, "", DoubaoFailure::Request),
        (400, "", DoubaoFailure::Request),
        (991, "", DoubaoFailure::Service),
    ] {
        let fake = Fake::default();
        fake.replies
            .lock()
            .unwrap()
            .push_back(response(serde_json::json!({"code":code,"msg":message})));
        assert_eq!(run("source", &fake), Err(TranslateError::Doubao { kind, code }));
        assert_eq!(fake.calls.lock().unwrap().len(), 1);
    }
    let fake = Fake::default();
    fake.replies.lock().unwrap().push_back(HttpResponse {
        status: 429,
        location: None,
        body: vec![],
    });
    assert_eq!(run("source", &fake), Err(TranslateError::Http(429)));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
}

#[test]
fn cancellation_and_shared_deadline_stop_future_batches_and_retries() {
    let fake = Fake::default();
    fake.cancel_after.store(1, Ordering::Relaxed);
    assert_eq!(run(&"source\n".repeat(201), &fake), Err(TranslateError::Cancelled));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    let fake = Fake::default();
    fake.replies
        .lock()
        .unwrap()
        .push_back(response(serde_json::json!({"code":900102022})));
    let token = TranslationToken::default();
    let budget = Budget {
        deadline: Instant::now() + Duration::from_millis(35),
        token: &token,
    };
    let before = Instant::now();
    assert_eq!(
        translate_budget(&request("source"), &fake, &budget),
        Err(TranslateError::Timeout)
    );
    assert!(before.elapsed() < Duration::from_millis(500));
    assert_eq!(fake.calls.lock().unwrap().len(), 1);
    let token = TranslationToken::default();
    let signal = token.clone();
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        signal.cancel();
    });
    fake.replies
        .lock()
        .unwrap()
        .push_back(response(serde_json::json!({"code":900102022})));
    assert_eq!(
        translate(&settings(), &request("source"), &fake, &token),
        Err(TranslateError::Cancelled)
    );
    thread.join().unwrap();
    assert_eq!(fake.calls.lock().unwrap().len(), 2);
}

#[test]
fn invalid_languages_are_rejected_before_any_request() {
    let fake = Fake::default();
    for code in ["auto", "zh-TW", "zh-Hant", "xx"] {
        let mut input = request("source");
        input.target_language = code.into();
        assert!(translate(&settings(), &input, &fake, &TranslationToken::default()).is_err());
    }
    let mut input = request("source");
    input.source_language = Some("xx".into());
    assert!(translate(&settings(), &input, &fake, &TranslationToken::default()).is_err());
    assert!(fake.calls.lock().unwrap().is_empty());
}
