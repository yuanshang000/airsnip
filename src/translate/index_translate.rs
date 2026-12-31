// SPDX-License-Identifier: GPL-3.0-only
//! Bilibili Index-Translate 文本翻译协议（ADR 0075）。
//!
//! 复用现有 `HttpTransport` / `send_request` / 超时与取消机制，仅负责构造官方
//! `/chat/completions` 请求并解析 `choices[0].message.content`；不记录原文与响应内容。

use std::time::Duration;

use serde_json::{Value, json};

use crate::settings::{INDEX_TRANSLATE_USER_AGENT, ProviderKind, TranslationSettings};

use super::{
    FieldError, HttpMethod, HttpRequest, HttpTransport, RenderedRequest, TranslateError, TranslationRequest,
    TranslationResult, TranslationToken, send_request,
};

/// 把语言代码映射为官方提示词使用的中文语言名；未知代码原样返回。
pub fn language_name_zh(code: &str) -> String {
    let trimmed = code.trim();
    let lower = trimmed.to_ascii_lowercase().replace('_', "-");
    match lower.as_str() {
        "zh" | "zh-cn" | "zh-hans" | "zh-sg" | "chinese" => "简体中文".into(),
        "zh-tw" | "zh-hant" | "zh-hk" | "zh-mo" => "繁體中文".into(),
        "en" | "en-us" | "en-gb" | "english" => "英语".into(),
        "ja" | "ja-jp" | "jp" | "japanese" => "日语".into(),
        "ko" | "ko-kr" | "korean" => "韩语".into(),
        "ru" | "ru-ru" | "russian" => "俄语".into(),
        "fr" | "fr-fr" | "french" => "法语".into(),
        "de" | "de-de" | "german" => "德语".into(),
        "es" | "es-es" | "spanish" => "西班牙语".into(),
        "pt" | "pt-br" | "pt-pt" => "葡萄牙语".into(),
        "it" | "it-it" => "意大利语".into(),
        "ar" => "阿拉伯语".into(),
        "th" => "泰语".into(),
        "vi" => "越南语".into(),
        "id" => "印尼语".into(),
        "ms" => "马来语".into(),
        "tr" => "土耳其语".into(),
        "nl" => "荷兰语".into(),
        "pl" => "波兰语".into(),
        "hi" => "印地语".into(),
        "uk" => "乌克兰语".into(),
        "fa" => "波斯语".into(),
        "cs" => "捷克语".into(),
        "el" => "希腊语".into(),
        "da" => "丹麦语".into(),
        "hu" => "匈牙利语".into(),
        "fi" => "芬兰语".into(),
        "no" | "nb" => "书面挪威语".into(),
        "sk" => "斯洛伐克语".into(),
        "bg" => "保加利亚语".into(),
        "ro" => "罗马尼亚语".into(),
        "sv" => "瑞典语".into(),
        "fil" | "tl" => "菲律宾语".into(),
        _ => trimmed.to_string(),
    }
}

fn known_source(code: Option<&str>) -> Option<String> {
    let raw = code?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("auto") || raw.eq_ignore_ascii_case("auto-detect") {
        return None;
    }
    Some(language_name_zh(raw))
}

/// Index-Translate 文本翻译提示词：源语言为 auto 时不写源语言，由模型自动识别。
pub fn build_text_prompt(source_language: Option<&str>, target_language: &str, text: &str) -> String {
    let target = language_name_zh(target_language);
    let body = text.trim();
    match known_source(source_language) {
        Some(source) => format!("请将以下{source}文本翻译为{target}，只输出译文，不要解释：\n\n{body}"),
        None => format!("请将以下文本翻译为{target}，只输出译文，不要解释：\n\n{body}"),
    }
}

fn endpoint(settings: &TranslationSettings) -> Result<String, FieldError> {
    let base = settings.effective_base_url().trim_end_matches('/');
    if !base.to_ascii_lowercase().starts_with("https://") {
        return Err(FieldError::BaseUrlNotHttps);
    }
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    Ok(url)
}

/// 构造 Index-Translate 文本翻译请求：固定 User-Agent、不使用 Authorization、显式关闭思考。
pub fn build_index_text_request(
    settings: &TranslationSettings,
    request: &TranslationRequest,
) -> Result<RenderedRequest, FieldError> {
    let url = endpoint(settings)?;
    let model = settings.effective_model();
    if model.trim().is_empty() {
        return Err(FieldError::ModelEmpty);
    }
    let content = build_text_prompt(
        request.source_language.as_deref(),
        &request.target_language,
        &request.text,
    );
    let body = serde_json::to_vec(&json!({
        "model": model,
        "messages": [{"role": "user", "content": content}],
        "temperature": 0,
        "stream": false,
        "chat_template_kwargs": {"enable_thinking": false},
    }))
    .map_err(|_| FieldError::TemplateInvalidJson)?;
    Ok(RenderedRequest {
        method: HttpMethod::Post,
        url,
        headers: vec![
            ("Content-Type".into(), "application/json".into()),
            ("User-Agent".into(), INDEX_TRANSLATE_USER_AGENT.into()),
        ],
        body,
    })
}

/// 去掉思考模型可能输出的 `<think>...</think>` 块与残留孤立标签，避免 CoT 被当成译文展示。
pub fn strip_thinking(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    loop {
        let Some(start) = rest.find("<think>") else {
            out.push_str(rest);
            break;
        };
        out.push_str(&rest[..start]);
        let after = &rest[start + "<think>".len()..];
        match after.find("</think>") {
            Some(end) => rest = &after[end + "</think>".len()..],
            None => break,
        }
    }
    out.replace("</think>", "").trim().to_string()
}

/// 解析 Index-Translate 响应：读取 `choices[0].message.content` 并清理思考内容。
pub fn parse_index_response(body: &[u8]) -> Result<String, TranslateError> {
    let value = super::builtin::parse_json(body)?;
    let content = value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or(TranslateError::MissingTranslation)?;
    let cleaned = strip_thinking(content);
    if cleaned.is_empty() {
        Err(TranslateError::EmptyTranslation)
    } else {
        Ok(cleaned)
    }
}

/// 发送一次 Index-Translate 文本请求（无 API Key；不附带 Authorization）。
pub(super) fn send_index_text(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    transport: &dyn HttpTransport,
    token: &TranslationToken,
) -> Result<TranslationResult, TranslateError> {
    if settings.provider != ProviderKind::IndexTranslate {
        return Err(TranslateError::Config(FieldError::BaseUrlNotHttps));
    }
    let rendered = build_index_text_request(settings, request).map_err(TranslateError::Config)?;
    let http = HttpRequest {
        method: rendered.method,
        url: rendered.url,
        headers: rendered.headers,
        body: rendered.body,
        timeout: Duration::from_secs(settings.timeout_secs as u64),
    };
    let response = send_request(transport, &http, token)?;
    Ok(TranslationResult {
        text: parse_index_response(&response.body)?,
    })
}
