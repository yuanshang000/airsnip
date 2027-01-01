// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-002/006/007/008：豆包会话流程，启动前置同意、边采边发、先停采集再收尾。

use super::{Emitter, control_cancel, control_stop};
use crate::speech::{
    asr::{
        AsrError,
        doubao::{DoubaoClient, encode::AudioEncoder, interrupt::Interrupt, transcript::Transcript},
    },
    audio::{AudioCapture, AudioSource, bounded_queue},
    config::SpeechSettings,
    diag,
};
use std::sync::{Arc, atomic::AtomicU8};
use std::time::{Duration, Instant};

pub(super) fn session(cfg: &SpeechSettings, emit: &Emitter, control: Arc<AtomicU8>) -> Result<(), AsrError> {
    if !cfg.active() {
        return Err(AsrError::new("consent", "doubao consent required"));
    }
    if cfg.doubao.did.len() != 16 || !cfg.doubao.did.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AsrError::new("config", "invalid anonymous identity"));
    }
    if control_stop(&control) {
        return Ok(());
    }
    let interrupt = Interrupt::new(control.clone(), cfg.doubao.token_timeout())?;
    let token = match DoubaoClient::token(&cfg.doubao.did, &interrupt) {
        _ if control_stop(&control) => return Ok(()),
        result => result?,
    };
    interrupt.phase(Some(cfg.doubao.connection_timeout()), true)?;
    let connection_started = Instant::now();
    let mut client = match DoubaoClient::open(&cfg.doubao.did, token, &interrupt) {
        _ if control_stop(&control) => return Ok(()),
        Err(_) if connection_started.elapsed() >= cfg.doubao.connection_timeout() => {
            return Err(AsrError::new("start_timeout", "doubao connection timeout"));
        }
        result => result?,
    };
    loop {
        if control_stop(&control) {
            return Ok(());
        }
        if connection_started.elapsed() >= cfg.doubao.connection_timeout() {
            return Err(AsrError::new("start_timeout", "doubao session start timeout"));
        }
        match client.read()? {
            Some(response) if response.event == "SessionStarted" => break,
            Some(response) if response.event == "SessionFinished" => {
                return Err(AsrError::new("service_ended", "session finished before start"));
            }
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    if control_stop(&control) {
        return Ok(());
    }
    interrupt.phase(None, false)?;
    let mut encoder = AudioEncoder::new()?;
    let (sink, source) = bounded_queue();
    let capture = AudioCapture::start(&cfg.input_device, sink)?;
    diag::log("doubao", "session started; audio device opened");
    emit.started();
    capture_loop(
        &mut client,
        &mut encoder,
        &interrupt,
        cfg,
        emit,
        &control,
        source,
        capture,
    )
}

fn send_chunk(client: &mut DoubaoClient, encoder: &mut AudioEncoder, pcm: &[u8]) -> Result<(), AsrError> {
    client.send_audio(&encoder.encode(pcm)?)
}

#[allow(clippy::too_many_arguments)]
fn capture_loop(
    client: &mut DoubaoClient,
    encoder: &mut AudioEncoder,
    interrupt: &Interrupt,
    cfg: &SpeechSettings,
    emit: &Emitter,
    control: &AtomicU8,
    source: AudioSource,
    capture: AudioCapture,
) -> Result<(), AsrError> {
    let mut capture = Some(capture);
    let mut transcript = Transcript::default();
    let mut stopping = false;
    let mut finished = false;
    let mut final_deadline = None;
    loop {
        if control_cancel(control) {
            return Ok(());
        }
        if let Some(error) = capture.as_ref().and_then(|capture| capture.take_error()) {
            return Err(AsrError::audio(error));
        }
        if source.dropped_chunks() > 0 {
            return Err(AsrError::new("audio_overflow", "bounded audio queue overflow"));
        }
        for _ in 0..16 {
            let response = client.read().map_err(|error| {
                if final_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                    AsrError::new("final_timeout", "doubao final response timeout")
                } else {
                    error
                }
            })?;
            let Some(response) = response else {
                break;
            };
            if !response.payload.is_empty() && transcript.apply(&response.payload)? {
                emit.interim(transcript.preview.clone());
            }
            if response.event == "SessionFinished" {
                capture.take();
                finished = true;
                if !stopping {
                    stopping = true;
                    final_deadline = Some(Instant::now() + cfg.doubao.final_timeout());
                    interrupt.phase(Some(cfg.doubao.final_timeout()), false)?;
                    emit.finalizing();
                }
            }
            if finished && let Some(text) = transcript.final_text.as_ref() {
                emit.final_text(text.clone());
                return Ok(());
            }
            if finished && transcript.no_speech_confirmed() {
                return Err(AsrError::new("no_speech", "doubao returned an empty terminal result"));
            }
        }
        if !stopping && control_stop(control) {
            let tail = capture.take().and_then(AudioCapture::finish);
            final_deadline = Some(Instant::now() + cfg.doubao.final_timeout());
            interrupt.phase(Some(cfg.doubao.final_timeout()), false)?;
            while let Some(chunk) = source.try_recv() {
                if control_cancel(control) {
                    return Ok(());
                }
                send_chunk(client, encoder, &chunk)?;
            }
            if let Some(tail) = tail
                && !tail.is_empty()
            {
                send_chunk(client, encoder, &tail)?;
            }
            client.send_audio(&encoder.flush()?)?;
            client.finish_audio()?;
            stopping = true;
            diag::log("doubao", "FinishSession sent; audio device released");
            emit.finalizing();
        }
        if final_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(AsrError::new(
                "final_timeout",
                "doubao final result or SessionFinished missing",
            ));
        }
        if !stopping && let Some(chunk) = source.try_recv() {
            send_chunk(client, encoder, &chunk)?;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
