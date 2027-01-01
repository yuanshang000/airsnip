// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主流程（ADR 0080）：热键、工作线程事件、状态推进与超时兜底；
//! 界面反馈与最终提交在 `flow::ui`，传输/音频细节在工作线程与 `asr` / `audio`。

mod translate;
mod ui;

use std::time::{Duration, Instant};

use crate::i18n::{SpeechKey as K, fill};

use super::super::diag;
use super::super::input;
use super::super::session::worker::{SessionWorker, WorkerEvent};
use super::super::state::State;
use super::super::status::Tone;
use super::Host;

pub(super) fn start_initial(host: &mut Host) {
    if host.machine.mark_ready() {
        diag::log("state", "ready");
    }
}

/// 取走后台线程完成的语音翻译结果。
pub(super) fn take_translated() -> Option<(u64, Result<String, crate::translate::TranslateError>)> {
    translate::take()
}

/// 把翻译结果交给当前宿主（过期请求忽略，有效译文走与语音输入相同的提交流程）。
pub(super) fn on_translated(
    host: &mut Host,
    request_id: u64,
    outcome: Result<String, crate::translate::TranslateError>,
) {
    translate::on_result(host, request_id, outcome);
}

fn busy(host: &Host) -> bool {
    host.machine.busy()
}

/// 宿主侧截止时间（工作线程自身也有超时；这里仅作最终兜底）。
pub(super) fn watchdog_limit(cfg: &super::super::SpeechSettings, state: State) -> Option<Duration> {
    match state {
        State::Connecting => Some(cfg.connection_timeout() + Duration::from_secs(3)),
        State::Stopping => Some(cfg.connection_timeout().max(cfg.final_timeout()) + Duration::from_secs(3)),
        State::Finalizing => Some(cfg.final_timeout() + Duration::from_secs(2)),
        _ => None,
    }
}

/// 热键按下（切换式）：Ready 开始一轮（`translate` 决定本轮是语音输入还是语音翻译）；
/// Connecting/Listening 再次按下停止；其它状态提示/忽略。
pub(super) fn on_hotkey_down(host: &mut Host, translate: bool) {
    if let Some(r) = &host.result {
        r.hide();
    }
    match host.machine.state() {
        State::Ready => start_session(host, translate),
        State::Connecting | State::Listening => stop_session(host),
        State::Initializing => {
            ui::show_status(host, Tone::Info, K::NotReady.text(), None, Some(1800));
        }
        State::Failed => {
            ui::show_status(host, Tone::Error, K::FailedHint.text(), None, Some(2600));
        }
        _ => {}
    }
}

fn start_session(host: &mut Host, translate: bool) {
    if !host.cfg.active() {
        return;
    }
    let Some(sid) = host.machine.hotkey_down() else {
        return;
    };
    host.session.reset();
    host.session_cfg = host.cfg.clone();
    host.error_for_session = None;
    host.discard_current = false;
    host.active_translate = translate;
    if let Some(token) = host.translation_token.take() {
        token.cancel();
    }
    host.translation_gen = 0;
    host.target = input::capture_target();
    host.watchdog_since = Some(Instant::now());
    diag::log(
        "session",
        &format!(
            "start id={sid} mode={} target={}",
            if translate { "translate" } else { "input" },
            host.target.as_ref().map(|t| t.class.as_str()).unwrap_or("-")
        ),
    );
    match SessionWorker::start(sid, host.cfg.clone(), host.events_tx.clone(), host.hwnd.0 as isize) {
        Ok(worker) => {
            host.worker = Some(worker);
            ui::show_status(host, Tone::Info, K::Starting.text(), None, None);
        }
        Err(e) => {
            diag::log("session", &format!("worker_start_failed code={}", e.code));
            host.machine.abort_to_ready();
            reset_round(host);
            let text = fill(K::ErrInit.text(), &[("reason", &e.code)]);
            ui::show_status(host, Tone::Error, &text, None, Some(5000));
        }
    }
}

