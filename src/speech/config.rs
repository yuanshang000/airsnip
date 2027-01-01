// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入配置（ADR 0080）：默认关闭；所有枚举手写容错反序列化，未知值回落默认，
//! 避免损坏整份配置（ADR 0047）。

use std::time::Duration;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::asr::signing::{random_user_id, valid_user_id};
mod provider;
pub(crate) use provider::task_id;
pub use provider::{DoubaoSettings, SpeechProvider};

/// 语音输入触发模式：按一下开始识别，再按一下停止（切换式；旧配置的
/// `hold_to_talk` 自动迁移为切换式，避免升级后行为不一致）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SpeechMode {
    /// 按一下开始 / 再按一下停止（当前唯一模式）。
    #[default]
    Toggle,
}

impl SpeechMode {
    pub fn raw(self) -> &'static str {
        match self {
            SpeechMode::Toggle => "toggle",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "toggle" | "hold_to_talk" => SpeechMode::Toggle,
            _ => SpeechMode::default(),
        }
    }
}

/// 识别语言（v1 仅简体中文；字段保留，后续可扩展）。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SpeechLanguage {
    /// 普通话简体中文（`zh-CN`）。
    #[default]
    ZhCn,
}

impl SpeechLanguage {
    pub fn raw(self) -> &'static str {
        match self {
            SpeechLanguage::ZhCn => "zh-CN",
        }
    }
    fn parse(s: &str) -> Self {
        match s {
            "zh-CN" | "zh_CN" | "zh-cn" => SpeechLanguage::ZhCn,
            _ => SpeechLanguage::default(),
        }
    }
    /// vivo ASR 语言代码（v1 仅开放普通话简体中文 `cn`）。
    pub fn vivo_lang(self) -> &'static str {
        match self {
            SpeechLanguage::ZhCn => "cn",
        }
    }
}

fn de_mode<'de, D: Deserializer<'de>>(d: D) -> Result<SpeechMode, D::Error> {
    let s = String::deserialize(d).unwrap_or_default();
    Ok(SpeechMode::parse(&s))
}
fn de_lang<'de, D: Deserializer<'de>>(d: D) -> Result<SpeechLanguage, D::Error> {
    let s = String::deserialize(d).unwrap_or_default();
    Ok(SpeechLanguage::parse(&s))
}
fn ser_mode<S: Serializer>(m: &SpeechMode, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(m.raw())
}
fn ser_lang<S: Serializer>(l: &SpeechLanguage, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(l.raw())
}

/// vivo ASR 参数（`[speech.vivo]`，ADR 0080）：缺省字段逐项回落默认，旧配置无需迁移。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VivoSettings {
    /// 自动标点。
    pub punctuation: bool,
    /// 中文数字转阿拉伯数字。
    pub chinese2digital: bool,
    /// 建连 / started 确认超时（毫秒）。
    pub connection_timeout_ms: u64,
    /// `--end--` 后等待 `data.is_last` 的超时（毫秒）。
    pub final_timeout_ms: u64,
    /// 安装实例稳定的匿名用户 ID（32 位十六进制）；不收集真实设备信息。
    pub user_id: String,
}

impl Default for VivoSettings {
    fn default() -> Self {
        Self {
            punctuation: true,
            chinese2digital: true,
            connection_timeout_ms: 15_000,
            final_timeout_ms: 8_000,
            user_id: String::new(),
        }
    }
}

impl VivoSettings {
    pub fn connection_timeout(&self) -> Duration {
        Duration::from_millis(self.connection_timeout_ms.clamp(1_000, 60_000))
    }

    pub fn final_timeout(&self) -> Duration {
        Duration::from_millis(self.final_timeout_ms.clamp(1_000, 30_000))
    }

    /// 首次启用或 ID 损坏时生成稳定匿名 ID；返回是否发生修改（由调用方持久化）。
    pub fn ensure_user_id(&mut self) -> bool {
        if valid_user_id(&self.user_id) {
            return false;
        }
        match random_user_id() {
            Ok(id) => {
                self.user_id = id;
                true
            }
            Err(_) => false,
        }
    }
}

