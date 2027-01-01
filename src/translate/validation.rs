// SPDX-License-Identifier: GPL-3.0-only
//! 翻译配置本地校验与会话前规范化（ADR 0069 / TR-13、SET-01）。
//!
//! 校验覆盖请求模板 JSON 语法、占位符、请求头名称/重复/CRLF 与 Content-Type，
//! 所有错误按字段返回，保存前与发起请求前都会执行，不等到构造请求时才暴露。

use std::collections::HashSet;

use crate::settings::{ProviderKind, TranslationSettings};

use super::FieldError;
use super::request::{find_placeholders, is_known_placeholder, valid_header_name};

/// 校验保存或执行翻译前的配置；错误按字段返回，调用方不得发起网络请求。
pub fn validate_translation_settings(settings: &TranslationSettings, has_api_key: bool) -> Vec<FieldError> {
    let mut errors = Vec::new();
    if settings.target_language.trim().is_empty() {
        errors.push(FieldError::TargetLanguageEmpty)
    }
    if !(5..=120).contains(&settings.timeout_secs) {
        errors.push(FieldError::TimeoutOutOfRange)
    }
    if settings.provider == ProviderKind::DoubaoIme {
        for result in [
            super::doubao::languages::code(&settings.source_language, true),
            super::doubao::languages::code(&settings.target_language, false),
        ] {
            if let Err(error) = result {
                errors.push(error);
            }
        }
    }
    if !settings.provider.is_builtin() {
        if !settings
            .effective_base_url()
            .trim()
            .to_ascii_lowercase()
            .starts_with("https://")
        {
            errors.push(FieldError::BaseUrlNotHttps)
        }
        if matches!(
            settings.provider,
            ProviderKind::OpenAiCompatible | ProviderKind::IndexTranslate
        ) && settings.effective_model().trim().is_empty()
        {
            errors.push(FieldError::ModelEmpty)
        }
        if settings.enabled && settings.provider.requires_api_key() && !has_api_key {
            errors.push(FieldError::ApiKeyMissing)
        }
    }
    if settings.provider == ProviderKind::CustomRest {
        validate_custom(settings, has_api_key, &mut errors);
    }
    errors
}

/// 自定义 REST 配置的字段校验：模板、占位符、请求头、响应指针。
fn validate_custom(settings: &TranslationSettings, has_api_key: bool, errors: &mut Vec<FieldError>) {
    let mut template_placeholders = Vec::new();
    if settings.request_template.trim().is_empty() {
        errors.push(FieldError::TemplateEmpty);
    } else {
        match serde_json::from_str::<serde_json::Value>(&settings.request_template) {
            Err(_) => errors.push(FieldError::TemplateInvalidJson),
            Ok(value) => {
                if !value.is_object() {
                    errors.push(FieldError::TemplateNotObject);
                }
                if let Err(error) = collect_placeholders(&value, &mut template_placeholders) {
                    push_unique(errors, error);
                }
            }
        }
    }
    if settings.response_pointer.trim().is_empty() {
        errors.push(FieldError::PointerEmpty);
    }
    for name in &template_placeholders {
        if !is_known_placeholder(name) {
            push_unique(errors, FieldError::UnknownPlaceholder(name.clone()));
        }
    }
    let mut header_placeholders = Vec::new();
    let mut seen = HashSet::new();
    for header in &settings.headers {
        if !valid_header_name(&header.name) {
            push_unique(errors, FieldError::HeaderNameInvalid);
            continue;
        }
        if !seen.insert(header.name.to_ascii_lowercase()) {
            push_unique(errors, FieldError::HeaderDuplicate(header.name.clone()));
        }
        if header.value.contains(['\r', '\n']) {
            push_unique(errors, FieldError::HeaderValueInvalid);
        }
        if header.name.eq_ignore_ascii_case("content-type") && header.value.trim().is_empty() {
            push_unique(errors, FieldError::HeaderValueInvalid);
        }
        match find_placeholders(&header.value) {
            Err(error) => push_unique(errors, error),
            Ok(names) => {
                for name in names {
                    if !is_known_placeholder(&name) {
                        push_unique(errors, FieldError::UnknownPlaceholder(name));
                    } else {
                        header_placeholders.push(name);
                    }
                }
            }
        }
    }
    if template_placeholders.iter().any(|name| name == "model") && settings.model.trim().is_empty() {
        errors.push(FieldError::ModelPlaceholderWithoutModel);
    }
    let uses_api_key = template_placeholders
        .iter()
        .chain(header_placeholders.iter())
        .any(|name| name == "api_key");
    if uses_api_key && !has_api_key {
        errors.push(FieldError::ApiKeyPlaceholderWithoutKey);
    }
}

fn collect_placeholders(value: &serde_json::Value, out: &mut Vec<String>) -> Result<(), FieldError> {
    match value {
        serde_json::Value::String(text) => {
            out.extend(find_placeholders(text)?);
            Ok(())
        }
        serde_json::Value::Array(items) => {
            for item in items {
                collect_placeholders(item, out)?;
            }
            Ok(())
        }
        serde_json::Value::Object(map) => {
            for value in map.values() {
                collect_placeholders(value, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn push_unique(errors: &mut Vec<FieldError>, error: FieldError) {
    if !errors.contains(&error) {
        errors.push(error);
    }
}

/// 保存设置前：仅当必填项合法时保留 `enabled = true`，非法时置为关闭并返回字段错误。
pub fn normalize_translation_for_save(settings: &mut TranslationSettings, has_api_key: bool) -> Vec<FieldError> {
    let errors = validate_translation_settings(settings, has_api_key);
    if !errors.is_empty() {
        settings.enabled = false;
    }
    errors
}

/// 把字段错误映射为稳定的界面文案键标识（由设置面板翻译）。
pub fn field_error_key(error: &FieldError) -> &'static str {
    match error {
        FieldError::BaseUrlNotHttps => "translation_error_base_url_https",
        FieldError::TargetLanguageEmpty => "translation_error_target_language",
        FieldError::UnsupportedSourceLanguage => "translation_error_source_unsupported",
        FieldError::UnsupportedTargetLanguage => "translation_error_target_unsupported",
        FieldError::ModelEmpty | FieldError::ModelPlaceholderWithoutModel => "translation_error_model",
        FieldError::ApiKeyMissing | FieldError::ApiKeyPlaceholderWithoutKey => "translation_error_api_key",
        FieldError::TimeoutOutOfRange => "translation_error_timeout",
        FieldError::TemplateEmpty
        | FieldError::TemplateInvalidJson
        | FieldError::TemplateNotObject
        | FieldError::UnknownPlaceholder(_) => "translation_error_template",
        FieldError::PointerEmpty => "translation_error_pointer",
        FieldError::HeaderNameInvalid | FieldError::HeaderValueInvalid | FieldError::HeaderDuplicate(_) => {
            "translation_error_headers"
        }
    }
}
