// SPDX-License-Identifier: GPL-3.0-only
//! 选区检测后台 worker（ADR 0074）：单线程常驻、阻塞等任务（待机 0% CPU）；
//! 松开鼠标后防抖 100ms 再查 UIA；拖选 / 双击 / 键盘选区等疑似手势在首轮未取到选区时
//! 追加最多两次短间隔重试（浏览器 / Electron 提交选区与激活 UIA 有延迟）。
//! 新事件覆盖旧任务，过期结果按代号丢弃。

use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::settings::SelectionTranslateSettings;

use super::WM_SEL_RESULT;
use super::clipboard;
use super::diag;
use super::positioning::RectPx;
use super::uia::Uia;

/// 防抖窗口（毫秒）：鼠标松开后等待这段时间无新事件才发起 UIA 查询。
pub const DEBOUNCE_MS: u64 = 100;
/// 重试间隔（毫秒）。
const RETRY_MS: u64 = 70;
/// 疑似选区手势最多尝试次数（首轮 + 两次重试）。
const DEEP_ATTEMPTS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectData {
    pub text: Option<String>,
    pub rect: Option<RectPx>,
    pub point: (i32, i32),
    /// 是否允许剪贴板兼容回退（自身进程 / 排除进程 / 密码框 / 未响应时为 false）。
    pub eligible: bool,
}

impl DetectData {
    pub fn none(point: (i32, i32), eligible: bool) -> Self {
        Self {
            text: None,
            rect: None,
            point,
            eligible,
        }
    }
}

pub struct Outcome {
    pub seq: u64,
    pub data: DetectData,
    pub elapsed_ms: u64,
}

struct Job {
    seq: u64,
    point: (i32, i32),
    cfg: SelectionTranslateSettings,
    deep: bool,
}

static SENDER: OnceLock<Mutex<Option<SyncSender<Job>>>> = OnceLock::new();
static RESULT: Mutex<Option<Outcome>> = Mutex::new(None);

fn sender_slot() -> &'static Mutex<Option<SyncSender<Job>>> {
    SENDER.get_or_init(|| Mutex::new(None))
}

/// 启动常驻 worker（只启动一次）。
pub(super) fn start(main_hwnd: HWND) {
    let Ok(mut slot) = sender_slot().lock() else {
        return;
    };
    if slot.is_some() {
        return;
    }
    let (tx, rx) = sync_channel::<Job>(8);
    let main_raw = main_hwnd.0 as isize;
    if std::thread::Builder::new()
        .name("airsnip-selection".into())
        .spawn(move || run(rx, main_raw))
        .is_ok()
    {
        *slot = Some(tx);
    }
}

/// 投递一次检测请求（非阻塞；通道满直接丢弃，不排队拖慢）。
pub(super) fn send(seq: u64, point: (i32, i32), cfg: SelectionTranslateSettings, deep: bool) {
    let Ok(slot) = sender_slot().lock() else {
        return;
    };
    if let Some(tx) = slot.as_ref() {
        let _ = tx.try_send(Job { seq, point, cfg, deep });
    }
}

/// 主线程按代号取出 worker 结果：只取与当前消息代号一致的项，避免旧消息把新结果先取走丢掉。
pub(super) fn take_result_for(seq: u64) -> Option<Outcome> {
    let mut slot = RESULT.lock().ok()?;
    if slot.as_ref().is_some_and(|o| o.seq == seq) {
        slot.take()
    } else {
        None
    }
}

fn detect_once(uia: Option<&Uia>, job: &Job) -> DetectData {
    match uia {
        Some(u) => u.detect(job.point, &job.cfg, job.deep),
        None => DetectData::none(job.point, false),
    }
}

fn run(rx: Receiver<Job>, main_raw: isize) {
    let uia = Uia::new();
    loop {
        let Ok(mut job) = rx.recv() else {
            return;
        };
        // 防抖：窗口内持续有新事件则顺延，只保留最后一次。
        loop {
            match rx.recv_timeout(Duration::from_millis(DEBOUNCE_MS)) {
                Ok(next) => job = next,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
        let t0 = Instant::now();
        'attempts: loop {
            let attempts = if job.deep { DEEP_ATTEMPTS } else { 1 };
            let mut data = DetectData::none(job.point, true);
            for attempt in 1..=attempts {
                let ta = Instant::now();
                data = detect_once(uia.as_ref(), &job);
                diag::log(&format!(
                    "detect seq={} attempt={attempt} deep={} text_len={:?} has_rect={} eligible={} elapsed_ms={}",
                    job.seq,
                    job.deep,
                    data.text.as_ref().map(|t| t.chars().count()),
                    data.rect.is_some(),
                    data.eligible,
                    ta.elapsed().as_millis()
                ));
                if data.text.is_some() || !data.eligible || attempt >= attempts {
                    break;
                }
                match rx.recv_timeout(Duration::from_millis(RETRY_MS)) {
                    Ok(next) => {
                        job = next;
                        continue 'attempts;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
            // 检测期间若有更新的手势排队，丢弃旧结果直接处理新任务。
            if let Ok(next) = rx.try_recv() {
                job = next;
                continue 'attempts;
            }
            if data.text.is_none() && job.deep && job.cfg.clipboard_fallback && data.eligible {
                if let Some(text) = clipboard::copy_selection_safely() {
                    data.text = Some(text);
                    data.rect = None;
                }
            }
            data.text = data.text.as_deref().and_then(|t| job.cfg.accept_text(t));
            let outcome = Outcome {
                seq: job.seq,
                data,
                elapsed_ms: t0.elapsed().as_millis() as u64,
            };
            if let Ok(mut slot) = RESULT.lock() {
                *slot = Some(outcome);
            }
            if main_raw != 0 {
                let hwnd = HWND(main_raw as *mut core::ffi::c_void);
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_SEL_RESULT, WPARAM(job.seq as usize), LPARAM(0));
                }
            }
            break 'attempts;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(seq: u64) -> Outcome {
        Outcome {
            seq,
            data: DetectData::none((0, 0), true),
            elapsed_ms: 0,
        }
    }

    #[test]
    fn result_slot_only_matches_its_seq() {
        *RESULT.lock().unwrap() = Some(outcome(2));
        assert!(take_result_for(1).is_none(), "旧消息不能取走新结果");
        assert_eq!(take_result_for(2).map(|o| o.seq), Some(2));
        assert!(take_result_for(2).is_none());
    }
}
