// SPDX-License-Identifier: GPL-3.0-only
//! 语音识别会话（ADR 0080）：`SessionData` 保存当前轮的实时预览与最终文本；
//! `worker` 在独立线程执行 WebSocket 与音频采集，不阻塞 Win32 消息循环。

pub mod worker;

/// 单轮识别文本上限，防止异常响应撑爆内存。
pub const MAX_TEXT_CHARS: usize = 10_000;

/// 当前轮的文本状态：中间结果是服务端累积全文，每次覆盖；最终结果只接受一次。
#[derive(Debug, Default, Clone)]
pub struct SessionData {
    interim: String,
    final_text: Option<String>,
}

impl SessionData {
    pub fn new() -> Self {
        Self::default()
    }

    /// 用服务端最新累积文本覆盖预览，绝不拼接。
    pub fn set_interim(&mut self, text: &str) {
        self.interim = bounded(text);
    }

    /// 最终结果只记录第一次；后续重复 final 忽略。
    pub fn set_final(&mut self, text: &str) {
        if self.final_text.is_none() {
            self.final_text = Some(bounded(text.trim()));
        }
    }

    pub fn interim(&self) -> &str {
        &self.interim
    }

    pub fn clear_interim(&mut self) {
        self.interim.clear();
    }

    pub fn final_text(&self) -> &str {
        self.final_text.as_deref().unwrap_or("")
    }

    pub fn has_final(&self) -> bool {
        self.final_text.is_some()
    }

    pub fn reset(&mut self) {
        self.interim.clear();
        self.final_text = None;
    }
}

fn bounded(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT_CHARS {
        text.to_string()
    } else {
        text.chars().take(MAX_TEXT_CHARS).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interim_replaces_previous_text_instead_of_concatenating() {
        let mut s = SessionData::new();
        s.set_interim("你好");
        s.set_interim("你好，今天");
        s.set_interim("你好，今天天气很好");
        s.set_interim("你好，今天天气很好。");
        assert_eq!(s.interim(), "你好，今天天气很好。");
        assert!(!s.interim().contains("你好，今天你好"));
        assert!(!s.has_final());
    }

    #[test]
    fn final_is_recorded_once_and_trimmed() {
        let mut s = SessionData::new();
        s.set_interim("临时");
        s.set_final("  你好，世界！ ");
        s.set_final("重复的最终结果");
        assert_eq!(s.final_text(), "你好，世界！");
        assert!(s.has_final());
        s.clear_interim();
        assert_eq!(s.interim(), "");
        s.reset();
        assert!(!s.has_final());
        assert_eq!(s.final_text(), "");
    }

    #[test]
    fn text_is_bounded() {
        let mut s = SessionData::new();
        let huge = "字".repeat(MAX_TEXT_CHARS + 500);
        s.set_interim(&huge);
        s.set_final(&huge);
        assert_eq!(s.interim().chars().count(), MAX_TEXT_CHARS);
        assert_eq!(s.final_text().chars().count(), MAX_TEXT_CHARS);
    }
}
