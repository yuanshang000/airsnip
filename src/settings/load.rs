// SPDX-License-Identifier: GPL-3.0-only
//! 配置读取、迁移与落盘（SYS-5 / ADR 0067）：程序所在目录的 `config.toml`
//! （不可写时回退 `%APPDATA%\airsnip\config.toml`，判定见 `super::location`），
//! 字段缺省、引擎损坏与旧格式迁移都在这里；字段定义在 `super::Config`。

use std::path::PathBuf;

use super::Config;

impl Config {
    /// 配置目录（ADR 0067）：优先 exe 同目录，不可写时回退 `%APPDATA%\airsnip`。
    pub fn config_dir() -> PathBuf {
        super::location::dir()
    }

    /// 配置文件路径。
    pub fn config_path() -> PathBuf {
        Self::config_dir().join("config.toml")
    }

    /// 加载配置：文件缺失或解析失败时回退默认值（SYS-5）。
    pub fn load() -> Self {
        // 便携模式首次启动：把旧 `%APPDATA%` 配置原样复制过来（保留旧文件，ADR 0067）
        if super::location::source() == super::location::Source::Portable {
            let old = super::location::appdata_dir().join("config.toml");
            super::location::migrate_legacy(&Self::config_path(), &old);
        }
        let text = std::fs::read_to_string(Self::config_path()).unwrap_or_default();
        let mut cfg = Self::parse_with_migrations(&text);
        // 迁移：旧版共享 modifiers（同时作用于两键）→ 拆分到各键
        let h = &mut cfg.hotkey;
        if h.legacy_modifiers != 0 && h.screenshot_modifiers == 0 && h.pin_modifiers == 0 {
            h.screenshot_modifiers = h.legacy_modifiers;
            h.pin_modifiers = h.legacy_modifiers;
        }
        // 迁移：0.13 开发期的整条路径模板 → 目录 + 文件名（ADR 0041）
        cfg.quick_save.migrate();
        // 迁移（EDT-19）：颜色组缩到 2 纯色 + 1 渐变，清掉指向旧色块的隐藏键
        cfg.toolbar.migrate_swatch_keys();
        cfg
    }

    /// 解析配置文本并做纯字段迁移（不碰磁盘，便于单测）：
    /// - 缺文件 / 空串 / 解析失败 → 默认配置；
    /// - 旧配置只有 `auto_check_update = bool` 时折算为三档 `update_mode`（ADR 0061）。
    pub(crate) fn parse_with_migrations(text: &str) -> Self {
        if text.trim().is_empty() {
            return Config::default();
        }
        let Ok(raw) = toml::from_str::<toml::Value>(text) else {
            return Config::default();
        };
        let has_mode = raw.get("update_mode").is_some();
        let legacy = raw.get("auto_check_update").and_then(|v| v.as_bool());
        // 单字段容错：某个字段类型不对时不要把整份配置打成默认值（ADR 0047 的教训）；
        // 这里先按整体解析，失败时退回默认，只保留能确认的旧 `auto_check_update`。
        let mut tolerant = raw.clone();
        if let Some(translation) = tolerant
            .get_mut("ocr")
            .and_then(toml::Value::as_table_mut)
            .and_then(|ocr| ocr.get_mut("translation"))
            .and_then(toml::Value::as_table_mut)
        {
            if let Some(raw) = translation.get("provider").and_then(toml::Value::as_str)
                && !super::ProviderKind::is_known_raw(raw)
            {
                // 旧的迁移逻辑曾把内置服务强行改回 OpenAI；现在只修正真正未知/已废弃的值。
                translation.insert(
                    "provider".into(),
                    toml::Value::String(super::ProviderKind::default().raw().to_string()),
                );
            }
            let valid_timeout = translation
                .get("timeout_secs")
                .and_then(toml::Value::as_integer)
                .is_some_and(|value| (5..=120).contains(&value));
            if translation.contains_key("timeout_secs") && !valid_timeout {
                translation.insert("timeout_secs".into(), toml::Value::Integer(30));
            }
        }
        let parsed = toml::from_str::<Config>(&toml::to_string(&tolerant).unwrap_or_default());
        let mut cfg = match parsed {
            Ok(c) => c,
            Err(_) => {
                let mut d = Config::default();
                if !has_mode && let Some(legacy) = legacy {
                    d.update_mode = crate::settings::UpdateMode::from_legacy(legacy);
                    d.auto_check_update = legacy;
                }
                return d;
            }
        };
        if !has_mode && let Some(legacy) = legacy {
            cfg.update_mode = crate::settings::UpdateMode::from_legacy(legacy);
            cfg.auto_check_update = legacy;
        }
        // 迁移：语音输入默认热键由 Ctrl+Shift+F8 改为右 Alt；旧默认值的配置随之升级。
        if cfg.hotkey.speech_key == 0x77 && cfg.hotkey.speech_modifiers == 6 {
            cfg.hotkey.speech_key = 0xA5;
            cfg.hotkey.speech_modifiers = 0;
        }
        // 迁移：语音翻译默认由左 Alt + Shift 改为右 Alt + 右 Shift（不占用左 Alt+Shift）。
        if cfg.hotkey.speech_translate_key == 0xA4 && cfg.hotkey.speech_translate_modifiers == 1 << 2 {
            cfg.hotkey.speech_translate_key = 0xA5;
            cfg.hotkey.speech_translate_modifiers = crate::settings::hotkey::MOD_RSHIFT_BIT;
        }
        cfg
    }

