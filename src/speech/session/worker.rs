// SPDX-License-Identifier: GPL-3.0-only
//! 单轮识别工作线程（ADR 0080）：独立线程完成 WebSocket 连接、started 确认、麦克风采集、
//! 音频发送、最终结果等待与资源释放；通过有界事件通道回报宿主，绝不阻塞 Win32 消息循环。
//! 协议与采集循环见 `worker/run.rs`。

mod doubao;
mod run;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::speech::asr::error::AsrError;
use crate::speech::config::SpeechSettings;

/// 工作线程投递事件后唤醒宿主消息循环（宿主窗口过程仅消费唤醒，不承载业务）。
pub(crate) const WM_SPEECH_EVENT: u32 = WM_APP + 64;

const CTRL_RUN: u8 = 0;
const CTRL_STOP: u8 = 1;
const CTRL_CANCEL: u8 = 2;

#[derive(Debug)]
pub(crate) enum WorkerEvent {
    Started {
        session: u64,
    },
    Interim {
        session: u64,
        text: String,
    },
    Final {
        session: u64,
        text: String,
    },
    Finalizing {
        session: u64,
    },
    Error {
        session: u64,
        code: String,
        message: String,
    },
    Ended {
        session: u64,
    },
}

/// 宿主持有的工作线程句柄；停止 / 取消通过原子状态传递，不阻塞消息线程。
pub(crate) struct SessionWorker {
    session: u64,
    control: Arc<AtomicU8>,
    handle: Option<JoinHandle<()>>,
}

impl SessionWorker {
    pub(crate) fn start(
        session: u64,
        cfg: SpeechSettings,
        events: SyncSender<WorkerEvent>,
        wake_hwnd: isize,
    ) -> Result<Self, AsrError> {
        let control = Arc::new(AtomicU8::new(CTRL_RUN));
        let c = control.clone();
        let handle = std::thread::Builder::new()
            .name(format!("airsnip-asr-{session}"))
            .spawn(move || worker_main(session, cfg, events, wake_hwnd, c))
            .map_err(|e| AsrError::new("start_failed", format!("spawn asr worker: {e}")))?;
        Ok(Self {
            session,
            control,
            handle: Some(handle),
        })
    }

    pub(crate) fn session(&self) -> u64 {
        self.session
    }

    pub(crate) fn request_stop(&self) {
        let _ = self
            .control
            .compare_exchange(CTRL_RUN, CTRL_STOP, Ordering::SeqCst, Ordering::SeqCst);
    }

    pub(crate) fn cancel(&self) {
        self.control.store(CTRL_CANCEL, Ordering::SeqCst);
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub(crate) fn join(&mut self) {
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SessionWorker {
    fn drop(&mut self) {
        if self.handle.as_ref().is_some_and(|h| !h.is_finished()) {
            self.cancel();
            self.join();
        }
    }
}

/// 工作线程 → 宿主的事件出口：入队成功后唤醒宿主窗口，失败（宿主已退出）静默丢弃。
struct Emitter {
    session: u64,
    tx: SyncSender<WorkerEvent>,
    hwnd: isize,
}

impl Emitter {
    fn send(&self, event: WorkerEvent) {
        if self.tx.send(event).is_ok() && self.hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut core::ffi::c_void)),
                    WM_SPEECH_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }
    fn started(&self) {
        self.send(WorkerEvent::Started { session: self.session });
    }
    fn interim(&self, text: String) {
        self.send(WorkerEvent::Interim {
            session: self.session,
            text,
        });
    }
    fn final_text(&self, text: String) {
        self.send(WorkerEvent::Final {
            session: self.session,
            text,
        });
    }
    fn finalizing(&self) {
        self.send(WorkerEvent::Finalizing { session: self.session });
    }
    fn error(&self, code: String, message: String) {
        self.send(WorkerEvent::Error {
            session: self.session,
            code,
            message,
        });
    }
    fn ended(&self) {
        self.send(WorkerEvent::Ended { session: self.session });
    }
}

fn control_stop(control: &AtomicU8) -> bool {
    matches!(control.load(Ordering::SeqCst), CTRL_STOP | CTRL_CANCEL)
}

fn control_cancel(control: &AtomicU8) -> bool {
    control.load(Ordering::SeqCst) == CTRL_CANCEL
}

fn worker_main(session: u64, cfg: SpeechSettings, tx: SyncSender<WorkerEvent>, hwnd: isize, control: Arc<AtomicU8>) {
    let emit = Emitter { session, tx, hwnd };
    let result = if !cfg.active() {
        Err(AsrError::new("consent", "provider consent required"))
    } else {
        match cfg.provider {
            crate::speech::config::SpeechProvider::Vivo => run::session(&cfg, &emit, &control),
            crate::speech::config::SpeechProvider::Doubao => doubao::session(&cfg, &emit, control.clone()),
        }
    };
    if control_cancel(&control) {
        crate::speech::diag::log("session", "cancelled");
    } else {
        match result {
            Ok(()) => crate::speech::diag::log("session", "completed"),
            Err(e) => {
                crate::speech::diag::log("session", &format!("failed code={} detail={}", e.code, e.detail));
                emit.error(e.code, e.detail);
            }
        }
    }
    emit.ended();
}