/// 语音输入设置（`[speech]`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    #[serde(deserialize_with = "provider::de_provider")]
    pub provider: SpeechProvider,
    #[serde(deserialize_with = "provider::de_doubao")]
    pub doubao: DoubaoSettings,
    /// 启用语音输入（默认关闭）：关闭时不启动识别线程、不占用麦克风。
    pub enabled: bool,
    /// 用户已阅读并同意在线识别与麦克风隐私说明。
    pub consent: bool,
    /// 触发模式（按一下开始 / 再按停止）。
    #[serde(deserialize_with = "de_mode", serialize_with = "ser_mode")]
    pub mode: SpeechMode,
    /// 识别语言（v1 简体中文）。
    #[serde(deserialize_with = "de_lang", serialize_with = "ser_lang")]
    pub language: SpeechLanguage,
    /// 自动提交最终文本（默认开）；关闭时弹出原生结果窗供复制。
    pub auto_submit: bool,
    /// 识别期间显示实时预览（默认开）；预览只进浮窗，不写入外部应用。
    pub preview: bool,
    /// 无有效输入焦点时显示原生结果悬浮窗（默认开）。
    pub floating_window: bool,
    /// 语音翻译目标语言（默认英语；来自 `translate::languages` 的代码，未知值按原样保存）。
    pub translate_target: String,
    /// 麦克风设备名或 cpal 设备 ID；空字符串表示系统默认输入设备。
    pub input_device: String,
    /// vivo ASR 协议参数。
    pub vivo: VivoSettings,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: SpeechProvider::Vivo,
            doubao: DoubaoSettings::default(),
            consent: false,
            mode: SpeechMode::Toggle,
            language: SpeechLanguage::ZhCn,
            auto_submit: true,
            preview: true,
            floating_window: true,
            translate_target: "en".into(),
            input_device: String::new(),
            vivo: VivoSettings::default(),
        }
    }
}

impl SpeechSettings {
    /// 运行时隐私同意是否成立：开启且已同意。
    pub fn active(&self) -> bool {
        self.enabled && self.has_consent()
    }

    pub fn has_consent(&self) -> bool {
        match self.provider {
            SpeechProvider::Vivo => self.consent,
            SpeechProvider::Doubao => self.doubao.consent,
        }
    }

    pub fn grant_consent(&mut self) {
        match self.provider {
            SpeechProvider::Vivo => self.consent = true,
            SpeechProvider::Doubao => self.doubao.consent = true,
        }
    }

