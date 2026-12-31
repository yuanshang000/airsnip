// SPDX-License-Identifier: GPL-3.0-only
//! OCR 与翻译配置（ADR 0069）：只保存组件路径和翻译端点，不保存 API Key 明文。
//! Provider / 超时字段手写容错反序列化（ADR 0047 / SET-04）：非法值回落默认，不连累整份配置。

use std::path::{Path, PathBuf};

use serde::de::{self, Deserializer, IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::ocr::{OcrConfig, resolve_ocr_runtime};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct OcrSettings {
    pub enabled: bool,
    pub dll_path: Option<String>,
    pub det_model: Option<String>,
    pub rec_model: Option<String>,
    pub dictionary: Option<String>,
    /// 组件清单的 HTTPS 来源；为空时使用内置默认地址（仅用户显式点击时联网）。
    pub manifest_url: Option<String>,
    pub translation: TranslationSettings,
}

impl Default for OcrSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            dll_path: None,
            det_model: None,
            rec_model: None,
            dictionary: None,
            manifest_url: None,
            translation: TranslationSettings::default(),
        }
    }
}

/// 翻译服务提供方类型（ADR 0069 / 0071）。手写容错反序列化：未知字符串或非字符串类型都回落
/// 默认的内置 Google 翻译（GTX），不使 `Config` 解析失败而重置其它字段（ADR 0047 / SET-04）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub enum ProviderKind {
    #[serde(rename = "google_gtx")]
    #[default]
    GoogleGtx,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    #[serde(rename = "custom_rest")]
    CustomRest,
    #[serde(rename = "bing_web")]
    BingWeb,
}

impl ProviderKind {
    /// 下拉顺序：默认内置 Google 翻译排在最前，旧版 OpenAI 兼容设置仍保留。
    pub const ALL: [ProviderKind; 4] = [
        ProviderKind::GoogleGtx,
        ProviderKind::OpenAiCompatible,
        ProviderKind::CustomRest,
        ProviderKind::BingWeb,
    ];

    /// 配置里可持久化的全部字符串；`Config::load` 的迁移校验与反序列化共用这一份。
    pub const RAW_VALUES: [&'static str; 4] = ["google_gtx", "openai_compatible", "custom_rest", "bing_web"];

    pub fn is_known_raw(value: &str) -> bool {
        Self::RAW_VALUES.contains(&value)
    }

    /// 持久化字符串（与 serde rename 保持一致）。
    pub fn raw(self) -> &'static str {
        match self {
            Self::GoogleGtx => "google_gtx",
            Self::OpenAiCompatible => "openai_compatible",
            Self::CustomRest => "custom_rest",
            Self::BingWeb => "bing_web",
        }
    }

    fn from_raw(value: &str) -> Self {
        match value {
            "openai_compatible" => Self::OpenAiCompatible,
            "custom_rest" => Self::CustomRest,
            "bing_web" => Self::BingWeb,
            "google_gtx" => Self::GoogleGtx,
            _ => Self::GoogleGtx,
        }
    }

    /// 内置网页接口：无需 Base URL、模型或 API Key。
    pub fn is_builtin(self) -> bool {
        matches!(self, Self::GoogleGtx | Self::BingWeb)
    }
}

impl<'de> Deserialize<'de> for ProviderKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ProviderVisitor;
        impl<'de> Visitor<'de> for ProviderVisitor {
            type Value = ProviderKind;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("translation provider string")
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(ProviderKind::from_raw(value))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(ProviderKind::from_raw(&value))
            }
            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(ProviderKind::default())
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(ProviderKind::default())
            }
            fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(ProviderKind::default())
            }
        }
        deserializer.deserialize_any(ProviderVisitor)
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
        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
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
        }
    }
}

impl OcrSettings {
    /// 手动配置的四个绝对路径（全部填齐才算有效）。
    fn manual_runtime_config(&self) -> Option<OcrConfig> {
        Some(OcrConfig {
            dll_path: PathBuf::from(self.dll_path.as_deref()?),
            det_model: PathBuf::from(self.det_model.as_deref()?),
            rec_model: PathBuf::from(self.rec_model.as_deref()?),
            dictionary: PathBuf::from(self.dictionary.as_deref()?),
        })
    }