    /// 保存配置：自动创建目录，写入失败静默忽略。
    pub fn save(&self) {
        let text = toml::to_string_pretty(self).unwrap_or_default();
        let _ = std::fs::create_dir_all(Self::config_dir());
        let _ = std::fs::write(Self::config_path(), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::ProviderKind;

    #[test]
    fn load_preserves_builtin_translation_providers() {
        for (raw, expected) in [
            ("google_gtx", ProviderKind::GoogleGtx),
            ("bing_web", ProviderKind::BingWeb),
            ("openai_compatible", ProviderKind::OpenAiCompatible),
            ("custom_rest", ProviderKind::CustomRest),
            ("index_translate", ProviderKind::IndexTranslate),
        ] {
            let cfg = Config::parse_with_migrations(&format!("[ocr.translation]\nprovider = \"{raw}\"\n"));
            assert_eq!(
                cfg.ocr.translation.provider, expected,
                "provider={raw} 不得被加载迁移改写"
            );
        }
    }

    #[test]
    fn legacy_speech_default_hotkey_migrates_to_right_alt() {
        let cfg = Config::parse_with_migrations("[hotkey]\nspeech_key = 119\nspeech_modifiers = 6\n");
        assert_eq!(cfg.hotkey.speech_key, 0xA5, "旧默认 Ctrl+Shift+F8 应迁移为右 Alt");
        assert_eq!(cfg.hotkey.speech_modifiers, 0);
        let custom = Config::parse_with_migrations("[hotkey]\nspeech_key = 120\nspeech_modifiers = 6\n");
        assert_eq!(custom.hotkey.speech_key, 120, "用户自定义热键不得被迁移改写");
        assert_eq!(custom.hotkey.speech_modifiers, 6);
    }

    #[test]
    fn legacy_speech_translate_default_migrates_to_right_alt_right_shift() {
        let cfg =
            Config::parse_with_migrations("[hotkey]\nspeech_translate_key = 164\nspeech_translate_modifiers = 4\n");
        assert_eq!(cfg.hotkey.speech_translate_key, 0xA5, "右 Alt");
        assert_eq!(
            cfg.hotkey.speech_translate_modifiers,
            crate::settings::hotkey::MOD_RSHIFT_BIT,
            "右 Shift"
        );
        let d = crate::settings::HotkeyConfig::default();
        assert_eq!(d.speech_translate_key, 0xA5);
        assert_eq!(d.speech_translate_modifiers, crate::settings::hotkey::MOD_RSHIFT_BIT);
    }

    #[test]
    fn translation_provider_defaults_to_builtin_google() {
        assert_eq!(
            Config::default().ocr.translation.provider,
            ProviderKind::GoogleGtx,
            "默认翻译接口应为内置 Google 翻译（GTX）"
        );
        assert_eq!(
            Config::parse_with_migrations("[ocr.translation]\nenabled = true\n")
                .ocr
                .translation
                .provider,
            ProviderKind::GoogleGtx
        );
    }
}