    pub fn consent_body(&self) -> &'static str {
        use crate::i18n::SpeechKey;
        match self.provider {
            SpeechProvider::Vivo => SpeechKey::ConsentBody.text(),
            SpeechProvider::Doubao => SpeechKey::ConsentDoubao.text(),
        }
    }

    pub fn connection_timeout(&self) -> Duration {
        match self.provider {
            SpeechProvider::Vivo => self.vivo.connection_timeout(),
            SpeechProvider::Doubao => self.doubao.token_timeout() + self.doubao.connection_timeout(),
        }
    }

    pub fn final_timeout(&self) -> Duration {
        match self.provider {
            SpeechProvider::Vivo => self.vivo.final_timeout(),
            SpeechProvider::Doubao => self.doubao.final_timeout(),
        }
    }

    pub fn ensure_identity(&mut self) -> bool {
        match self.provider {
            SpeechProvider::Vivo => self.ensure_vivo_identity(),
            SpeechProvider::Doubao => self.doubao.ensure_identity(),
        }
    }

    /// 首次启用时生成并持久化匿名 user_id；返回配置是否变化。
    pub fn ensure_vivo_identity(&mut self) -> bool {
        self.vivo.ensure_user_id()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let s = SpeechSettings::default();
        assert!(!s.enabled, "默认必须关闭");
        assert!(!s.consent);
        assert_eq!(s.mode, SpeechMode::Toggle);
        assert_eq!(s.language, SpeechLanguage::ZhCn);
        assert!(s.auto_submit && s.preview && s.floating_window);
        assert_eq!(s.translate_target, "en", "语音翻译默认译为英语");
        assert!(s.input_device.is_empty(), "默认使用系统输入设备");
        assert!(s.vivo.punctuation && s.vivo.chinese2digital);
        assert_eq!(s.vivo.connection_timeout_ms, 15_000);
        assert_eq!(s.vivo.final_timeout_ms, 8_000);
        assert!(s.vivo.user_id.is_empty());
    }

    #[test]
    fn legacy_speech_config_keeps_existing_fields_and_defaults_vivo() {
        let s = SpeechSettings::parse_for_test(
            "[speech]\nenabled = true\nconsent = true\nmode = \"toggle\"\nlanguage = \"zh-CN\"\nauto_submit = false\npreview = false\nfloating_window = false\ntranslate_target = \"ja\"\n",
        );
        assert!(s.enabled && s.consent);
        assert!(!s.auto_submit && !s.preview && !s.floating_window);
        assert_eq!(s.translate_target, "ja");
        assert_eq!(s.vivo.connection_timeout_ms, 15_000);
        assert!(s.input_device.is_empty());
    }

    #[test]
    fn nested_vivo_config_round_trips_and_clamps_timeouts() {
        let s = SpeechSettings::parse_for_test(
            "[speech]\ninput_device = \"Mic A\"\n[speech.vivo]\npunctuation = false\nchinese2digital = false\nconnection_timeout_ms = 10\nfinal_timeout_ms = 999999\n",
        );
        assert_eq!(s.input_device, "Mic A");
        assert!(!s.vivo.punctuation && !s.vivo.chinese2digital);
        assert_eq!(s.vivo.connection_timeout().as_millis(), 1_000);
        assert_eq!(s.vivo.final_timeout().as_millis(), 30_000);
        let text = toml::to_string(&s).unwrap();
        let back: SpeechSettings = toml::from_str(&text).unwrap();
        assert_eq!(back.input_device, "Mic A");
        assert!(!back.vivo.punctuation);
    }

    #[test]
    fn anonymous_user_id_is_generated_once_and_kept() {
        let mut s = SpeechSettings::default();
        assert!(s.ensure_vivo_identity());
        let id = s.vivo.user_id.clone();
        assert!(valid_user_id(&id));
        assert!(!s.ensure_vivo_identity(), "已有有效 ID 不得重新生成");
        assert_eq!(s.vivo.user_id, id);
        s.vivo.user_id = "invalid".into();
        assert!(s.ensure_vivo_identity());
        assert!(valid_user_id(&s.vivo.user_id));
        assert_ne!(s.vivo.user_id, id);
    }

    #[test]
    fn unknown_enum_values_fall_back() {
        let s = SpeechSettings::parse_for_test(
            "[speech]\nenabled = true\nconsent = true\nmode = \"weird\"\nlanguage = \"xx-YY\"\nauto_submit = false\n",
        );
        assert!(s.enabled && s.consent && !s.auto_submit);
        assert_eq!(s.mode, SpeechMode::Toggle);
        assert_eq!(s.language, SpeechLanguage::ZhCn);
    }

    #[test]
    fn legacy_hold_mode_migrates_to_toggle() {
        let s = SpeechSettings::parse_for_test("[speech]\nmode = \"hold_to_talk\"\n");
        assert_eq!(s.mode, SpeechMode::Toggle);
    }

    #[test]
    fn round_trip_keeps_known_values() {
        let mut s = SpeechSettings::default();
        s.enabled = true;
        s.consent = true;
        s.preview = false;
        let text = toml::to_string(&s).unwrap();
        let back: SpeechSettings = toml::from_str(&text).unwrap();
        assert_eq!(back.enabled, true);
        assert_eq!(back.consent, true);
        assert_eq!(back.preview, false);
        assert_eq!(back.mode, SpeechMode::Toggle);
        assert_eq!(back.language, SpeechLanguage::ZhCn);
        assert!(text.contains("mode = \"toggle\"") && text.contains("zh-CN"));
    }

    impl SpeechSettings {
        fn parse_for_test(text: &str) -> Self {
            #[derive(Deserialize, Default)]
            struct Wrapper {
                #[serde(default)]
                speech: SpeechSettings,
            }
            toml::from_str::<Wrapper>(text).map(|w| w.speech).unwrap_or_default()
        }
    }
}
