// SPDX-License-Identifier: GPL-3.0-only
//! 翻译 HTTP 边界（ADR 0069 / TR-06、TR-07、TR-08）。

use std::time::Duration;

use super::TranslateError;
use super::service::TranslationToken;

/// 翻译请求使用的 HTTP 方法。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HttpMethod {
    Get,
    #[default]
    Post,
}

/// 一次待发送的翻译 HTTP 请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub timeout: Duration,
}

/// 传输层返回的原始响应（尚未校验状态码与响应体）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// 可注入的 HTTP 传输实现；真实实现基于 WinHTTP，测试使用假传输验证状态码、重定向与取消。
pub trait HttpTransport: Send + Sync {
    fn send(&self, request: &HttpRequest, cancel: &TranslationToken) -> Result<HttpResponse, TranslateError>;
}

/// 发送一次请求并校验取消 / 重定向 / HTTP 状态 / 响应体上限。
pub fn send_request(
    transport: &dyn HttpTransport,
    request: &HttpRequest,
    cancel: &TranslationToken,
) -> Result<HttpResponse, TranslateError> {
    if cancel.is_cancelled() {
        return Err(TranslateError::Cancelled);
    }
    let response = transport.send(request, cancel)?;
    if (300..400).contains(&response.status) {
        // 只把 Google 官方 `/sorry` 页识别为验证；其它 3xx 仍是普通重定向错误。
        if response
            .location
            .as_deref()
            .is_some_and(super::google_verify::is_verification_location)
        {
            super::google_verify::remember_url(response.location.as_deref());
            super::google_verify::log_status(response.status, true);
            return Err(TranslateError::GoogleVerification);
        }
        return Err(TranslateError::Redirect(response.status));
    }
    if !(200..300).contains(&response.status) {
        return Err(TranslateError::Http(response.status));
    }
    if response.body.len() > 1024 * 1024 {
        return Err(TranslateError::ResponseTooLarge);
    }
    // 200 却是验证页 HTML：不能把验证码页面当译文解析。
    if super::google_verify::looks_like_verification_html(&response.body) {
        super::google_verify::remember_url(None);
        super::google_verify::log_status(response.status, true);
        return Err(TranslateError::GoogleVerification);
    }
    Ok(response)
}

/// 发送请求一次并解析译文。非 2xx 与 3xx 均直接报错，不跟随重定向。
pub fn send_translation(
    transport: &dyn HttpTransport,
    request: &HttpRequest,
    cancel: &TranslationToken,
    pointer: Option<&str>,
) -> Result<String, TranslateError> {
    let response = send_request(transport, request, cancel)?;
    parse_translation_response(&response.body, pointer)
}

/// 按响应体大小、UTF-8、JSON、JSON Pointer 与空译文规则解析译文。
pub fn parse_translation_response(body: &[u8], pointer: Option<&str>) -> Result<String, TranslateError> {
    if body.len() > 1024 * 1024 {
        return Err(TranslateError::ResponseTooLarge);
    }
    let text = std::str::from_utf8(body).map_err(|_| TranslateError::InvalidUtf8)?;
    let value: serde_json::Value = serde_json::from_str(text).map_err(|_| TranslateError::InvalidJson)?;
    let found = if let Some(pointer) = pointer {
        Some(
            super::resolve_json_pointer(&value, pointer).map_err(|error| match error {
                super::PointerError::NotFound | super::PointerError::NotString => TranslateError::MissingTranslation,
                _ => TranslateError::InvalidPointer,
            })?,
        )
    } else {
        value.pointer("/choices/0/message/content").and_then(|v| v.as_str())
    };
    let found = found.ok_or(TranslateError::MissingTranslation)?.trim();
    if found.is_empty() {
        Err(TranslateError::EmptyTranslation)
    } else {
        Ok(found.to_string())
    }
}
