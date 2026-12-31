// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主初始化与崩溃恢复（ADR 0072）：只在初始化/恢复时创建唯一 WebView2；
//! 恢复先释放旧实例并确认旧进程组退出，绝不允许两个有效实例并存。

use std::time::{Duration, Instant};

use crate::i18n::{SpeechKey as K, fill};

use super::super::super::diag;
use super::super::super::process;
use super::super::super::resources;
use super::super::super::state::State;
use super::super::super::status::Tone;
use super::super::super::webview::WebView2;
use super::super::Host;
use super::ui;

pub(super) fn env_of<'a>(
    host: &'a Host,
) -> Option<&'a webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment> {
    host.webview.as_ref().map(|w| w.env())
}

pub(super) fn start_initial(host: &mut Host) {
    host.stage_since = Some(Instant::now());
    let web_dir = match resources::ensure_web_dir() {
        Ok(d) => d,
        Err(e) => {
            fail_init(host, &e);
            return;
        }
    };
    match WebView2::create(host.hwnd, &resources::profile_dir(), &web_dir, host.queue.clone()) {
        Ok(wv) => {
            host.webview = Some(wv);
            host.stage_since = Some(Instant::now());
            diag::log("webview", "created");
            process::log_snapshot("after_create", env_of(host));
        }
        Err(e) => fail_init(host, &e),
    }
}

pub(super) fn fail_init(host: &mut Host, reason: &str) {
    host.stage_since = None;
    host.machine.mark_failed();
    release_webview(host);
    let text = fill(K::ErrInit.text(), &[("reason", reason)]);
    diag::log("state", &format!("failed init: {reason}"));
    ui::show_status(host, Tone::Error, &text, None, Some(6000));
    process::log_snapshot("after_failed", None);
    ui::notify_fatal(host, &text);
}

fn fail_recovery(host: &mut Host, reason: &str) {
    host.stage_since = None;
    host.machine.mark_failed();
    release_webview(host);
    let text = fill(K::ErrRecovery.text(), &[("reason", reason)]);
    diag::log("state", &format!("failed recovery: {reason}"));
    ui::show_status(host, Tone::Error, &text, None, Some(6000));
    process::log_snapshot("after_failed", None);
    ui::notify_fatal(host, &text);
}

pub(super) fn release_webview(host: &mut Host) {
    if let Some(wv) = host.webview.take() {
        let pids = process::pids(wv.env());
        let _ = wv.set_visible(false);
        wv.close();
        let _ = process::ensure_gone(&pids, 1500);
    }
}

/// 进入 Recovering：先释放旧实例、确认旧进程组退出，再创建唯一新实例。
pub(super) fn start_recovery(host: &mut Host) {
    let had = host.machine.begin_recovery();
    diag::log("state", &format!("recovering had_session={had}"));
    host.session.reset();
    host.error_for_session = None;
    host.discard_current = false;
    host.active_translate = false;
    host.target = None;
    host.watchdog_since = None;
    if let Some(wv) = host.webview.take() {
        let pids = process::pids(wv.env());
        let _ = wv.set_visible(false);
        wv.close();
        let gone = process::ensure_gone(&pids, 1600);
        diag::log("recover", &format!("closed pids={} gone={gone}", pids.len()));
    }
    process::log_snapshot("before_recovery", None);
    let now = Instant::now();
    let in_window = host
        .recovery_at
        .map(|t| now.duration_since(t) < Duration::from_secs(60))
        .unwrap_or(false);
    if in_window {
        host.recovery_count += 1;
    } else {
        host.recovery_at = Some(now);
        host.recovery_count = 1;
    }
    if host.recovery_count > 3 {
        fail_recovery(host, "too many crashes");
        return;
    }
    ui::show_status(host, Tone::Info, K::Starting.text(), None, None);
    host.stage_since = Some(now);
    let web_dir = match resources::ensure_web_dir() {
        Ok(d) => d,
        Err(e) => {
            fail_recovery(host, &e);
            return;
        }
    };
    match WebView2::create(host.hwnd, &resources::profile_dir(), &web_dir, host.queue.clone()) {
        Ok(wv) => {
            host.webview = Some(wv);
            diag::log("recover", "recreated");
            process::log_snapshot("after_recover_create", env_of(host));
        }
        Err(e) => fail_recovery(host, &e),
    }
}

pub(super) fn on_ready_timeout(host: &mut Host) {
    match host.machine.state() {
        State::Recovering => fail_recovery(host, "READY timeout"),
        State::Initializing => fail_init(host, "READY timeout"),
        _ => {}
    }
}

pub(super) fn on_process_failed(host: &mut Host, kind: i32) {
    diag::log("crash", &format!("process_failed kind={kind}"));
    if matches!(
        host.machine.state(),
        State::Disabled | State::Failed | State::Recovering
    ) {
        return;
    }
    start_recovery(host);
}
