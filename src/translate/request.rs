// SPDX-License-Identifier: GPL-3.0-only
//! OpenAI Compatible 与自定义 REST 请求构造（ADR 0069 / TR-03、TR-04）。

use crate::settings::TranslationSettings;
use serde_json::json;

use super::{FieldError, HttpMethod, TranslationRequest};

/// 已展开、可直接交给 HTTP 传输层的请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// 构造 OpenAI Compatible `POST /chat/completions` 请求。
pub fn build_openai_request(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    api_key: &str,
) -> Result<RenderedRequest, FieldError> {
    require_https(&settings.base_url)?;
    let base = settings.base_url.trim_end_matches('/');
    let url = if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    };
    let source = request.source_language.as_deref().unwrap_or("auto");
    let content = format!("Translate from {source} to {}.", request.target_language);
    let body = serde_json::to_vec(&json!({"model":settings.model,"messages":[{"role":"system","content":content},{"role":"user","content":request.text}]})).map_err(|_| FieldError::TemplateInvalidJson)?;
    Ok(RenderedRequest {
        method: HttpMethod::Post,
        url,
        headers: vec![
            ("Authorization".into(), format!("Bearer {api_key}")),
            ("Content-Type".into(), "application/json".into()),
        ],
        body,
    })
}

/// 按自定义模板与请求头构造 REST 请求，并拒绝非 HTTPS、非法 JSON 与头注入。
pub fn build_custom_request(
    settings: &TranslationSettings,
    request: &TranslationRequest,
    api_key: &str,
) -> Result<RenderedRequest, FieldError> {
    use std::collections::HashSet;
    require_https(&settings.base_url)?;
    let value_for = |name: &str| match name {
        "text" => Some(request.text.clone()),
        "model" => Some(settings.model.clone()),
        "from" | "source_language" => Some(request.source_language.clone().unwrap_or_else(|| "auto".into())),
        "to" | "target_language" => Some(request.target_language.clone()),
        "api_key" => Some(api_key.to_string()),
        _ => None,
    };
    let template: serde_json::Value =
        serde_json::from_str(&settings.request_template).map_err(|_| FieldError::TemplateInvalidJson)?;
    let parsed = render_json_value(template, &value_for)?;
    if !parsed.is_object() {
        return Err(FieldError::TemplateNotObject);
    }
    let mut headers = Vec::new();
    let mut seen = HashSet::new();
    for header in &settings.headers {
        if !valid_header_name(&header.name) {
            return Err(FieldError::HeaderNameInvalid);
        }
        if !seen.insert(header.name.to_ascii_lowercase()) {
            return Err(FieldError::HeaderDuplicate(header.name.clone()));
        }
        let header_value = render_header(&header.value, &value_for)?;
        if header_value.contains(['\r', '\n']) {
            return Err(FieldError::HeaderValueInvalid);
        }
        if header.name.eq_ignore_ascii_case("content-type") && header_value.trim().is_empty() {
            return Err(FieldError::HeaderValueInvalid);
        }
        headers.push((header.name.clone(), header_value));
    }
    if !headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
    {
        headers.push(("Content-Type".into(), "application/json".into()));
    }
    let body = serde_json::to_vec(&parsed).map_err(|_| FieldError::TemplateInvalidJson)?;
    Ok(RenderedRequest {
        method: HttpMethod::Post,
        url: settings.base_url.trim().to_string(),
        headers,
        body,
    })
}

fn require_https(base_url: &str) -> Result<(), FieldError> {
    if base_url.trim().to_ascii_lowercase().starts_with("https://") {
        Ok(())
    } else {
        Err(FieldError::BaseUrlNotHttps)
    }
}

pub(crate) fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && !name
            .bytes()
            .any(|b| b <= 32 || b >= 127 || b"()<>@,;:\"/[]?={}".contains(&b))
}

pub(crate) fn is_known_placeholder(name: &str) -> bool {
    matches!(
        name,
        "text" | "model" | "from" | "source_language" | "to" | "target_language" | "api_key"
    )
}

/// 找出文本中的 `{{name}}` 占位符；未闭合的 `{{` 视为模板语法错误。
pub(crate) fn find_placeholders(template: &str) -> Result<Vec<String>, FieldError> {
    let mut names = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        let tail = &rest[start + 2..];
        let end = tail.find("}}").ok_or(FieldError::TemplateInvalidJson)?;
        names.push(tail[..end].trim().to_string());
        rest = &tail[end + 2..];
    }
    Ok(names)
}

fn render_header(template: &str, value_for: &impl Fn(&str) -> Option<String>) -> Result<String, FieldError> {
    let mut output = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        output.push_str(&rest[..start]);
        let tail = &rest[start + 2..];
        let end = tail.find("}}").ok_or(FieldError::TemplateInvalidJson)?;
        let name = tail[..end].trim();
        let value = value_for(name).ok_or_else(|| FieldError::UnknownPlaceholder(name.into()))?;
        output.push_str(&value);
        rest = &tail[end + 2..];
    }
    output.push_str(rest);
    Ok(output)
}

fn render_json_value(
    value: serde_json::Value,
    value_for: &impl Fn(&str) -> Option<String>,
) -> Result<serde_json::Value, FieldError> {
    match value {
        serde_json::Value::String(template) => {
            let rendered = render_header(&template, value_for)?;
            Ok(serde_json::Value::String(rendered))
        }
        serde_json::Value::Array(values) => values
            .into_iter()
            .map(|value| render_json_value(value, value_for))
            .collect::<Result<Vec<_>, _>>()
            .map(serde_json::Value::Array),
        serde_json::Value::Object(values) => values
            .into_iter()
            .map(|(key, value)| Ok((key, render_json_value(value, value_for)?)))
            .collect::<Result<serde_json::Map<_, _>, FieldError>>()
            .map(serde_json::Value::Object),
        other => Ok(other),
    }
}
