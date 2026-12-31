// SPDX-License-Identifier: GPL-3.0-only
//! 语音 IPC 协议（ADR 0072）：WebMessage JSON 严格解析、方向校验与序号/防重。
//! 页面 → 宿主只接受 `READY / STARTED / INTERIM / FINAL / ERROR / END`；
//! `START / STOP` 只能由宿主发往页面，页面伪造一律拒绝。

use serde_json::{Value, json};

/// 单个文本消息最大字符数（防止异常结果撑爆内存）。
pub const MAX_TEXT_CHARS: usize = 10_000;
/// 错误消息最大字符数。
const MAX_ERROR_CHARS: usize = 500;

/// 页面 → 宿主的合法消息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    /// 页面初始化完成（Recognition 已创建且能力检测通过）。
    Ready { version: u32 },
    /// `SpeechRecognition.onstart`。
    Started { session: u64 },
    /// 临时结果（仅预览）。
    Interim { session: u64, sequence: u64, text: String },
    /// 最终结果片段（按序号累积，会话结束提交一次）。
    Final { session: u64, sequence: u64, text: String },
    /// 识别错误；`session == 0` 仅用于初始化阶段（如不支持 API）。
    Error {
        session: u64,
        code: String,
        message: String,
    },
    /// `SpeechRecognition.onend`。
    End { session: u64 },
}

/// 解析失败原因（记日志用，不直接展示给用户）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reject {
    NotJson,
    NotObject,
    UnknownType,
    ForbiddenDirection,
    BadField(&'static str),
    TextEmpty,
    TextTooLong,
    BadVersion,
}

/// 解析并做模式校验（不涉及当前会话号；会话比对由宿主状态机完成）。
pub fn parse_incoming(raw: &str) -> Result<Incoming, Reject> {
    let v: Value = serde_json::from_str(raw).map_err(|_| Reject::NotJson)?;
    let obj = v.as_object().ok_or(Reject::NotObject)?;
    let ty = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or(Reject::BadField("type"))?;
    match ty {
        "Start" | "START" => return Err(Reject::ForbiddenDirection),
        "Stop" | "STOP" => return Err(Reject::ForbiddenDirection),
        "READY" => {
            let version = obj
                .get("version")
                .and_then(Value::as_u64)
                .ok_or(Reject::BadField("version"))?;
            if version != 1 {
                return Err(Reject::BadVersion);
            }
            Ok(Incoming::Ready { version: 1 })
        }
        "STARTED" => Ok(Incoming::Started { session: session(obj)? }),
        "INTERIM" | "FINAL" => {
            let session = session(obj)?;
            let sequence = obj
                .get("sequence")
                .and_then(Value::as_u64)
                .filter(|s| *s >= 1)
                .ok_or(Reject::BadField("sequence"))?;
            let text = obj
                .get("text")
                .and_then(Value::as_str)
                .ok_or(Reject::BadField("text"))?;
            let n = text.chars().count();
            if n == 0 || text.trim().is_empty() {
                return Err(Reject::TextEmpty);
            }
            if n > MAX_TEXT_CHARS {
                return Err(Reject::TextTooLong);
            }
            if ty == "INTERIM" {
                Ok(Incoming::Interim {
                    session,
                    sequence,
                    text: text.to_string(),
                })
            } else {
                Ok(Incoming::Final {
                    session,
                    sequence,
                    text: text.to_string(),
                })
            }
        }
        "ERROR" => {
            let session = obj
                .get("session_id")
                .and_then(Value::as_u64)
                .ok_or(Reject::BadField("session_id"))?;
            let code = obj
                .get("code")
                .and_then(Value::as_str)
                .ok_or(Reject::BadField("code"))?;
            if code.is_empty()
                || code.len() > 64
                || !code
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            {
                return Err(Reject::BadField("code"));
            }
            let message = obj.get("message").and_then(Value::as_str).unwrap_or("");
            if message.chars().count() > MAX_ERROR_CHARS {
                return Err(Reject::BadField("message"));
            }
            Ok(Incoming::Error {
                session,
                code: code.to_string(),
                message: message.to_string(),
            })
        }
        "END" => Ok(Incoming::End { session: session(obj)? }),
        _ => Err(Reject::UnknownType),
    }
}

