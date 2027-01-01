// SPDX-License-Identifier: GPL-3.0-only
//! 翻译服务提供方与 Index-Translate 预设（ADR 0069 / 0071 / 0075）。
//! Provider 枚举手写容错反序列化（ADR 0047 / SET-04）：未知值回落默认 Google。

use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

/// Bilibili Index-Translate 默认 API 地址与模型（用户可在设置页修改）。
pub const INDEX_TRANSLATE_DEFAULT_BASE_URL: &str = "https://index-translate.bilibili.com/v1";
pub const INDEX_TRANSLATE_DEFAULT_MODEL: &str = "Index-Translate-35B-A3B";
/// 官方客户端要求的 User-Agent（服务端 WAF 可能拒绝缺失该头的请求）。
pub const INDEX_TRANSLATE_USER_AGENT: &str = "Index-Translate-Client/1.0";

/// 翻译服务提供方类型（ADR 0069 / 0071 / 0075）。手写容错反序列化：未知字符串或非字符串
/// 类型都回落默认的内置 Google 翻译（GTX），不使 `Config` 解析失败而重置其它字段。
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
    #[serde(rename = "index_translate")]
    IndexTranslate,
    #[serde(rename = "doubao_ime")]
    DoubaoIme,
}

impl ProviderKind {
    /// 下拉顺序：默认内置 Google 翻译排在最前，旧版 OpenAI 兼容设置仍保留。
    pub const ALL: [ProviderKind; 6] = [
        ProviderKind::GoogleGtx,
        ProviderKind::OpenAiCompatible,
        ProviderKind::CustomRest,
        ProviderKind::BingWeb,
        ProviderKind::IndexTranslate,
        ProviderKind::DoubaoIme,
    ];

    /// 配置里可持久化的全部字符串；`Config::load` 的迁移校验与反序列化共用这一份。
    pub const RAW_VALUES: [&'static str; 6] = [
        "google_gtx",
        "openai_compatible",
        "custom_rest",
        "bing_web",
        "index_translate",
        "doubao_ime",
    ];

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
            Self::IndexTranslate => "index_translate",
            Self::DoubaoIme => "doubao_ime",
        }
    }

    fn from_raw(value: &str) -> Self {
        match value {
            "openai_compatible" => Self::OpenAiCompatible,
            "custom_rest" => Self::CustomRest,
            "bing_web" => Self::BingWeb,
            "index_translate" => Self::IndexTranslate,
            "doubao_ime" => Self::DoubaoIme,
            "google_gtx" => Self::GoogleGtx,
            _ => Self::GoogleGtx,
        }
    }

    /// 内置网页接口：无需 Base URL、模型或 API Key。
    pub fn is_builtin(self) -> bool {
        matches!(self, Self::GoogleGtx | Self::BingWeb | Self::DoubaoIme)
    }

    /// 是否需要保存 API Key：Index-Translate 无需密钥，且绝不附带旧 OpenAI 密钥。
    pub fn requires_api_key(self) -> bool {
        !self.is_builtin() && self != Self::IndexTranslate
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
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(ProviderKind::default())
            }
        }
        deserializer.deserialize_any(ProviderVisitor)
    }
}
