// SPDX-License-Identifier: GPL-3.0-only
//! 规格测试共用夹具。

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::ocr::{OcrLine, OcrRect};
use crate::settings::{HeaderEntry, ProviderKind, ScreenshotTranslateMode, TranslationSettings};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

/// 每个测试独立的临时目录；同名重复调用也会拿到不同路径。
pub fn temp_dir(tag: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("airsnip-spec-{tag}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

pub fn ocr_line(text: &str, x: i32, y: i32) -> OcrLine {
    OcrLine {
        text: text.to_string(),
        confidence: 0.99,
        bbox: OcrRect {
            x,
            y,
            width: 10,
            height: 10,
        },
    }
}

/// 合法的 OpenAI Compatible 翻译配置（带已保存密钥）。
pub fn openai_settings() -> TranslationSettings {
    TranslationSettings {
        enabled: true,
        provider: ProviderKind::OpenAiCompatible,
        base_url: "https://api.example.com/v1/".into(),
        model: "m".into(),
        source_language: "auto".into(),
        target_language: "zh-Hans".into(),
        timeout_secs: 30,
        headers: Vec::new(),
        request_template: String::new(),
        response_pointer: String::new(),
        screenshot_mode: ScreenshotTranslateMode::OcrText,
        google_verify_hint: true,
        google_verify_recovery: true,
    }
}

/// 合法的自定义 REST 翻译配置。
pub fn custom_settings() -> TranslationSettings {
    TranslationSettings {
        enabled: true,
        provider: ProviderKind::CustomRest,
        base_url: "https://api.example.com/v1/translate".into(),
        model: "m".into(),
        source_language: "auto".into(),
        target_language: "zh-Hans".into(),
        timeout_secs: 30,
        headers: vec![HeaderEntry {
            name: "X-Api-Key".into(),
            value: "{{api_key}}".into(),
        }],
        request_template:
            r#"{"model":"{{model}}","text":"{{text}}","from":"{{source_language}}","to":"{{target_language}}"}"#.into(),
        response_pointer: "/translation".into(),
        screenshot_mode: ScreenshotTranslateMode::OcrText,
        google_verify_hint: true,
        google_verify_recovery: true,
    }
}
