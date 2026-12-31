// SPDX-License-Identifier: GPL-3.0-only
//! OCR 与翻译配置（ADR 0069 / 0075）：只保存组件路径和翻译端点，不保存 API Key 明文。
//! 翻译端点与 Provider 定义自 `translation.rs` 拆分并在此重导出，保持原有路径兼容。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ocr::{OcrConfig, resolve_ocr_runtime};

pub use super::provider::{
    INDEX_TRANSLATE_DEFAULT_BASE_URL, INDEX_TRANSLATE_DEFAULT_MODEL, INDEX_TRANSLATE_USER_AGENT, ProviderKind,
};
pub use super::translation::{DEFAULT_TIMEOUT_SECS, HeaderEntry, ScreenshotTranslateMode, TranslationSettings};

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
        "https://github.com/yuanshang000/airsnip/releases/download/ocr-component-v5.0.0a18/ocr-manifest.json"
            .to_string()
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
            ("index_translate", ProviderKind::IndexTranslate),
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

    #[test]
    fn screenshot_mode_is_tolerant_and_defaults_to_ocr_text() {
        let old: OcrSettings = toml::from_str("[translation]\nprovider = \"index_translate\"\n").unwrap();
        assert_eq!(old.translation.screenshot_mode, ScreenshotTranslateMode::OcrText);
        let native: OcrSettings = toml::from_str("[translation]\nscreenshot_mode = \"native_image\"\n").unwrap();
        assert_eq!(native.translation.screenshot_mode, ScreenshotTranslateMode::NativeImage);
        let bad: OcrSettings =
            toml::from_str("[translation]\nscreenshot_mode = \"future_mode\"\nenabled = true\n").unwrap();
        assert_eq!(bad.translation.screenshot_mode, ScreenshotTranslateMode::OcrText);
        assert!(bad.translation.enabled, "未知模式不得导致整份配置重置");
    }
}
