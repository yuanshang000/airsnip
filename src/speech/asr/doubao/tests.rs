// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-005/006/008：真实服务测试显式 ignored，不在离线回归中触发网络或采集。

mod resources;

use super::*;
use crate::speech::config::DoubaoSettings;
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};
use std::time::{Duration, Instant};

pub(super) fn diagnostic(response: &wire::Response, task_matches: bool) {
    let event = match response.event.as_str() {
        "TaskStarted" => "TaskStarted",
        "SessionStarted" => "SessionStarted",
        "SessionFinished" => "SessionFinished",
        "SessionFailed" => "SessionFailed",
        _ => "response",
    };
    eprintln!(
        "doubao protocol: {event} code={} task_matches={task_matches} payload_bytes={}",
        response.code,
        response.payload.len()
    );
}

fn connect(settings: &DoubaoSettings, interrupt: &Interrupt) -> DoubaoClient {
    let token = DoubaoClient::token(&settings.did, interrupt).unwrap();
    interrupt.phase(Some(settings.connection_timeout()), true).unwrap();
    let mut client = DoubaoClient::open(&settings.did, token, interrupt).unwrap();
    let deadline = Instant::now() + settings.connection_timeout();
    loop {
        if let Some(response) = client.read().unwrap()
            && response.event == "SessionStarted"
        {
            break;
        }
        assert!(Instant::now() < deadline, "session start timeout");
        std::thread::sleep(Duration::from_millis(10));
    }
    client
}

#[test]
#[ignore = "requires explicit AIRSNIP_DOUBAO_TEST_SILENCE=1; sends generated silence only"]
fn real_service_accepts_native_opus_and_finish_sequence() {
    assert_eq!(std::env::var("AIRSNIP_DOUBAO_TEST_SILENCE").as_deref(), Ok("1"));
    assert_eq!(resources::report("before"), 0);
    let mut settings = DoubaoSettings::default();
    assert!(settings.ensure_identity());
    let interrupt = Interrupt::new(Arc::new(AtomicU8::new(0)), settings.token_timeout()).unwrap();
    let mut client = connect(&settings, &interrupt);
    interrupt.phase(Some(Duration::from_secs(15)), false).unwrap();
    let mut encoder = encode::AudioEncoder::new().unwrap();
    assert_eq!(resources::report("active"), 2);
    for _ in 0..25 {
        client.send_audio(&encoder.encode(&[0; 1280]).unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(40));
    }
    client.send_audio(&encoder.flush().unwrap()).unwrap();
    let stopped = Instant::now();
    interrupt.phase(Some(settings.final_timeout()), false).unwrap();
    client.finish_audio().unwrap();
    let mut transcript = transcript::Transcript::default();
    loop {
        if let Some(response) = client.read().unwrap() {
            if !response.payload.is_empty() {
                transcript.apply(&response.payload).unwrap();
            }
            if response.event == "SessionFinished" {
                break;
            }
        }
        assert!(stopped.elapsed() < settings.final_timeout(), "session finish timeout");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(transcript.no_speech_confirmed());
    assert!(transcript.final_text.is_none());
    eprintln!("finish latency_ms={}", stopped.elapsed().as_millis());
    drop(client);
    drop(encoder);
    drop(interrupt);
    assert_eq!(resources::report("normal_cleanup"), 0);
    for timeout in [false, true] {
        let control = Arc::new(AtomicU8::new(0));
        let interrupt = Interrupt::new(control.clone(), settings.token_timeout()).unwrap();
        let mut client = connect(&settings, &interrupt);
        interrupt
            .phase(if timeout { Some(Duration::from_millis(80)) } else { None }, false)
            .unwrap();
        let cancelled = Instant::now();
        if !timeout {
            control.store(2, Ordering::Release);
        }
        loop {
            if client.read().is_err() {
                break;
            }
            assert!(
                cancelled.elapsed() < Duration::from_secs(2),
                "cancel/timeout did not unblock receive"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(client);
        drop(interrupt);
        eprintln!(
            "{} cleanup_ms={}",
            if timeout { "timeout" } else { "cancel" },
            cancelled.elapsed().as_millis()
        );
        assert_eq!(
            resources::report(if timeout { "timeout_cleanup" } else { "cancel_cleanup" }),
            0
        );
    }
}
