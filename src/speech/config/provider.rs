// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-001/003/004：渠道、逐字段容错配置与独立隐私同意（ADR 0081）。

use super::super::asr::AsrError;
use serde::{Deserialize, Deserializer, Serialize};
use std::time::Duration;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechProvider {
    #[default]
    Vivo,
    Doubao,
}

impl SpeechProvider {
    pub const ALL: [Self; 2] = [Self::Vivo, Self::Doubao];
    pub fn name(self) -> &'static str {
        use crate::i18n::SpeechKey;
        match self {
            Self::Vivo => SpeechKey::ProviderVivo.text(),
            Self::Doubao => SpeechKey::ProviderDoubao.text(),
        }
    }
}

pub(super) fn de_provider<'de, Decoder: Deserializer<'de>>(decoder: Decoder) -> Result<SpeechProvider, Decoder::Error> {
    let value = toml::Value::deserialize(decoder)?;
    Ok(match value.as_str() {
        Some("doubao") => SpeechProvider::Doubao,
        _ => SpeechProvider::Vivo,
    })
}

#[derive(Clone, Serialize)]
pub struct DoubaoSettings {
    pub consent: bool,
    pub did: String,
    pub token_timeout_ms: u64,
    pub connection_timeout_ms: u64,
    pub final_timeout_ms: u64,
}

impl std::fmt::Debug for DoubaoSettings {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DoubaoSettings")
            .field("consent", &self.consent)
            .finish_non_exhaustive()
    }
}

impl Default for DoubaoSettings {
    fn default() -> Self {
        Self {
            consent: false,
            did: String::new(),
            token_timeout_ms: 10_000,
            connection_timeout_ms: 15_000,
            final_timeout_ms: 10_000,
        }
    }
}

pub(super) fn de_doubao<'de, Decoder: Deserializer<'de>>(decoder: Decoder) -> Result<DoubaoSettings, Decoder::Error> {
    let value = toml::Value::deserialize(decoder)?;
    let defaults = DoubaoSettings::default();
    let number = |key: &str, default| {
        value
            .get(key)
            .and_then(toml::Value::as_integer)
            .and_then(|number| u64::try_from(number).ok())
            .unwrap_or(default)
    };
    Ok(DoubaoSettings {
        consent: value.get("consent").and_then(toml::Value::as_bool).unwrap_or(false),
        did: value
            .get("did")
            .and_then(toml::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        token_timeout_ms: number("token_timeout_ms", defaults.token_timeout_ms),
        connection_timeout_ms: number("connection_timeout_ms", defaults.connection_timeout_ms),
        final_timeout_ms: number("final_timeout_ms", defaults.final_timeout_ms),
    })
}

impl DoubaoSettings {
    pub fn token_timeout(&self) -> Duration {
        Duration::from_millis(self.token_timeout_ms.clamp(1_000, 30_000))
    }
    pub fn connection_timeout(&self) -> Duration {
        Duration::from_millis(self.connection_timeout_ms.clamp(1_000, 60_000))
    }
    pub fn final_timeout(&self) -> Duration {
        Duration::from_millis(self.final_timeout_ms.clamp(1_000, 30_000))
    }
    pub fn ensure_identity(&mut self) -> bool {
        if self.did.len() == 16 && self.did.starts_with('7') && self.did.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        let mut random = [0; 8];
        if getrandom::fill(&mut random).is_err() {
            return false;
        }
        self.did = format!("7{:015}", u64::from_le_bytes(random) % 1_000_000_000_000_000);
        true
    }
}

pub(crate) fn task_id() -> Result<String, AsrError> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| AsrError::new("config", "random source unavailable"))?;
    random[6] = (random[6] & 15) | 64;
    random[8] = (random[8] & 63) | 128;
    let hex: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::config::SpeechSettings;

    #[test]
    fn malformed_channel_and_nested_values_preserve_other_settings() {
        for provider in ["123", "[]", "{}", "\"future\""] {
            let text = format!(
                "provider={provider}\nauto_submit=false\n[doubao]\nconsent=\"bad\"\ndid=123\nfinal_timeout_ms=-1\n"
            );
            let settings: SpeechSettings = toml::from_str(&text).unwrap();
            assert_eq!(settings.provider, SpeechProvider::Vivo);
            assert!(!settings.auto_submit);
            assert!(!settings.doubao.consent);
            assert_eq!(settings.doubao.final_timeout_ms, 10_000);
        }
    }

    #[test]
    fn separate_consent_and_identity_round_trip() {
        let mut settings = SpeechSettings {
            provider: SpeechProvider::Doubao,
            enabled: true,
            consent: true,
            ..Default::default()
        };
        assert!(!settings.active());
        settings.grant_consent();
        assert!(settings.active());
        assert!(settings.ensure_identity());
        let identity = settings.doubao.did.clone();
        assert!(!settings.ensure_identity());
        let restored: SpeechSettings = toml::from_str(&toml::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.doubao.did, identity);
        assert!(restored.active());
        assert_eq!(restored.provider, SpeechProvider::Doubao);
    }
}