fn session(obj: &serde_json::Map<String, Value>) -> Result<u64, Reject> {
    obj.get("session_id")
        .and_then(Value::as_u64)
        .filter(|s| *s > 0)
        .ok_or(Reject::BadField("session_id"))
}

/// 宿主 → 页面：开始一轮识别（固定格式）。
pub fn start_command(session: u64) -> String {
    json!({ "type": "START", "session_id": session }).to_string()
}

/// 宿主 → 页面：停止当前轮（固定格式）。
pub fn stop_command(session: u64) -> String {
    json!({ "type": "STOP", "session_id": session }).to_string()
}

/// 本轮会话的序号与最终片段缓存（严格单调序号；过期/重复/乱序丢弃）。
#[derive(Debug, Default)]
pub struct SessionLog {
    last_sequence: u64,
    finals: Vec<(u64, String)>,
    interim: String,
    accepted: u64,
    dropped: u64,
}

impl SessionLog {
    pub fn new() -> Self {
        Self::default()
    }

    /// 序号必须严格递增；重复或过期返回 false 并记一次丢弃。
    fn accept_seq(&mut self, sequence: u64) -> bool {
        if sequence <= self.last_sequence {
            self.dropped += 1;
            return false;
        }
        self.last_sequence = sequence;
        self.accepted += 1;
        true
    }

    /// 接收临时结果；`store == false`（关闭预览）时仍推进序号但不保留文本。
    pub fn push_interim(&mut self, sequence: u64, text: String, store: bool) -> bool {
        if !self.accept_seq(sequence) {
            return false;
        }
        if store {
            self.interim = text;
        }
        true
    }

    /// 接收最终片段：序号严格递增才收起，避免重复 final 被拼接两次。
    pub fn push_final(&mut self, sequence: u64, text: String) -> bool {
        if !self.accept_seq(sequence) {
            return false;
        }
        self.finals.push((sequence, text));
        true
    }

    pub fn interim(&self) -> &str {
        &self.interim
    }

    pub fn clear_interim(&mut self) {
        self.interim.clear();
    }

    /// 按序号拼接全部最终片段（多个片段不得只取最后一个）。
    pub fn final_text(&self) -> String {
        let mut ordered = self.finals.clone();
        ordered.sort_by_key(|(seq, _)| *seq);
        let mut out = String::new();
        for (_, t) in ordered {
            out.push_str(&t);
        }
        out
    }

