// SPDX-License-Identifier: GPL-3.0-only
//! 内置 Google 翻译（ADR 0071）：优先用 `clients5.google.com/translate_a/t` 的
//! Chrome 扩展接口，失败时回退旧的 `translate.googleapis.com/translate_a/single`。

use serde_json::Value;

use crate::settings::TranslationSettings;

use super::{
    super::{
        HttpMethod, HttpTransport, RenderedRequest, TranslateError, TranslationRequest, TranslationToken, send_request,
    },
    finish_text, into_http_request, parse_json, percent_encode,
};

const GOOGLE_URL: &str = "https://clients5.google.com/translate_a/t";
const GOOGLE_LEGACY_URL: &str = "https://translate.googleapis.com/translate_a/single";

pub(super) fn translate_google(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    cancel: &TranslationToken,
) -> Result<String, TranslateError> {
    let primary = into_http_request(build_google_request(request), settings);
    let response = match send_request(transport, &primary, cancel) {
        Ok(response) => response,
        Err(TranslateError::Http(429 | 403)) => {
            let legacy = into_http_request(build_legacy_google_request(request), settings);
            send_request(transport, &legacy, cancel)?
        }
        Err(e) => return Err(e),
    };
    parse_google_response(&response.body)
}

pub(super) fn build_google_request(request: &TranslationRequest) -> RenderedRequest {
    let source = request.source_language.as_deref().unwrap_or("auto");
    let url = format!(
        "{GOOGLE_URL}?client=dict-chrome-ex&sl={}&tl={}&q={}",
        percent_encode(&google_language(source)),
        percent_encode(&google_language(&request.target_language)),
        percent_encode(&request.text),
    );
    RenderedRequest {
        method: HttpMethod::Get,
        url,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

fn build_legacy_google_request(request: &TranslationRequest) -> RenderedRequest {
    let source = request.source_language.as_deref().unwrap_or("auto");
    let url = format!(
        "{GOOGLE_LEGACY_URL}?client=gtx&sl={}&tl={}&dt=t&q={}",
        percent_encode(&google_language(source)),
        percent_encode(&google_language(&request.target_language)),
        percent_encode(&request.text),
    );
    RenderedRequest {
        method: HttpMethod::Get,
        url,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

/// 兼容两种响应形态：
/// - `clients5` 自动检测源语言：`[["译文","detected"]]`；
/// - `clients5` 指定源语言：`["译文"]`；
/// - 旧接口：`[[["译段",...],...],null,"src"]`。
pub(super) fn parse_google_response(body: &[u8]) -> Result<String, TranslateError> {
    let value = parse_json(body)?;
    let items = value.as_array().ok_or(TranslateError::MissingTranslation)?;
    let first = items.first().ok_or(TranslateError::MissingTranslation)?;
    let mut text = String::new();
    match first {
        Value::String(_) => {
            for item in items {
                match item.as_str() {
                    Some(part) => text.push_str(part),
                    None => return Err(TranslateError::MissingTranslation),
                }
            }
        }
        Value::Array(segments) if segments.first().is_some_and(Value::is_string) => {
            if let Some(part) = segments.first().and_then(Value::as_str) {
                text.push_str(part);
            }
        }
        Value::Array(segments) => {
            for segment in segments {
                if let Some(part) = segment.get(0).and_then(Value::as_str) {
                    text.push_str(part);
                }
            }
        }
        _ => return Err(TranslateError::MissingTranslation),
    }
    finish_text(text)
}

fn google_language(code: &str) -> String {
    let trimmed = code.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "zh" | "zh-hans" | "zh-cn" | "zh_cn" => "zh-CN".into(),
        "zh-hant" | "zh-tw" | "zh_tw" => "zh-TW".into(),
        "auto" | "" => "auto".into(),
        _ => trimmed.to_string(),
    }
}
