// SPDX-License-Identifier: GPL-3.0-only
//! vivo ASR 客户端（ADR 0080）：连接 → started → 音频 BINARY → `--end--` → 最终结果 → `--close--`。
//! 中间结果按服务端累积文本原样上报（调用方覆盖预览，不拼接）；最终结果只以 `data.is_last` 判定。

use std::time::Duration;

use tungstenite::Message;

use super::connection::VivoConnection;
use super::error::AsrError;
use super::protocol::{VivoEvent, VivoStartRequest, parse_event};
use super::signing::{build_ws_url, current_timestamp_ms, random_nonce, random_request_id, valid_user_id};

#[derive(Debug, Clone)]
pub struct VivoOptions {
    pub lang: String,
    pub punctuation: bool,
    pub chinese2digital: bool,
    pub connect_timeout: Duration,
    pub final_timeout: Duration,
}

pub struct VivoClient {
    conn: VivoConnection,
    started_json: String,
    request_id: String,
}

impl VivoClient {
    /// 建立新会话连接并准备 started JSON；每次调用都会生成新的 nonce、时间戳与 request_id。
    pub fn open(user_id: &str, opts: &VivoOptions) -> Result<Self, AsrError> {
        if !valid_user_id(user_id) {
            return Err(AsrError::new("config", "invalid anonymous user_id"));
        }
        let nonce = random_nonce()?;
        let system_time = current_timestamp_ms().to_string();
        let url = build_ws_url(user_id, &nonce, &system_time);
        let conn = VivoConnection::connect(&url, opts.connect_timeout)?;
        let request_id = random_request_id()?;
        let started = VivoStartRequest::new(request_id.clone(), &opts.lang, opts.punctuation, opts.chinese2digital);
        Ok(Self {
            conn,
            started_json: started.to_json(),
            request_id,
        })
    }

    pub fn request_id(&self) -> &str {
        &self.request_id
    }

    pub fn send_started(&mut self) -> Result<(), AsrError> {
        self.conn.send_text(&self.started_json)
    }

    pub fn send_audio(&mut self, pcm: &[u8]) -> Result<(), AsrError> {
        if pcm.is_empty() {
            return Ok(());
        }
        self.conn.send_binary(pcm)
    }

    pub fn send_end(&mut self) -> Result<(), AsrError> {
        self.conn.send_end()
    }

    pub fn read_event(&mut self) -> Result<Option<VivoEvent>, AsrError> {
        loop {
            let Some(msg) = self.conn.read()? else {
                return Ok(None);
            };
            match msg {
                Message::Text(text) => return parse_event(text.as_str()),
                Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
                Message::Close(_) => return Err(AsrError::new("service_ended", "server closed before final")),
            }
        }
    }

    /// 最终结果后发送可选 `--close--` 并关闭 WebSocket；失败忽略，紧接 drop 释放底层连接。
    pub fn finish(&mut self) {
        let _ = self.conn.send_close_marker();
        self.conn.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn read_wav_pcm16(path: &str) -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read wav: {e}"))?;
        if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return Err("not a RIFF/WAVE file".into());
        }
        let mut pos = 12usize;
        let mut sample_rate = 0u32;
        let mut channels = 0u16;
        let mut bits = 0u16;
        let mut format = 0u16;
        let mut data: Option<&[u8]> = None;
        while pos + 8 <= bytes.len() {
            let id = &bytes[pos..pos + 4];
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
            let body = pos + 8;
            let end = body.saturating_add(len).min(bytes.len());
            if id == b"fmt " && end - body >= 16 {
                let b = &bytes[body..end];
                format = u16::from_le_bytes([b[0], b[1]]);
                channels = u16::from_le_bytes([b[2], b[3]]);
                sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
                bits = u16::from_le_bytes([b[14], b[15]]);
            } else if id == b"data" {
                data = Some(&bytes[body..end]);
            }
            pos = body.saturating_add(len).saturating_add(len & 1);
        }
        let pcm = data.ok_or("missing data chunk")?;
        if format != 1 || channels != 1 || sample_rate != 16_000 || bits != 16 {
            return Err(format!(
                "WAV must be PCM mono 16kHz s16le, got fmt={format} channels={channels} rate={sample_rate} bits={bits}"
            ));
        }
        Ok(pcm.to_vec())
    }

    /// Phase 1 真实服务验收：需要设置 `AIRSNIP_VIVO_TEST_WAV` 指向 16k 单声道 16bit WAV。
    /// 运行：`cargo test vivo_real_service_recognizes_wav -- --ignored --nocapture`
    #[test]
    #[ignore = "requires network access to vivo ASR and AIRSNIP_VIVO_TEST_WAV"]
    fn vivo_real_service_recognizes_wav() {
        use crate::speech::asr::signing::random_user_id;
        let path = std::env::var("AIRSNIP_VIVO_TEST_WAV").expect("set AIRSNIP_VIVO_TEST_WAV");
        let pcm = read_wav_pcm16(&path).expect("valid wav");
        let opts = VivoOptions {
            lang: "cn".into(),
            punctuation: true,
            chinese2digital: true,
            connect_timeout: Duration::from_secs(15),
            final_timeout: Duration::from_secs(8),
        };
        let user_id = random_user_id().unwrap();
        let mut client = VivoClient::open(&user_id, &opts).expect("connect vivo asr");
        client.send_started().expect("send started");

        let started = Instant::now();
        loop {
            match client.read_event().expect("read started") {
                Some(VivoEvent::Started) => break,
                Some(VivoEvent::Error { code, desc }) => panic!("vivo started error {code}: {desc}"),
                _ if started.elapsed() > opts.connect_timeout => panic!("started timeout"),
                _ => {}
            }
        }
        for chunk in pcm.chunks(1280) {
            client.send_audio(chunk).expect("send pcm");
            std::thread::sleep(Duration::from_millis(40));
        }
        client.send_end().expect("send --end--");

        let deadline = Instant::now() + opts.final_timeout + Duration::from_secs(8);
        let final_text = loop {
            match client.read_event().expect("read result") {
                Some(VivoEvent::Interim { text }) => {
                    eprintln!("[vivo-test] interim chars={}", text.chars().count());
                }
                Some(VivoEvent::Final { text }) => break text,
                Some(VivoEvent::Error { code, desc }) => panic!("vivo error {code}: {desc}"),
                _ if Instant::now() > deadline => panic!("final timeout"),
                _ => {}
            }
        };
        client.finish();
        assert!(!final_text.trim().is_empty(), "vivo final text must not be empty");
        eprintln!("[vivo-test] final chars={} (text redacted)", final_text.chars().count());
    }
}
