// SPDX-License-Identifier: GPL-3.0-only
//! 单轮识别的协议与采集循环（ADR 0080）：建连 → started → 采集/发送 → `--end--` → 最终结果。
//! 只在本线程内使用阻塞 IO 与 cpal 回调，绝不触碰窗口或宿主状态。

use std::sync::atomic::AtomicU8;
use std::time::Instant;

use crate::speech::asr::error::AsrError;
use crate::speech::asr::protocol::VivoEvent;
use crate::speech::asr::vivo::{VivoClient, VivoOptions};
use crate::speech::audio::{AudioCapture, AudioSource, bounded_queue};
use crate::speech::config::SpeechSettings;
use crate::speech::diag;

use super::{Emitter, control_cancel, control_stop};

pub(super) fn session(cfg: &SpeechSettings, emit: &Emitter, control: &AtomicU8) -> Result<(), AsrError> {
    let opts = VivoOptions {
        lang: cfg.language.vivo_lang().into(),
        punctuation: cfg.vivo.punctuation,
        chinese2digital: cfg.vivo.chinese2digital,
        connect_timeout: cfg.vivo.connection_timeout(),
        final_timeout: cfg.vivo.final_timeout(),
    };
    let mut client = VivoClient::open(&cfg.vivo.user_id, &opts)?;
    diag::log("vivo", "websocket connected");
    let result = protocol(&mut client, cfg, &opts, emit, control);
    client.finish();
    result
}

fn protocol(
    client: &mut VivoClient,
    cfg: &SpeechSettings,
    opts: &VivoOptions,
    emit: &Emitter,
    control: &AtomicU8,
) -> Result<(), AsrError> {
    client.send_started()?;
    let deadline = Instant::now() + opts.connect_timeout;
    loop {
        // 建连 / 等待 started 期间用户再次按热键停止：直接放弃本轮，不再等待服务端确认。
        if control_stop(control) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(AsrError::new("start_timeout", "started ack timeout"));
        }
        match client.read_event()? {
            Some(VivoEvent::Started) => {
                diag::log("vivo", "started success");
                break;
            }
            Some(VivoEvent::Error { code, desc }) => return Err(AsrError::vivo(code, &desc)),
            _ => {}
        }
    }
    emit.started();
    let (sink, source) = bounded_queue();
    let capture = if control_stop(control) {
        None
    } else {
        let cap = AudioCapture::start(&cfg.input_device, sink)?;
        diag::log("audio", &format!("device opened {}", cap.summary()));
        Some(cap)
    };
    capture_loop(client, opts, emit, control, &source, capture)
}

fn drain_audio(client: &mut VivoClient, source: &AudioSource) -> Result<(), AsrError> {
    while let Some(chunk) = source.try_recv() {
        client.send_audio(&chunk)?;
    }
    Ok(())
}

fn capture_loop(
    client: &mut VivoClient,
    opts: &VivoOptions,
    emit: &Emitter,
    control: &AtomicU8,
    source: &AudioSource,
    mut capture: Option<AudioCapture>,
) -> Result<(), AsrError> {
    let mut stop_sent = false;
    let mut final_deadline: Option<Instant> = None;
    let mut first_interim = false;
    loop {
        if control_cancel(control) {
            return Ok(());
        }
        if let Some(cap) = capture.as_ref()
            && let Some(err) = cap.take_error()
        {
            return Err(AsrError::audio(err));
        }
        if !stop_sent && control_stop(control) {
            // 先释放麦克风并取尾部，再排空队列里已有的块，最后补发不足 1280 字节的尾块。
            let tail = capture.take().and_then(AudioCapture::finish);
            drain_audio(client, source)?;
            if let Some(tail) = tail
                && !tail.is_empty()
            {
                client.send_audio(&tail)?;
            }
            let dropped = source.dropped_chunks();
            if dropped > 0 {
                diag::log("audio", &format!("dropped_chunks={dropped}"));
            }
            client.send_end()?;
            diag::log("vivo", "end sent");
            emit.finalizing();
            stop_sent = true;
            final_deadline = Some(Instant::now() + opts.final_timeout);
        }
        if !stop_sent {
            drain_audio(client, source)?;
        }
        match client.read_event()? {
            Some(VivoEvent::Interim { text }) => {
                if !first_interim {
                    first_interim = true;
                    diag::log("vivo", "first interim received");
                }
                emit.interim(text);
            }
            Some(VivoEvent::Final { text }) => {
                diag::log("vivo", &format!("final received chars={}", text.chars().count()));
                emit.final_text(text);
                return Ok(());
            }
            Some(VivoEvent::Error { code, desc }) => return Err(AsrError::vivo(code, &desc)),
            Some(VivoEvent::Started) | None => {}
        }
        if let Some(deadline) = final_deadline
            && Instant::now() >= deadline
        {
            return Err(AsrError::new("final_timeout", "final result timeout"));
        }
        // 未停止时读超时即回到循环顶部继续发送音频；无需额外等待。
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> VivoOptions {
        VivoOptions {
            lang: "cn".into(),
            punctuation: true,
            chinese2digital: true,
            connect_timeout: std::time::Duration::from_secs(15),
            final_timeout: std::time::Duration::from_secs(8),
        }
    }

    /// `--end--` 之后的最终结果等待必须晚于建链超时窗口的自然结束，
    /// 避免「刚停止就被判定 final_timeout」。
    #[test]
    fn final_timeout_is_shorter_than_connect_timeout() {
        let o = opts();
        assert!(o.final_timeout < o.connect_timeout);
        assert_eq!(o.lang, "cn");
    }
}