    /// 在指定配置目录下解析 OCR 运行配置：手动路径优先，其次读取 `components\ocr\current`。
    pub fn runtime_config_in(&self, config_dir: &Path) -> Option<OcrConfig> {
        if let Some(config) = self.manual_runtime_config() {
            return Some(config);
        }
        let manager = crate::component::ComponentManager::new(config_dir.join("components").join("ocr"));
        manager.ocr_config()
    }

    /// 默认配置目录下的 OCR 运行配置（兼容旧调用点；新代码应使用 `resolve_runtime`）。
    pub fn runtime_config(&self) -> Option<OcrConfig> {
        self.runtime_config_in(&crate::settings::Config::config_dir())
    }

    /// 解析 OCR 运行状态：已就绪 / 组件缺失 / 组件损坏。
    pub fn resolve_runtime(&self) -> crate::ocr::OcrRuntimeState {
        resolve_ocr_runtime(&crate::settings::Config::config_dir(), self)
    }

    /// 组件清单来源（用户显式点击时才联网）：环境变量优先，其次配置，最后内置地址。
    pub fn manifest_url(&self) -> String {
        if let Ok(url) = std::env::var("AIRSNIP_OCR_MANIFEST_URL")
            && url.starts_with("https://")
        {
            return url;
        }
        if let Some(url) = self.manifest_url.as_deref()
            && url.starts_with("https://")
        {
            return url.to_string();
        }
        "https://github.com/yuanshang000/airsnip/releases/latest/download/ocr-manifest.json".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_paths_are_tolerant_and_key_is_not_a_field() {
        let settings: OcrSettings = toml::from_str("[translation]\nenabled = true\n").unwrap();
        let empty = std::env::temp_dir().join("airsnip-ocr-runtime-empty");
        assert!(settings.runtime_config_in(&empty).is_none());
        let encoded = toml::to_string(&settings).unwrap();
        assert!(!encoded.to_ascii_lowercase().contains("api_key"));
    }

    #[test]
    fn runtime_config_requires_all_component_files() {
        let mut settings = OcrSettings::default();
        settings.dll_path = Some("a.dll".into());
        settings.det_model = Some("det".into());
        settings.rec_model = Some("rec".into());
        assert!(settings.manual_runtime_config().is_none());
        settings.dictionary = Some("dict".into());
        assert!(settings.manual_runtime_config().is_some());
    }

    #[test]
    fn builtin_provider_values_parse_and_unknown_falls_back() {
        for (raw, expected) in [
            ("google_gtx", ProviderKind::GoogleGtx),
            ("bing_web", ProviderKind::BingWeb),
        ] {
            let parsed: OcrSettings = toml::from_str(&format!("[translation]\nprovider = \"{raw}\"\n")).unwrap();
            assert_eq!(parsed.translation.provider, expected);
        }
        let parsed: OcrSettings = toml::from_str("[translation]\nprovider = \"unknown\"\n").unwrap();
        assert_eq!(parsed.translation.provider, ProviderKind::GoogleGtx);
    }

    #[test]
    fn provider_and_timeout_tolerate_non_string_and_non_number() {
        let raw = r#"
[translation]
provider = 7
timeout_secs = true
"#;
        let parsed: OcrSettings = toml::from_str(raw).expect("非字符串 provider 不得让整份配置失败");
        assert_eq!(parsed.translation.provider, ProviderKind::GoogleGtx);
        assert_eq!(parsed.translation.timeout_secs, DEFAULT_TIMEOUT_SECS);

        let raw = r#"
[translation]
provider = "custom_rest"
timeout_secs = 999
"#;
        let parsed: OcrSettings = toml::from_str(raw).unwrap();
        assert_eq!(parsed.translation.provider, ProviderKind::CustomRest);
        assert_eq!(parsed.translation.timeout_secs, DEFAULT_TIMEOUT_SECS);
    }
}
