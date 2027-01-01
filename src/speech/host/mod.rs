// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主线程（ADR 0080）：保留单一宿主窗口与 STA 消息循环，负责热键分发、状态窗/结果窗、
//! 一次性超时兜底与工作线程事件消费；识别网络与音频都在会话工作线程内完成。

mod flow;
mod hook;
mod lifecycle;

use std::sync::mpsc::{Receiver, SyncSender};
use std::time::Instant;

use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::diag;
use super::input::InputTarget;
use super::result::ResultWindow;
use super::session::SessionData;
use super::session::worker::{SessionWorker, WorkerEvent};
use super::state::Machine;
use super::status::StatusWindow;
use super::{Cmd, SpeechSettings, StartupInfo};

pub(super) const WM_SPEECH_WAKE: u32 = WM_APP + 60;
const HOST_CLASS: PCWSTR = w!("airsnip.speech.host");

pub(super) struct Host {
    pub(super) hwnd: HWND,
    pub(super) rx: Receiver<Cmd>,
    pub(super) events_rx: Receiver<WorkerEvent>,
    pub(super) events_tx: SyncSender<WorkerEvent>,
    pub(super) worker: Option<SessionWorker>,
    pub(super) retired: Vec<SessionWorker>,
    pub(super) machine: Machine,
    pub(super) cfg: SpeechSettings,
    pub(super) session_cfg: SpeechSettings,
    pub(super) hotkey_key: u32,
    pub(super) hotkey_mods: u32,
    pub(super) translate_key: u32,
    pub(super) translate_mods: u32,
    /// 当前这一轮是否为语音翻译模式（由开启它的热键决定，停止时沿用）。
    pub(super) active_translate: bool,
    /// 最近一次语音翻译请求代号；0 表示没有等待中的翻译，过期结果按代号丢弃。
    pub(super) translation_gen: u64,
    pub(super) translation_token: Option<crate::translate::TranslationToken>,
    pub(super) translation_provider: crate::settings::ProviderKind,
    pub(super) session: SessionData,
    pub(super) error_for_session: Option<(String, String)>,
    pub(super) discard_current: bool,
    pub(super) target: Option<InputTarget>,
    pub(super) status: Option<StatusWindow>,
    pub(super) result: Option<ResultWindow>,
    pub(super) hook: Option<HHOOK>,
    pub(super) watchdog_since: Option<Instant>,
    deadline_at: Option<Instant>,
    pub(super) shutting_down: bool,
}

impl Host {
    /// 宿主线程入口（阻塞直到 Shutdown 命令或消息循环结束）。
    pub(super) fn run(
        rx: Receiver<Cmd>,
        main_hwnd: HWND,
        hinstance: HINSTANCE,
        cfg: SpeechSettings,
        key: u32,
        mods: u32,
        translate_key: u32,
        translate_mods: u32,
        startup: std::sync::mpsc::Sender<StartupInfo>,
    ) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            // 先创建线程消息队列，保证主线程 PostThreadMessage 可达。
            let mut boot = MSG::default();
            let _ = PeekMessageW(&mut boot, None, 0, 0, PM_NOREMOVE);
        }
        let tid = unsafe { GetCurrentThreadId() };
        let _ = startup.send(StartupInfo { thread_id: tid });
        let Some(mut host) = lifecycle::new(rx, hinstance, cfg, key, mods, translate_key, translate_mods) else {
            diag::log("fatal", "host_window_create_failed");
            super::report_fatal(main_hwnd, crate::i18n::SpeechKey::FailedHint.text());
            return;
        };
        host.start_initial();
        diag::log("state", &format!("thread_start tid={tid}"));
        let mut msg = MSG::default();
        loop {
            // 先处理主线程命令再消费热键/工作线程事件，极快点按也不丢停止。
            host.handle_commands();
            if host.shutting_down {
                break;
            }
            host.tick();
            host.process_worker_events();
            host.tick();
            let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            if ret.0 <= 0 {
                break;
            }
            if !msg.hwnd.0.is_null() {
                unsafe {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        host.shutdown();
        unsafe { CoUninitialize() };
    }

    fn handle_commands(&mut self) {
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                Cmd::HotkeyDown(translate) => flow::on_hotkey_down(self, translate),
                Cmd::Config(cfg, key, mods, translate_key, translate_mods) => {
                    self.cfg = cfg;
                    if key != self.hotkey_key || mods != self.hotkey_mods {
                        self.hotkey_key = key;
                        self.hotkey_mods = mods;
                        hook::set_vk(key);
                    }
                    if translate_key != self.translate_key || translate_mods != self.translate_mods {
                        self.translate_key = translate_key;
                        self.translate_mods = translate_mods;
                        hook::set_translate(translate_key, translate_mods);
                    }
                }
                Cmd::PowerResume => flow::on_power_resume(self),
                Cmd::Shutdown => {
                    self.shutting_down = true;
                    return;
                }
            }
        }
    }

    fn tick(&mut self) {
        // 纯修饰键热键（如右 Alt）或纯修饰键组合（如 Alt+Shift）由低级钩子投递按下事件；
        // 普通热键走主线程 RegisterHotKey。
        if hook::take_press() {
            flow::on_hotkey_down(self, false);
        }
        if hook::take_translate_press() {
            flow::on_hotkey_down(self, true);
        }
        if let Some((request_id, outcome)) = flow::take_translated() {
            flow::on_translated(self, request_id, outcome);
        }
        self.reap_retired();
        self.check_timeouts();
        self.arm_deadline();
    }

    fn reap_retired(&mut self) {
        let mut remaining = Vec::new();
        for mut worker in std::mem::take(&mut self.retired) {
            if worker.is_finished() {
                worker.join();
            } else {
                remaining.push(worker);
            }
        }
        self.retired = remaining;
    }

    /// 一次性截止定时器（非轮询）：只在 Connecting / Stopping / Finalizing 等待期间设置；
    /// 空闲 Listening 与 Ready 不产生任何定时唤醒。
    fn arm_deadline(&mut self) {
        const TIMER_DEADLINE: usize = 0x5A02;
        let next = self
            .watchdog_since
            .and_then(|since| flow::watchdog_limit(&self.session_cfg, self.machine.state()).map(|limit| since + limit));
        if next == self.deadline_at {
            return;
        }
        self.deadline_at = next;
        unsafe {
            if let Some(at) = next {
                let ms = at
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(20, 60_000) as u32;
                let _ = SetTimer(Some(self.hwnd), TIMER_DEADLINE, ms, None);
            } else {
                let _ = KillTimer(Some(self.hwnd), TIMER_DEADLINE);
            }
        }
    }

    fn check_timeouts(&mut self) {
        let Some(since) = self.watchdog_since else {
            return;
        };
        let Some(limit) = flow::watchdog_limit(&self.session_cfg, self.machine.state()) else {
            return;
        };
        if Instant::now().duration_since(since) > limit {
            self.watchdog_since = None;
            flow::on_watchdog(self);
        }
    }

    fn process_worker_events(&mut self) {
        while let Ok(event) = self.events_rx.try_recv() {
            flow::on_worker_event(self, event);
            if self.shutting_down {
                break;
            }
        }
    }

    fn start_initial(&mut self) {
        flow::start_initial(self);
    }

    fn shutdown(&mut self) {
        lifecycle::shutdown(self);
    }
}
