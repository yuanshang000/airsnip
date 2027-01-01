// SPDX-License-Identifier: GPL-3.0-only
//! ASR 错误模型（ADR 0080）：把传输、TLS、协议与 vivo 业务错误转换为宿主可展示的稳定错误码，
//! 同时保留原始 vivo code 供日志诊断；错误详情不得包含鉴权 URL、签名或识别文本。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsrError {
    pub code: String,
    pub detail: String,
}

impl AsrError {
    pub fn new(code: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            detail: detail.into(),
        }
    }

    pub fn network(detail: impl Into<String>) -> Self {
        Self::new("network", detail)
    }

    pub fn protocol(detail: impl Into<String>) -> Self {
        Self::new("protocol", detail)
    }

    pub fn audio(detail: impl Into<String>) -> Self {
        Self::new("audio_capture", detail)
    }

    pub fn vivo(code: i32, desc: &str) -> Self {
        let desc = desc.chars().take(200).collect::<String>();
        Self::new(format!("vivo_{code}"), format!("vivo code={code} desc={desc}"))
    }
}

impl fmt::Display for AsrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)
    }
}

impl std::error::Error for AsrError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vivo_error_keeps_original_code_and_bounds_description() {
        let err = AsrError::vivo(1001, &"x".repeat(500));
        assert_eq!(err.code, "vivo_1001");
        assert!(err.detail.contains("code=1001"));
        assert!(err.detail.len() < 260);
    }
}