/// 请求停止当前轮：Connecting / Listening → Stopping，工作线程停止采集并发送 `--end--`。
fn stop_session(host: &mut Host) {
    if let Some(sid) = host.machine.hotkey_up() {
        host.watchdog_since = Some(Instant::now());
        host.session.clear_interim();
        diag::log("session", &format!("stop id={sid}"));
        ui::show_status(host, Tone::Info, K::Processing.text(), None, None);
        match &host.worker {
            Some(worker) => worker.request_stop(),
            None => {
                diag::log("session", "stop_without_worker");
                host.machine.abort_to_ready();
                reset_round(host);
                ui::show_error_status(host, "service_ended");
            }
        }
    }
}

fn retire_worker(host: &mut Host) {
    if let Some(worker) = host.worker.take() {
        worker.cancel();
        host.retired.push(worker);
    }
}

fn reset_round(host: &mut Host) {
    host.session.reset();
    host.error_for_session = None;
    host.discard_current = false;
    host.active_translate = false;
    host.target = None;
    host.watchdog_since = None;
}

pub(super) fn on_power_resume(host: &mut Host) {
    if !busy(host) {
        return;
    }
    diag::log("power", "resume_abort_session");
    host.discard_current = true;
    host.session.clear_interim();
    retire_worker(host);
    host.machine.abort_to_ready();
    reset_round(host);
    ui::hide_status(host);
    diag::log("state", "ready");
}

pub(super) fn on_watchdog(host: &mut Host) {
    let state = host.machine.state();
    diag::log("watchdog", &format!("state={state:?}"));
    host.session.clear_interim();
    retire_worker(host);
    host.machine.abort_to_ready();
    reset_round(host);
    ui::show_status(host, Tone::Error, K::ErrTimeout.text(), None, Some(3200));
    diag::log("state", "ready");
}

fn current(host: &Host, session: u64) -> bool {
    session != 0 && session == host.machine.session_id()
}

pub(super) fn on_worker_event(host: &mut Host, event: WorkerEvent) {
    match event {
        WorkerEvent::Started { session } => {
            if !current(host, session) || !busy(host) {
                diag::log("session", &format!("stale_started id={session}"));
                return;
            }
            diag::log("session", &format!("started id={session}"));
            if host.machine.started() {
                ui::show_listening(host);
            }
        }
        WorkerEvent::Interim { session, text } => {
            if !current(host, session) || !busy(host) {
                diag::log("session", &format!("stale_interim id={session}"));
                return;
            }
            if host.session_cfg.preview {
                host.session.set_interim(&text);
                if host.machine.state() == State::Listening {
                    ui::show_listening(host);
                }
            }
        }
        WorkerEvent::Final { session, text } => {
            if !current(host, session) || !busy(host) {
                diag::log("session", &format!("stale_final id={session}"));
                return;
            }
            diag::log("session", &format!("final id={session} chars={}", text.chars().count()));
            host.session.set_final(&text);
        }
        WorkerEvent::Finalizing { session } => {
            if !current(host, session) || !busy(host) {
                diag::log("session", &format!("stale_finalizing id={session}"));
                return;
            }
            if host.machine.begin_finalizing() {
                host.watchdog_since = Some(Instant::now());
                diag::log("session", &format!("finalizing id={session}"));
                ui::show_status(host, Tone::Info, K::Processing.text(), None, None);
            }
        }
        WorkerEvent::Error { session, code, message } => {
            if !current(host, session) || !busy(host) {
                diag::log("session", &format!("stale_error id={session} code={code}"));
                return;
            }
            diag::log("session", &format!("error id={session} code={code} msg={message}"));
            host.error_for_session = Some((code.clone(), message));
            host.session.clear_interim();
            ui::show_error_status(host, &code);
        }
        WorkerEvent::Ended { session } => ui::on_end(host, session),
    }
}
