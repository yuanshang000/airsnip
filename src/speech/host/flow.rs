// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主流程（ADR 0072）：热键、页面事件、状态推进与超时兜底；恢复在 `flow::recovery`，
//! 界面反馈与最终提交在 `flow::ui`。

mod recovery;
mod translate;
mod ui;

use std::time::Instant;

use crate::i18n::SpeechKey as K;

use super::super::diag;
use super::super::input;
use super::super::ipc::{self, Incoming};
use super::super::process;
use super::super::state::State;
use super::super::status::Tone;
use super::Host;

pub(super) fn start_initial(host: &mut Host) {
    recovery::start_initial(host);
}

/// 取走后台线程完成的语音翻译结果。
pub(super) fn take_translated() -> Option<(u64, Result<String, String>)> {
    translate::take()
}

/// 把翻译结果交给当前宿主（过期请求忽略，有效译文走与语音输入相同的提交流程）。
pub(super) fn on_translated(host: &mut Host, request_id: u64, outcome: Result<String, String>) {
    translate::on_result(host, request_id, outcome);
}

pub(super) fn on_ready_timeout(host: &mut Host) {
    recovery::on_ready_timeout(host);
}

pub(super) fn on_process_failed(host: &mut Host, kind: i32) {
    recovery::on_process_failed(host, kind);
}

fn busy(host: &Host) -> bool {
    host.machine.busy()
}

/// 热键按下（切换式）：Ready 开始一轮（`translate` 决定本轮是语音输入还是语音翻译）；
/// Starting/Listening 再次按下停止（沿用本轮模式）；其它状态提示/忽略。
pub(super) fn on_hotkey_down(host: &mut Host, translate: bool) {
    // 新的一轮开始前收起旧结果窗（不抢焦点）
    if let Some(r) = &host.result {
        r.hide();
    }
    match host.machine.state() {
        State::Ready => start_session(host, translate),
        State::Starting | State::Listening => stop_session(host),
        State::Initializing | State::Recovering => {
            ui::show_status(host, Tone::Info, K::NotReady.text(), None, Some(1800));
        }
        State::Failed => {
            ui::show_status(host, Tone::Error, K::FailedHint.text(), None, Some(2600));
        }
        _ => {}
    }
}

fn start_session(host: &mut Host, translate: bool) {
    if let Some(sid) = host.machine.hotkey_down() {
        host.session.reset();
        host.error_for_session = None;
        host.discard_current = false;
        host.active_translate = translate;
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
        if let Err(e) = host.send(&ipc::start_command(sid)) {
            diag::log("ipc", &format!("start_send_failed {e}"));
            recovery::start_recovery(host);
            return;
        }
        ui::show_status(host, Tone::Info, K::Starting.text(), None, None);
    }
}

/// 请求停止当前轮：Starting / Listening → Stopping，等待当前轮 END；Stopping 不重复发送。
fn stop_session(host: &mut Host) {
    if let Some(sid) = host.machine.hotkey_up() {
        host.watchdog_since = Some(Instant::now());
        host.session.clear_interim();
        diag::log("session", &format!("stop id={sid}"));
        ui::show_status(host, Tone::Info, K::Processing.text(), None, None);
        if let Err(e) = host.send(&ipc::stop_command(sid)) {
            diag::log("ipc", &format!("stop_send_failed {e}"));
            recovery::start_recovery(host);
        }
    }
}

pub(super) fn on_power_resume(host: &mut Host) {
    if !busy(host) {
        return;
    }
    diag::log("power", "resume_abort_session");
    host.discard_current = true;
    host.session.clear_interim();
    if let Some(sid) = host.machine.hotkey_up() {
        host.watchdog_since = Some(Instant::now());
        if host.send(&ipc::stop_command(sid)).is_err() {
            recovery::start_recovery(host);
        } else {
            ui::show_status(host, Tone::Info, K::Processing.text(), None, None);
        }
    }
}

