// SPDX-License-Identifier: GPL-3.0-only
//! 翻译端点配置（ADR 0069 / 0075）：Provider 枚举、截图翻译模式与 `TranslationSettings`。
//! 自 `ocr.rs` 拆出以保持单文件 ≤300 行；所有自定义枚举手写容错反序列化（ADR 0047 / SET-04）。

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use super::provider::{INDEX_TRANSLATE_DEFAULT_BASE_URL, INDEX_TRANSLATE_DEFAULT_MODEL, ProviderKind};

/// 截图翻译模式（ADR 0075）：本地 OCR + 文本翻译，或 Index-Translate 原生图片翻译。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub enum ScreenshotTranslateMode {
    #[serde(rename = "ocr_text")]
    #[default]
    OcrText,
    #[serde(rename = "native_image")]
    NativeImage,
}

impl ScreenshotTranslateMode {
    pub const ALL: [ScreenshotTranslateMode; 2] =
        [ScreenshotTranslateMode::OcrText, ScreenshotTranslateMode::NativeImage];

    pub fn raw(self) -> &'static str {
        match self {
            Self::OcrText => "ocr_text",
            Self::NativeImage => "native_image",
        }
    }

    fn from_raw(value: &str) -> Self {
        if value == "native_image" {
            Self::NativeImage
        } else {
            Self::OcrText
        }
    }
}

impl<'de> Deserialize<'de> for ScreenshotTranslateMode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ModeVisitor;
        impl<'de> Visitor<'de> for ModeVisitor {
            type Value = ScreenshotTranslateMode;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("screenshot translation mode string")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::from_raw(value))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::from_raw(&value))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(ScreenshotTranslateMode::default())
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(ScreenshotTranslateMode::default())
            }
        }
        deserializer.deserialize_any(ModeVisitor)
    }
}

/// 自定义 REST 请求头条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HeaderEntry {
    pub name: String,
    pub value: String,
}

pub const DEFAULT_TIMEOUT_SECS: u32 = 30;

fn default_timeout() -> u32 {
    DEFAULT_TIMEOUT_SECS
}

fn valid_timeout(value: u64) -> Option<u32> {
    (5..=120).contains(&value).then_some(value as u32)
}

fn de_timeout<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    struct TimeoutVisitor;
    impl<'de> Visitor<'de> for TimeoutVisitor {
        type Value = u32;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("timeout seconds between 5 and 120")
        }
        fn visit_u64<E: de::Error>(self, v: u64) -> Result<Self::Value, E> {
            Ok(valid_timeout(v).unwrap_or(DEFAULT_TIMEOUT_SECS))
        }
        fn visit_i64<E: de::Error>(self, v: i64) -> Result<Self::Value, E> {
            Ok(if v >= 0 {
                valid_timeout(v as u64).unwrap_or(DEFAULT_TIMEOUT_SECS)
            } else {
                DEFAULT_TIMEOUT_SECS
            })
        }
        fn visit_f64<E: de::Error>(self, v: f64) -> Result<Self::Value, E> {
            if v.is_finite() && v >= 0.0 && v.fract() == 0.0 {
                Ok(valid_timeout(v as u64).unwrap_or(DEFAULT_TIMEOUT_SECS))
            } else {
                Ok(DEFAULT_TIMEOUT_SECS)
            }
        }
        fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
            Ok(value
                .trim()
                .parse::<u64>()
                .ok()
                .and_then(valid_timeout)
                .unwrap_or(DEFAULT_TIMEOUT_SECS))
        }
        fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
            self.visit_str(&value)
        }
        fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
            Ok(DEFAULT_TIMEOUT_SECS)
        }
        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(DEFAULT_TIMEOUT_SECS)
        }
        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Ok(DEFAULT_TIMEOUT_SECS)
        }
        fn visit_some<D2: Deserializer<'de>>(self, d: D2) -> Result<Self::Value, D2::Error> {
            d.deserialize_any(TimeoutVisitor)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            while seq.next_element::<IgnoredAny>()?.is_some() {}
            Ok(DEFAULT_TIMEOUT_SECS)
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
            Ok(DEFAULT_TIMEOUT_SECS)
        }
    }
    deserializer.deserialize_any(TimeoutVisitor)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationSettings {
    pub enabled: bool,
    #[serde(deserialize_with = "ProviderKind::deserialize")]
    pub provider: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub source_language: String,
    pub target_language: String,
    #[serde(default = "default_timeout", deserialize_with = "de_timeout")]
    pub timeout_secs: u32,
    pub headers: Vec<HeaderEntry>,
    pub request_template: String,
    pub response_pointer: String,
    /// 截图翻译模式：仅 Index-Translate 支持原生图片翻译；旧配置缺省为本地 OCR + 文本。
    #[serde(deserialize_with = "ScreenshotTranslateMode::deserialize")]
    pub screenshot_mode: ScreenshotTranslateMode,
    /// Google 人机验证（ADR 0079）：识别到 `/sorry` 拦截时展示专门提示。
    pub google_verify_hint: bool,
    /// Google 人机验证（ADR 0079）：允许打开系统浏览器并在验证后手动重试（实验性）。
    pub google_verify_recovery: bool,
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: ProviderKind::GoogleGtx,
            base_url: String::new(),
            model: String::new(),
            source_language: "auto".into(),
            target_language: crate::translate::languages::DEFAULT_TARGET.into(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            headers: Vec::new(),
            request_template: String::new(),
            response_pointer: String::new(),
            screenshot_mode: ScreenshotTranslateMode::OcrText,
            google_verify_hint: true,
            google_verify_recovery: true,
        }
    }
}

impl TranslationSettings {
    /// 生效的 API 地址：Index-Translate 留空时回落官方默认地址；其它 Provider 保持原样。
    pub fn effective_base_url(&self) -> &str {
        let trimmed = self.base_url.trim();
        if trimmed.is_empty() && self.provider == ProviderKind::IndexTranslate {
            INDEX_TRANSLATE_DEFAULT_BASE_URL
        } else {
            trimmed
        }
    }

    /// 生效的模型：Index-Translate 留空时回落官方默认模型。
    pub fn effective_model(&self) -> &str {
        let trimmed = self.model.trim();
        if trimmed.is_empty() && self.provider == ProviderKind::IndexTranslate {
            INDEX_TRANSLATE_DEFAULT_MODEL
        } else {
            trimmed
        }
    }

    /// 当前配置是否应使用 Index-Translate 原生图片翻译（其它 Provider 自动回落到 OCR 文本模式）。
    pub fn uses_native_image(&self) -> bool {
        self.provider == ProviderKind::IndexTranslate && self.screenshot_mode == ScreenshotTranslateMode::NativeImage
    }
}