    pub fn accepted(&self) -> u64 {
        self.accepted
    }
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// 清空本轮全部内容（会话结束/错误时调用）。
    pub fn reset(&mut self) {
        self.last_sequence = 0;
        self.finals.clear();
        self.interim.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_messages() {
        assert_eq!(
            parse_incoming(r#"{"type":"READY","version":1}"#),
            Ok(Incoming::Ready { version: 1 })
        );
        assert_eq!(
            parse_incoming(r#"{"type":"STARTED","session_id":1001}"#),
            Ok(Incoming::Started { session: 1001 })
        );
        assert_eq!(
            parse_incoming(r#"{"type":"INTERIM","session_id":1001,"sequence":1,"text":"你好"}"#),
            Ok(Incoming::Interim {
                session: 1001,
                sequence: 1,
                text: "你好".into()
            })
        );
        assert_eq!(
            parse_incoming(r#"{"type":"FINAL","session_id":1001,"sequence":2,"text":"世界"}"#),
            Ok(Incoming::Final {
                session: 1001,
                sequence: 2,
                text: "世界".into()
            })
        );
        assert_eq!(
            parse_incoming(r#"{"type":"ERROR","session_id":1001,"code":"network","message":"x"}"#),
            Ok(Incoming::Error {
                session: 1001,
                code: "network".into(),
                message: "x".into()
            })
        );
        assert_eq!(
            parse_incoming(r#"{"type":"END","session_id":1001}"#),
            Ok(Incoming::End { session: 1001 })
        );
    }

    #[test]
    fn rejects_unknown_direction_and_malformed() {
        assert_eq!(parse_incoming("not json"), Err(Reject::NotJson));
        assert_eq!(parse_incoming("[1,2]"), Err(Reject::NotObject));
        assert_eq!(
            parse_incoming(r#"{"type":"HACK","session_id":1}"#),
            Err(Reject::UnknownType)
        );
        assert_eq!(
            parse_incoming(r#"{"type":"START","session_id":1}"#),
            Err(Reject::ForbiddenDirection),
            "页面不得调用 START"
        );
        assert_eq!(
            parse_incoming(r#"{"type":"STOP","session_id":1}"#),
            Err(Reject::ForbiddenDirection),
            "页面不得调用 STOP"
        );
        assert_eq!(
            parse_incoming(r#"{"type":"READY","version":2}"#),
            Err(Reject::BadVersion)
        );
        assert_eq!(parse_incoming(r#"{"type":"END"}"#), Err(Reject::BadField("session_id")));
        assert_eq!(
            parse_incoming(r#"{"type":"END","session_id":0}"#),
            Err(Reject::BadField("session_id")),
            "普通消息会话号必须 >0"
        );
        assert_eq!(
            parse_incoming(r#"{"type":"FINAL","session_id":1,"sequence":0,"text":"a"}"#),
            Err(Reject::BadField("sequence"))
        );
        assert_eq!(
            parse_incoming(r#"{"type":"FINAL","session_id":1,"sequence":1,"text":"  "}"#),
            Err(Reject::TextEmpty)
        );
        let huge = "a".repeat(MAX_TEXT_CHARS + 1);
        let msg = format!(r#"{{"type":"FINAL","session_id":1,"sequence":1,"text":"{huge}"}}"#);
        assert_eq!(parse_incoming(&msg), Err(Reject::TextTooLong));
        assert!(matches!(
            parse_incoming(r#"{"type":"ERROR","session_id":0,"code":"unsupported","message":"no api"}"#),
            Ok(Incoming::Error { session: 0, .. })
        ));
    }

    #[test]
    fn sequence_must_strictly_increase_and_finals_concat_in_order() {
        let mut log = SessionLog::new();
        assert!(log.push_interim(1, "你".into(), true));
        assert!(!log.push_interim(1, "重复".into(), true), "同序号重复丢弃");
        assert!(!log.push_final(1, "过期".into()), "过期序号丢弃");
        assert!(log.push_final(2, "你好".into()));
        assert!(log.push_interim(3, "你好世".into(), true));
        assert!(log.push_final(4, "世界".into()));
        assert!(!log.push_final(4, "世界".into()), "重复 final 不得再次收取");
        assert_eq!(log.final_text(), "你好世界");
        assert_eq!(log.interim(), "你好世");
        assert_eq!(log.accepted(), 4);
        assert_eq!(log.dropped(), 3);
        log.reset();
        assert_eq!(log.interim(), "");
    }

    #[test]
    fn preview_off_still_advances_sequence_without_storing() {
        let mut log = SessionLog::new();
        assert!(log.push_interim(1, "临时".into(), false));
        assert_eq!(log.interim(), "");
        assert!(log.push_final(2, "最终".into()));
        assert_eq!(log.final_text(), "最终");
    }

    #[test]
    fn outbound_commands_have_fixed_shape() {
        assert_eq!(start_command(1001), r#"{"session_id":1001,"type":"START"}"#);
        assert_eq!(stop_command(1001), r#"{"session_id":1001,"type":"STOP"}"#);
    }
}
