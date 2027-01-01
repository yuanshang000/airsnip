// SPDX-License-Identifier: GPL-3.0-only
//! vivo ASR JSON 协议（ADR 0080）：started 请求、服务端事件解析与 `data.is_last` 判定。
//! 服务端 `data` 可能是空字符串（started）或对象（result），解析必须兼容两者与缺失字段。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::error::AsrError;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VivoStartRequest {
    #[serde(rename = "type")]
    pub kind: String,
    pub mode: u32,
    pub request_id: String,
    pub asr_info: VivoAsrInfo,
    pub business_info: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct VivoAsrInfo {
    pub front_vad_time: u32,
    pub end_vad_time: u32,
    pub audio_type: String,
    pub chinese2digital: u8,
    pub punctuation: u8,
    pub pinyin: u8,
    pub lang: String,
    pub chinese_type: u8,
}

impl VivoStartRequest {
    pub fn new(request_id: String, lang: &str, punctuation: bool, chinese2digital: bool) -> Self {
        Self {
            kind: "started".into(),
            mode: 1,
            request_id,
            asr_info: VivoAsrInfo {
                front_vad_time: 10_000,
                end_vad_time: 2_000,
                audio_type: "pcm".into(),
                chinese2digital: chinese2digital as u8,
                punctuation: punctuation as u8,
                pinyin: 0,
                lang: lang.into(),
                chinese_type: 0,
            },
            business_info: String::new(),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct VivoResultData {
    #[serde(default)]
    pub result_id: Option<u64>,
    #[serde(default)]
    pub is_last: Option<bool>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub lastpunct: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum VivoData {
    Object(VivoResultData),
    Text(String),
    Other(Value),
}

#[derive(Debug, Clone, Deserialize)]
pub struct VivoServerResponse {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub request_id: Option<String>,
    #[serde(default)]
    pub code: Option<i32>,
    #[serde(default)]
    pub desc: Option<String>,
    #[serde(default)]
    pub data: Option<VivoData>,
    #[serde(default, rename = "type")]
    pub kind: Option<String>,
    #[serde(default)]
    pub is_finish: Option<bool>,
    #[serde(default)]
    pub sid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VivoEvent {
    Started,
    Interim { text: String },
    Final { text: String },
    Error { code: i32, desc: String },
}

/// 解析单个服务端 TEXT 帧。未知 action / 空中间结果映射为 `None`，不视为错误。
pub fn parse_event(raw: &str) -> Result<Option<VivoEvent>, AsrError> {
    let resp: VivoServerResponse = serde_json::from_str(raw).map_err(|_| AsrError::protocol("invalid server json"))?;
    match resp.action.as_str() {
        "started" => {
            if resp.code == Some(0) {
                Ok(Some(VivoEvent::Started))
            } else {
                Ok(Some(VivoEvent::Error {
                    code: resp.code.unwrap_or(-1),
                    desc: resp.desc.unwrap_or_default(),
                }))
            }
        }
        "error" => Ok(Some(VivoEvent::Error {
            code: resp.code.unwrap_or(-1),
            desc: resp.desc.unwrap_or_default(),
        })),
        "result" => {
            if let Some(code) = resp.code.filter(|c| *c != 0) {
                return Ok(Some(VivoEvent::Error {
                    code,
                    desc: resp.desc.unwrap_or_default(),
                }));
            }
            let Some(VivoData::Object(data)) = resp.data else {
                return Err(AsrError::protocol("result without object data"));
            };
            let text = data.text.unwrap_or_default();
            if data.is_last == Some(true) {
                Ok(Some(VivoEvent::Final { text }))
            } else if text.is_empty() {
                Ok(None)
            } else {
                Ok(Some(VivoEvent::Interim { text }))
            }
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn started_request_has_protocol_shape() {
        let req = VivoStartRequest::new("123456789".into(), "cn", true, true);
        let v: Value = serde_json::from_str(&req.to_json()).unwrap();
        assert_eq!(v["type"], "started");
        assert_eq!(v["mode"], 1);
        assert_eq!(v["request_id"], "123456789");
        assert_eq!(v["business_info"], "");
        assert_eq!(v["asr_info"]["front_vad_time"], 10000);
        assert_eq!(v["asr_info"]["end_vad_time"], 2000);
        assert_eq!(v["asr_info"]["audio_type"], "pcm");
        assert_eq!(v["asr_info"]["chinese2digital"], 1);
        assert_eq!(v["asr_info"]["punctuation"], 1);
        assert_eq!(v["asr_info"]["pinyin"], 0);
        assert_eq!(v["asr_info"]["lang"], "cn");
        assert_eq!(v["asr_info"]["chinese_type"], 0);
        let off = VivoStartRequest::new("1".into(), "cn", false, false);
        let v: Value = serde_json::from_str(&off.to_json()).unwrap();
        assert_eq!(v["asr_info"]["punctuation"], 0);
        assert_eq!(v["asr_info"]["chinese2digital"], 0);
    }

    #[test]
    fn parses_started_response_with_string_data() {
        let raw =
            r#"{"sid":"x@started","action":"started","request_id":"1725854259","code":0,"desc":"success","data":""}"#;
        assert_eq!(parse_event(raw).unwrap(), Some(VivoEvent::Started));
    }

    #[test]
    fn parses_interim_and_final_by_data_is_last_only() {
        let interim = r#"{"sid":"x@19","is_finish":false,"data":{"result_id":19,"reformation":1,"is_last":false,"text":"你好，这是一段"},"action":"result","request_id":"1725854259","code":0,"desc":"success","type":"asr"}"#;
        assert_eq!(
            parse_event(interim).unwrap(),
            Some(VivoEvent::Interim {
                text: "你好，这是一段".into()
            })
        );
        let final_raw = r#"{"sid":"x@228","is_finish":false,"data":{"lastpunct":"！","wordtype":"none","result_id":228,"reformation":1,"is_last":true,"text":"你好，世界！"},"action":"result","request_id":"1725854259","code":0,"desc":"success","type":"asr"}"#;
        assert_eq!(
            parse_event(final_raw).unwrap(),
            Some(VivoEvent::Final {
                text: "你好，世界！".into()
            })
        );
        let finish_without_last =
            r#"{"is_finish":true,"data":{"is_last":false,"text":"还在识别"},"action":"result","code":0}"#;
        assert!(matches!(
            parse_event(finish_without_last).unwrap(),
            Some(VivoEvent::Interim { .. })
        ));
    }

    #[test]
    fn parses_error_response_and_keeps_code() {
        let raw = r#"{"action":"error","type":"asr","code":1001,"desc":"bad","request_id":"123456789"}"#;
        assert_eq!(
            parse_event(raw).unwrap(),
            Some(VivoEvent::Error {
                code: 1001,
                desc: "bad".into()
            })
        );
        let started_err = r#"{"action":"started","code":2002,"desc":"denied","data":""}"#;
        assert_eq!(
            parse_event(started_err).unwrap(),
            Some(VivoEvent::Error {
                code: 2002,
                desc: "denied".into()
            })
        );
    }

    #[test]
    fn tolerant_to_unknown_events_and_empty_interim() {
        assert_eq!(parse_event(r#"{"action":"heartbeat"}"#).unwrap(), None);
        assert_eq!(
            parse_event(r#"{"action":"result","code":0,"data":{"is_last":false,"text":""}}"#).unwrap(),
            None
        );
        assert_eq!(
            parse_event(r#"{"action":"result","code":0,"data":""}"#)
                .unwrap_err()
                .code,
            "protocol"
        );
        assert_eq!(parse_event("not json").unwrap_err().code, "protocol");
    }
}
