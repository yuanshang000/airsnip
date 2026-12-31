// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入配置（ADR 0072）：默认关闭；所有枚举手写容错反序列化，未知值回落默认，
//! 避免损坏整份配置（ADR 0047）。

use serde::{Deserialize, Deserializer, Serialize, Serializer};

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

/// 语音输入设置（`[speech]`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    /// 启用语音输入（默认关闭）：关闭时不初始化 WebView2。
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
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            consent: false,
            mode: SpeechMode::Toggle,
            language: SpeechLanguage::ZhCn,
            auto_submit: true,
            preview: true,
            floating_window: true,
            translate_target: "en".into(),
        }
    }
}

impl SpeechSettings {
    /// 运行时隐私同意是否成立：开启且已同意。
    pub fn active(&self) -> bool {
        self.enabled && self.consent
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