pub(super) fn on_watchdog(host: &mut Host) {
    let state = host.machine.state();
    diag::log("watchdog", &format!("state={state:?}"));
    let sid = host.machine.session_id();
    if sid != 0 {
        let _ = host.send(&ipc::stop_command(sid));
    }
    host.machine.abort_to_ready();
    host.session.reset();
    host.error_for_session = None;
    host.discard_current = false;
    host.active_translate = false;
    host.target = None;
    ui::show_status(host, Tone::Error, K::ErrTimeout.text(), None, Some(3200));
    process::log_snapshot("after_watchdog", recovery::env_of(host));
}

pub(super) fn on_page_message(host: &mut Host, raw: &str) {
    let msg = match ipc::parse_incoming(raw) {
        Ok(m) => m,
        Err(rej) => {
            diag::log("ipc", &format!("rejected {rej:?}"));
            return;
        }
    };
    match msg {
        Incoming::Ready { version } => {
            if version == 1 {
                on_ready(host);
            }
        }
        Incoming::Started { session } => {
            if session == 0 || session != host.machine.session_id() || !busy(host) {
                diag::log("ipc", &format!("stale_started session={session}"));
                return;
            }
            diag::log("session", &format!("started id={session}"));
            if host.machine.js_started() {
                ui::show_listening(host);
            }
        }
        Incoming::Interim {
            session,
            sequence,
            text,
        } => {
            if session == 0 || session != host.machine.session_id() || !busy(host) {
                diag::log("ipc", &format!("stale_interim session={session} seq={sequence}"));
                return;
            }
            let preview = host.cfg.preview;
            let ok = host.session.push_interim(sequence, text, preview);
            if ok && preview && host.machine.state() == State::Listening {
                ui::show_listening(host);
            }
        }
        Incoming::Final {
            session,
            sequence,
            text,
        } => {
            if session == 0 || session != host.machine.session_id() || !busy(host) {
                diag::log("ipc", &format!("stale_final session={session} seq={sequence}"));
                return;
            }
            let ok = host.session.push_final(sequence, text);
            if ok {
                diag::log("ipc", &format!("final session={session} seq={sequence}"));
                if host.machine.state() == State::Listening {
                    ui::show_listening(host);
                }
            } else {
                diag::log("ipc", &format!("duplicate_or_old_final seq={sequence}"));
            }
        }
        Incoming::Error { session, code, message } => on_error(host, session, code, message),
        Incoming::End { session } => ui::on_end(host, session),
    }
}

fn on_error(host: &mut Host, session: u64, code: String, message: String) {
    if session == 0 {
        if host.machine.state() == State::Initializing {
            if code == "unsupported" {
                host.stage_since = None;
                host.machine.mark_failed();
                recovery::release_webview(host);
                let text = K::ErrUnsupported.text().to_string();
                ui::show_status(host, Tone::Error, &text, None, Some(6000));
                process::log_snapshot("after_failed", None);
                ui::notify_fatal(host, &text);
            } else {
                let reason = format!("{code}: {message}");
                recovery::fail_init(host, &reason);
            }
        }
        return;
    }
    if session != host.machine.session_id() || !busy(host) {
        diag::log("ipc", &format!("stale_error session={session} code={code}"));
        return;
    }
    diag::log("js_error", &format!("session={session} code={code} msg={message}"));
    host.error_for_session = Some((code.clone(), message));
    host.session.clear_interim();
    ui::show_error_status(host, &code);
}

fn on_ready(host: &mut Host) {
    let was_recovering = host.machine.state() == State::Recovering;
    if !host.machine.mark_ready() {
        diag::log("ipc", "duplicate_ready_ignored");
        return;
    }
    host.stage_since = None;
    host.watchdog_since = None;
    // 宿主窗口全程不显示、控制器保持可见；页面与 Recognition 对象保持存活，不重载。
    if was_recovering {
        ui::hide_status(host);
    }
    diag::log(
        "state",
        if was_recovering {
            "ready_after_recovery"
        } else {
            "ready"
        },
    );
    process::log_snapshot("ready", recovery::env_of(host));
}
