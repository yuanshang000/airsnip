// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主界面反馈与文本提交（ADR 0080）：状态条、结果悬浮窗、错误提示与最终文本出口。
//! 中间结果只进状态条预览；只有 `data.is_last` 的最终文本才会提交/翻译。

use crate::i18n::{SpeechKey as K, fill};

use super::super::super::diag;
use super::super::super::input;
use super::super::super::status::Tone;
use super::super::Host;

pub(super) fn show_status(host: &Host, tone: Tone, title: &str, detail: Option<&str>, auto_hide_ms: Option<u32>) {
    if let Some(s) = &host.status {
        s.show(tone, title, detail, auto_hide_ms);
    }
}

pub(super) fn hide_status(host: &Host) {
    if let Some(s) = &host.status {
        s.hide();
    }
}

pub(super) fn show_listening(host: &Host) {
    let preview = if host.session_cfg.preview && !host.session.interim().is_empty() {
        Some(host.session.interim())
    } else {
        None
    };
    show_status(host, Tone::Listening, K::Listening.text(), preview, None);
}

pub(super) fn show_error_status(host: &Host, code: &str) {
    let (text, tone, ms) = match code {
        "network" => (K::ErrNetwork.text().to_string(), Tone::Error, 5000),
        "connect_timeout" | "start_timeout" => (K::ErrConnectTimeout.text().to_string(), Tone::Error, 5000),
        "tls" => (K::ErrTls.text().to_string(), Tone::Error, 5000),
        "final_timeout" => (K::ErrFinalTimeout.text().to_string(), Tone::Error, 5000),
        "protocol" => (K::ErrProtocol.text().to_string(), Tone::Error, 5000),
        "token" => (K::ErrToken.text().to_string(), Tone::Error, 5000),
        "encoding" | "audio_overflow" => (K::ErrEncoding.text().to_string(), Tone::Error, 5000),
        "segments" => (K::ErrSegments.text().to_string(), Tone::Error, 5000),
        "not_allowed" => (K::ErrMicPermission.text().to_string(), Tone::Error, 6000),
        "audio_capture" => (K::ErrMicBusy.text().to_string(), Tone::Error, 6000),
        "no_speech" => (K::NoSpeech.text().to_string(), Tone::Info, 1800),
        "language_not_supported" => (K::ErrLanguage.text().to_string(), Tone::Error, 5000),
        "unsupported" => (K::ErrUnsupported.text().to_string(), Tone::Error, 6000),
        "aborted" | "start_failed" | "service_ended" => (K::ErrServiceEnded.text().to_string(), Tone::Error, 4000),
        other => (fill(K::ErrUnknown.text(), &[("code", other)]), Tone::Error, 4000),
    };
    let title = fill(
        K::ChannelError.text(),
        &[("provider", host.session_cfg.provider.name()), ("error", &text)],
    );
    show_status(host, tone, &title, Some(K::ManualSwitch.text()), Some(ms));
}

/// 一轮工作线程结束：按错误/放弃/正常结束分流，正常结束且已有最终结果才提交一次。
pub(super) fn on_end(host: &mut Host, session: u64) {
    if session == 0 || session != host.machine.session_id() {
        diag::log("session", &format!("stale_end id={session}"));
        return;
    }
    let Some(ended) = host.machine.end() else {
        return;
    };
    host.watchdog_since = None;
    if let Some(mut worker) = host.worker.take() {
        if worker.session() == session {
            worker.join();
        } else {
            host.retired.push(worker);
        }
    }
    let err = host.error_for_session.take();
    let has_final = host.session.has_final();
    let final_text = host.session.final_text().to_string();
    host.session.clear_interim();
    diag::log(
        "session",
        &format!(
            "end id={} stopped={} error={} final={} chars={}",
            ended.session,
            ended.user_stopped,
            err.as_ref().map(|e| e.0.as_str()).unwrap_or("-"),
            has_final,
            final_text.chars().count()
        ),
    );
    if err.is_some() {
        // 出错轮次：绝不提交部分结果；错误提示已显示。
        host.session.reset();
        host.target = None;
        host.discard_current = false;
        host.active_translate = false;
    } else if host.discard_current {
        host.session.reset();
        host.target = None;
        host.discard_current = false;
        host.active_translate = false;
        hide_status(host);
    } else if ended.user_stopped || has_final {
        let translate = host.active_translate;
        host.active_translate = false;
        host.session.reset();
        if final_text.trim().is_empty() {
            host.target = None;
            show_status(host, Tone::Info, K::NoSpeech.text(), None, Some(1800));
        } else if translate {
            translate_final(host, &final_text);
        } else {
            submit_final(host, &final_text);
        }
    } else {
        // 用户未停止且未拿到最终结果：服务异常结束，不自动重试。
        host.session.reset();
        host.target = None;
        host.active_translate = false;
        show_error_status(host, "service_ended");
    }
    diag::log("state", "ready");
}

/// 语音翻译：识别结束后先在线翻译，再按与语音输入相同的出口输出译文（光标处输入 /
/// 无焦点悬浮窗 / 剪贴板），不向外部应用发送原文。
fn translate_final(host: &mut Host, text: &str) {
    diag::log("translate", &format!("start chars={}", text.chars().count()));
    super::translate::start(host, text);
}

pub(super) fn submit_final(host: &mut Host, text: &str) {
    let target = host.target.take();
    if host.session_cfg.auto_submit {
        if let Some(t) = target
            && input::target_still_valid(&t)
            && input::type_text(text)
        {
            show_status(host, Tone::Success, K::Done.text(), None, Some(1400));
            diag::log("submit", &format!("typed chars={}", text.chars().count()));
            return;
        }
        if host.session_cfg.floating_window {
            hide_status(host);
            if let Some(r) = &mut host.result {
                r.show(text);
            }
            diag::log("submit", &format!("floating chars={}", text.chars().count()));
        } else if input::copy_fallback(text) {
            show_status(
                host,
                Tone::Info,
                K::ResultTitle.text(),
                Some(K::CopiedFallback.text()),
                Some(2800),
            );
            diag::log("submit", &format!("clipboard chars={}", text.chars().count()));
        } else {
            let msg = fill(K::ErrUnknown.text(), &[("code", "clipboard")]);
            show_status(host, Tone::Error, &msg, None, Some(3500));
        }
    } else if host.session_cfg.floating_window {
        hide_status(host);
        if let Some(r) = &mut host.result {
            r.show(text);
        }
        diag::log("submit", &format!("result_window chars={}", text.chars().count()));
    } else if input::copy_fallback(text) {
        show_status(
            host,
            Tone::Success,
            K::Done.text(),
            Some(K::CopiedFallback.text()),
            Some(2400),
        );
        diag::log("submit", &format!("clipboard chars={}", text.chars().count()));
    } else {
        let msg = fill(K::ErrUnknown.text(), &[("code", "clipboard")]);
        show_status(host, Tone::Error, &msg, None, Some(3500));
    }
}
