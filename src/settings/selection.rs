// SPDX-License-Identifier: GPL-3.0-only
//! 全局划词翻译配置（`[selection_translate]`）。
//!
//! 所有字段带 serde 默认值：旧配置文件没有这一节时自动补齐，不触发整份配置重置（ADR 0047）。

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionTranslateSettings {
    /// 全局划词翻译总开关（默认开；不会在选中文本时自动发送，必须点击小蓝点）。
    pub enabled: bool,
    /// 预留：自动翻译开关（默认关；当前版本仍要求用户点击小蓝点，不自动上传）。
    pub auto_translate: bool,
    /// 悬浮球（小圆点）直径（DIP，8–12）。
    pub button_size: u32,
    /// 悬浮球颜色（十六进制 RGB，如 `#E86B9E`）。
    pub dot_color: String,
    /// 小蓝点自动隐藏时间（毫秒，悬停暂停计时）。
    pub auto_hide_ms: u32,
    /// 可触发翻译的最小文本长度（字符数）。
    pub min_text_length: usize,
    /// 允许收集的最大文本长度（字符数，超出截断）。
    pub max_text_length: usize,
    /// 剪贴板兼容模式（默认关）：仅在用户显式开启后，UIA 取不到选区时尝试安全复制。
    pub clipboard_fallback: bool,
    /// 结果窗口默认置顶（默认开）。
    pub result_always_on_top: bool,
    /// 翻译完成后自动复制译文（默认关）。
    pub auto_copy_result: bool,
    /// 排除的进程名列表（不区分大小写，如 `keepass.exe`）：不采集、不显示按钮、不翻译。
    pub excluded_processes: Vec<String>,
}

/// 默认悬浮球颜色（粉色，参考沉浸式翻译划词小圆点）。
pub const DEFAULT_DOT_COLOR: &str = "#E86B9E";

impl Default for SelectionTranslateSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_translate: false,
            button_size: 10,
            dot_color: DEFAULT_DOT_COLOR.to_string(),
            auto_hide_ms: 5000,
            min_text_length: 1,
            max_text_length: 10000,
            clipboard_fallback: false,
            result_always_on_top: true,
            auto_copy_result: false,
            excluded_processes: Vec::new(),
        }
    }
}

impl SelectionTranslateSettings {
    /// 规范化运行时参数，避免损坏配置导致按钮尺寸 / 超时异常。
    pub fn normalized(mut self) -> Self {
        self.button_size = self.button_size.clamp(8, 12);
        self.dot_color = normalize_hex_color(&self.dot_color).unwrap_or_else(|| DEFAULT_DOT_COLOR.to_string());
        self.auto_hide_ms = self.auto_hide_ms.clamp(1000, 60000);
        self.min_text_length = self.min_text_length.clamp(1, 1000);
        self.max_text_length = self.max_text_length.clamp(self.min_text_length, 100000);
        self.excluded_processes = self
            .excluded_processes
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        self
    }

    /// 悬浮球 RGB 颜色（配置损坏时回落默认粉色）。
    pub fn dot_rgb(&self) -> [u8; 3] {
        parse_hex_rgb(&self.dot_color).unwrap_or([0xE8, 0x6B, 0x9E])
    }

    /// 解析设置页输入的一行进程名（逗号 / 空格 / 分号分隔）。
    pub fn parse_process_list(text: &str) -> Vec<String> {
        text.split(|c: char| matches!(c, ',' | ';' | '，' | '；' | '、') || c.is_whitespace())
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// 进程是否被排除（用户列表 + 内置密码管理器保守名单）。
    pub fn is_excluded_process(&self, exe_name: &str) -> bool {
        let name = exe_name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return false;
        }
        const BUILTIN: &[&str] = &[
            "keepass.exe",
            "keepassxc.exe",
            "keepassxc-proxy.exe",
            "bitwarden.exe",
            "1password.exe",
            "1passwordtray.exe",
            "lastpass.exe",
            "enpass.exe",
            "dashlane.exe",
            "keeper.exe",
            "roboform.exe",
            "strongbox.exe",
        ];
        BUILTIN.contains(&name.as_str()) || self.excluded_processes.iter().any(|p| p == &name)
    }

    /// 校验并截断待翻译文本；不满足长度约束返回 `None`。
    pub fn accept_text(&self, text: &str) -> Option<String> {
        let trimmed = text.trim();
        let count = trimmed.chars().count();
        if count < self.min_text_length.max(1) {
            return None;
        }
        Some(trimmed.chars().take(self.max_text_length.max(1)).collect())
    }
}

/// 解析 `#RRGGBB` / `RRGGBB`（也接受 `#RGB`）为 RGB。
pub fn parse_hex_rgb(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() == 3 {
        let mut out = [0u8; 3];
        for (i, c) in t.chars().enumerate() {
            let v = c.to_digit(16)? as u8;
            out[i] = v * 17;
        }
        return Some(out);
    }
    if t.len() != 6 || !t.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some([r, g, b])
}

/// 规范化为 `#RRGGBB`；无法解析返回 None。
pub fn normalize_hex_color(text: &str) -> Option<String> {
    let rgb = parse_hex_rgb(text)?;
    Some(format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = SelectionTranslateSettings::default();
        assert!(c.enabled);
        assert!(!c.auto_translate);
        assert_eq!(c.button_size, 10);
        assert_eq!(c.dot_color, DEFAULT_DOT_COLOR);
        assert_eq!(c.dot_rgb(), [0xE8, 0x6B, 0x9E]);
        assert_eq!(c.auto_hide_ms, 5000);
        assert_eq!(c.min_text_length, 1);
        assert_eq!(c.max_text_length, 10000);
        assert!(!c.clipboard_fallback);
        assert!(c.result_always_on_top);
        assert!(!c.auto_copy_result);
        assert!(c.excluded_processes.is_empty());
    }

    #[test]
    fn missing_section_deserializes_to_defaults() {
        let cfg: crate::settings::Config = toml::from_str("").expect("空配置必须可解析");
        assert!(cfg.selection_translate.enabled);
        assert_eq!(cfg.selection_translate.button_size, 10);
        let partial: crate::settings::Config =
            toml::from_str("[selection_translate]\nenabled = false\n").expect("缺字段自动补齐");
        assert!(!partial.selection_translate.enabled);
        assert_eq!(partial.selection_translate.auto_hide_ms, 5000);
    }

    #[test]
    fn excluded_processes_ignore_case_and_include_password_managers() {
        let mut c = SelectionTranslateSettings::default();
        assert!(c.is_excluded_process("KeePass.exe"), "内置密码管理器始终排除");
        assert!(!c.is_excluded_process("notepad.exe"));
        c.excluded_processes = SelectionTranslateSettings::parse_process_list("Foo.EXE, bar.exe；baz");
        assert!(c.is_excluded_process("foo.exe"));
        assert!(c.is_excluded_process("BAR.exe"));
        assert!(c.is_excluded_process("baz"));
    }

    #[test]
    fn accept_text_enforces_length_and_truncates() {
        let mut c = SelectionTranslateSettings::default();
        c.min_text_length = 2;
        c.max_text_length = 4;
        assert_eq!(c.accept_text(" a "), None);
        assert_eq!(c.accept_text("  ab  ").as_deref(), Some("ab"));
        assert_eq!(c.accept_text("abcdefghi").as_deref(), Some("abcd"));
        assert_eq!(c.accept_text("   "), None);
    }
}
