// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-007：累计快照覆盖；明确终稿标记与整轮结束分别判定，歧义分段失败关闭。

use crate::speech::{asr::AsrError, session::MAX_TEXT_CHARS};

#[derive(Default)]
pub struct Transcript {
    pub preview: String,
    pub final_text: Option<String>,
    confirmed: Option<String>,
    empty_terminal: bool,
}

impl Transcript {
    pub fn apply(&mut self, bytes: &[u8]) -> Result<bool, AsrError> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| AsrError::protocol("invalid result JSON"))?;
        let Some(results) = value.get("results") else {
            return Ok(false);
        };
        if results.is_null() {
            return Ok(false);
        }
        let results = results
            .as_array()
            .ok_or_else(|| AsrError::protocol("invalid results array"))?;
        if results.is_empty()
            && value
                .get("extra")
                .and_then(|extra| extra.get("lastpkt_latency"))
                .is_some_and(serde_json::Value::is_number)
        {
            self.empty_terminal = true;
        }
        let before = self.preview.clone();
        for result in results {
            let text = result
                .get("text")
                .and_then(|text| text.as_str())
                .ok_or_else(|| AsrError::protocol("invalid result text"))?;
            if text.chars().count() > MAX_TEXT_CHARS {
                return Err(AsrError::protocol("result text too large"));
            }
            match result.get("is_interim").and_then(|value| value.as_bool()) {
                Some(true) => {
                    self.preview = text.into();
                    if self.final_text.as_deref() != Some(text) {
                        self.final_text = None;
                    }
                }
                Some(false) if result.get("is_vad_finished").and_then(|value| value.as_bool()) == Some(true) => {
                    if let Some(previous) = &self.confirmed
                        && !text.starts_with(previous.as_str())
                        && !previous.is_empty()
                    {
                        return Err(AsrError::new("segments", "ambiguous non-cumulative final segments"));
                    }
                    self.final_text = Some(text.into());
                    self.confirmed = Some(text.into());
                    self.preview = text.into();
                }
                Some(false) => {}
                _ => return Err(AsrError::protocol("missing interim marker")),
            }
        }
        Ok(self.preview != before)
    }

    pub fn no_speech_confirmed(&self) -> bool {
        self.empty_terminal && self.preview.trim().is_empty() && self.confirmed.as_deref().is_none_or(str::is_empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn result(text: &str, interim: bool) -> Vec<u8> {
        serde_json::to_vec(
            &serde_json::json!({"results":[{"text":text,"is_interim":interim,"is_vad_finished":!interim}]}),
        )
        .unwrap()
    }

    #[test]
    fn cumulative_snapshots_and_repeated_finals_do_not_duplicate() {
        let mut transcript = Transcript::default();
        transcript.apply(&result("hello", true)).unwrap();
        transcript.apply(&result("hello world", true)).unwrap();
        assert_eq!(transcript.preview, "hello world");
        assert!(transcript.final_text.is_none());
        transcript.apply(&result("hello", false)).unwrap();
        transcript.apply(&result("hello world", false)).unwrap();
        transcript.apply(&result("hello world", false)).unwrap();
        assert_eq!(transcript.final_text.as_deref(), Some("hello world"));
    }

    #[test]
    fn unmarked_final_and_ambiguous_segments_are_not_silently_submitted() {
        let mut transcript = Transcript::default();
        transcript
            .apply(br#"{"results":[{"text":"x","is_interim":false}]}"#)
            .unwrap();
        assert!(transcript.final_text.is_none());
        transcript.apply(&result("one", false)).unwrap();
        assert_eq!(transcript.apply(&result("two", false)).unwrap_err().code, "segments");
        assert!(transcript.apply(b"invalid").is_err());
    }

    #[test]
    fn later_interim_cannot_leave_an_earlier_segment_as_round_final() {
        let mut transcript = Transcript::default();
        transcript.apply(&result("one", false)).unwrap();
        transcript.apply(&result("one two", true)).unwrap();
        assert!(transcript.final_text.is_none());
        transcript.apply(&result("one two", false)).unwrap();
        assert_eq!(transcript.final_text.as_deref(), Some("one two"));
        let mut silence = Transcript::default();
        silence.apply(&result("", false)).unwrap();
        assert_eq!(silence.final_text.as_deref(), Some(""));
    }

    #[test]
    fn real_service_heartbeats_and_empty_terminal_do_not_fabricate_text() {
        let mut transcript = Transcript::default();
        transcript
            .apply(br#"{"extra":{"heartbeat_num":1,"packet_number":5},"results":null}"#)
            .unwrap();
        transcript.apply(br#"{"results":[]}"#).unwrap();
        assert!(!transcript.no_speech_confirmed());
        transcript
            .apply(br#"{"extra":{"lastpkt_latency":9},"results":[]}"#)
            .unwrap();
        assert!(transcript.no_speech_confirmed());
        assert!(transcript.final_text.is_none());
        transcript.apply(&result("unconfirmed", true)).unwrap();
        assert!(!transcript.no_speech_confirmed());
    }
}
