// SPDX-License-Identifier: GPL-3.0-only
//! Bilibili Index-Translate 原生图片翻译协议（ADR 0075）。
//!
//! 仅在用户显式触发并确认上传后调用：把选区截图编码为 PNG Base64，以 OpenAI
//! 兼容的 `image_url` 内容块发送到 `/chat/completions`；复用文本协议的超时、取消与解析。

use std::time::Duration;

use serde_json::{Value, json};

use crate::ocr::RgbImage;
use crate::settings::{INDEX_TRANSLATE_USER_AGENT, ProviderKind, TranslationSettings};

use super::{
    FieldError, HttpMethod, HttpRequest, HttpTransport, RenderedRequest, TranslateError, TranslationResult,
    TranslationToken, language_name_zh, parse_index_response, send_request,
};

/// 图片翻译提示词：按目标语言动态生成，与官方示例一致（简体中文）。
pub fn build_image_prompt(target_language: &str) -> String {
    format!(
        "请将图片中的文字翻译为{}，只输出译文。",
        language_name_zh(target_language)
    )
}

/// 把 RGB 截图编码为 PNG 字节（快速压缩，与导出 PNG 同一编码器）。
pub fn encode_png(image: &RgbImage) -> Result<Vec<u8>, TranslateError> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(|_| TranslateError::ImageEncode)?;
        writer
            .write_image_data(image.rgb())
            .map_err(|_| TranslateError::ImageEncode)?;
    }
    Ok(out)
}

/// 标准 Base64（带 `=` 填充），避免为一次图片上传引入新依赖。
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// 编码截图并生成 `data:image/png;base64,...` URL。
pub fn png_data_url(image: &RgbImage) -> Result<String, TranslateError> {
    let png = encode_png(image)?;
    Ok(format!("data:image/png;base64,{}", base64_encode(&png)))
}

fn endpoint(settings: &TranslationSettings) -> Result<String, FieldError> {
    let base = settings.effective_base_url().trim_end_matches('/');
    if !base.to_ascii_lowercase().starts_with("https://") {
        return Err(FieldError::BaseUrlNotHttps);
    }
    Ok(if base.ends_with("/chat/completions") {
        base.to_string()
    } else {
        format!("{base}/chat/completions")
    })
}

/// 构造原生图片翻译请求（OpenAI 兼容 `content` 数组：文本提示 + `image_url`）。
pub fn build_index_image_payload(
    settings: &TranslationSettings,
    target_language: &str,
    data_url: &str,
) -> Result<RenderedRequest, FieldError> {
    if settings.provider != ProviderKind::IndexTranslate {
        return Err(FieldError::BaseUrlNotHttps);
    }
    let url = endpoint(settings)?;
    let model = settings.effective_model();
    if model.trim().is_empty() {
        return Err(FieldError::ModelEmpty);
    }
    let body: Value = json!({
        "model": model,
        "messages": [{
            "role": "user",
            "content": [
                {"type": "text", "text": build_image_prompt(target_language)},
                {"type": "image_url", "image_url": {"url": data_url}},
            ],
        }],
        "temperature": 0,
        "stream": false,
        "chat_template_kwargs": {"enable_thinking": false},
    });
    let body = serde_json::to_vec(&body).map_err(|_| FieldError::TemplateInvalidJson)?;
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

/// 发送一次原生图片翻译请求；仅在 Index-Translate 原生图片模式下允许。
pub(super) fn send_index_image(
    settings: &TranslationSettings,
    target_language: &str,
    image: &RgbImage,
    transport: &dyn HttpTransport,
    token: &TranslationToken,
) -> Result<TranslationResult, TranslateError> {
    if !settings.uses_native_image() {
        return Err(TranslateError::Config(FieldError::BaseUrlNotHttps));
    }
    let data_url = png_data_url(image)?;
    let rendered = build_index_image_payload(settings, target_language, &data_url).map_err(TranslateError::Config)?;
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
