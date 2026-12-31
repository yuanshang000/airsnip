// SPDX-License-Identifier: GPL-3.0-only
//! 语音宿主线程（ADR 0072）：唯一 WebView2 实例所在线程的 STA 消息循环。
//! 负责宿主窗口、命令/浏览器事件分发与一次性超时兜底；热键松键在 `hook`，
//! 页面事件与恢复/提交细节在 `flow`。

mod flow;
mod hook;
mod lifecycle;

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::diag;
use super::input::InputTarget;
use super::ipc::SessionLog;
use super::result::ResultWindow;
use super::state::{Machine, State};
use super::status::StatusWindow;
use super::webview::{BrowserEvent, EventQueue, WebView2};
use super::{Cmd, SpeechSettings, StartupInfo};

pub(super) const WM_SPEECH_WAKE: u32 = WM_APP + 60;
const HOST_CLASS: PCWSTR = w!("airsnip.speech.host");
/// 启动阶段等待页面 READY 的上限（一次性超时，不轮询）。
const READY_TIMEOUT: Duration = Duration::from_millis(15_000);
/// Starting 阶段等待 onstart/错误的兜底；Stopping 等待 onend 的兜底。
const START_TIMEOUT: Duration = Duration::from_millis(10_000);
const STOP_TIMEOUT: Duration = Duration::from_millis(8_000);

pub(super) struct Host {
    pub(super) hwnd: HWND,
    pub(super) main_hwnd: HWND,
    pub(super) rx: Receiver<Cmd>,
    pub(super) queue: EventQueue,
    pub(super) webview: Option<WebView2>,
    pub(super) machine: Machine,
    pub(super) cfg: SpeechSettings,
    pub(super) hotkey_key: u32,
    pub(super) hotkey_mods: u32,
    pub(super) translate_key: u32,
    pub(super) translate_mods: u32,
    /// 当前这一轮是否为语音翻译模式（由开启它的热键决定，停止时沿用）。
    pub(super) active_translate: bool,
    /// 最近一次语音翻译请求代号；0 表示没有等待中的翻译，过期结果按代号丢弃。
    pub(super) translation_gen: u64,
    pub(super) session: SessionLog,
    pub(super) error_for_session: Option<(String, String)>,
    pub(super) discard_current: bool,
    pub(super) target: Option<InputTarget>,
    pub(super) status: Option<StatusWindow>,
    pub(super) result: Option<ResultWindow>,
    pub(super) hook: Option<HHOOK>,
    pub(super) stage_since: Option<Instant>,
    pub(super) watchdog_since: Option<Instant>,
    deadline_at: Option<Instant>,
    pub(super) recovery_at: Option<Instant>,
    pub(super) recovery_count: u32,
    pub(super) shutting_down: bool,
}

impl Host {
    pub(super) fn send(&self, json: &str) -> Result<(), String> {
        match &self.webview {
            Some(wv) => wv.post_json(json),
            None => Err("webview not available".into()),
        }
    }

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
        let Some(mut host) = lifecycle::new(rx, main_hwnd, hinstance, cfg, key, mods, translate_key, translate_mods)
        else {
            diag::log("fatal", "host_window_create_failed");
            return;
        };
        host.start_initial();
        diag::log("state", &format!("thread_start tid={tid}"));
        let mut msg = MSG::default();
        loop {
            // 先处理主线程命令再消费松键事件：极快点按（keyup 先于 HotkeyDown 命令到达）
            // 时也能从 Starting 正确进入 Stopping，不丢松键。
            host.handle_commands();
            if host.shutting_down {
                break;
            }
            host.tick();
            host.process_browser_events();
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
        self.check_timeouts();
        self.arm_deadline();
    }

    /// 一次性截止定时器（非轮询）：只在等待 READY / Starting / Stopping 期间设置；
    /// 没有截止时间时取消定时器，空闲时不产生任何唤醒。
    fn arm_deadline(&mut self) {
        const TIMER_DEADLINE: usize = 0x5A02;
        let state = self.machine.state();
        let mut next: Option<Instant> = None;
        if matches!(state, State::Initializing | State::Recovering)
            && let Some(since) = self.stage_since
        {
            next = Some(since + READY_TIMEOUT);
        }
        if let Some(since) = self.watchdog_since {
            let limit = if state == State::Stopping {
                Some(STOP_TIMEOUT)
            } else if state == State::Starting {
                Some(START_TIMEOUT)
            } else {
                None
            };
            if let Some(limit) = limit {
                let at = since + limit;
                next = Some(next.map_or(at, |cur| cur.min(at)));
            }
        }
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

    fn process_browser_events(&mut self) {
        loop {
            let events: Vec<BrowserEvent> = {
                let mut q = self.queue.borrow_mut();
                std::mem::take(&mut *q)
            };
            if events.is_empty() {
                break;
            }
            for ev in events {
                match ev {
                    BrowserEvent::Message(raw) => flow::on_page_message(self, &raw),
                    BrowserEvent::ProcessFailed { kind } => flow::on_process_failed(self, kind),
                    BrowserEvent::Permission { kind, uri, allowed } => {
                        diag::log("permission", &format!("kind={kind} allowed={allowed} uri={uri}"));
                    }
                    BrowserEvent::Navigation { ok, status } => {
                        diag::log("navigation", &format!("ok={ok} status={status}"));
                    }
                }
            }
        }
    }

    fn check_timeouts(&mut self) {
        let now = Instant::now();
        if let Some(since) = self.stage_since
            && now.duration_since(since) > READY_TIMEOUT
            && matches!(self.machine.state(), State::Initializing | State::Recovering)
        {
            self.stage_since = None;
            flow::on_ready_timeout(self);
            return;
        }
        if let Some(since) = self.watchdog_since {
            let limit = if self.machine.state() == State::Stopping {
                STOP_TIMEOUT
            } else if self.machine.state() == State::Starting {
                START_TIMEOUT
            } else {
                Duration::MAX
            };
            if now.duration_since(since) > limit {
                self.watchdog_since = None;
                flow::on_watchdog(self);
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
