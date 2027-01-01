// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-008：只在会话内监视取消及绝对截止时间，关闭 WinHTTP 句柄以中断阻塞 IO。

use crate::speech::asr::AsrError;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU8, Ordering},
};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Networking::WinHttp::WinHttpCloseHandle;

#[derive(Default)]
struct State {
    handles: Vec<usize>,
    aborted: bool,
    deadline: Option<Instant>,
    send_deadline: Option<Instant>,
    stop_interrupts: bool,
}

pub struct Interrupt {
    state: Arc<Mutex<State>>,
    done: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

pub struct Handle {
    raw: usize,
    state: Arc<Mutex<State>>,
}

pub struct SendWatch(Arc<Mutex<State>>);
pub struct SendLimit(Arc<Mutex<State>>);

impl SendWatch {
    pub fn limit(&self) -> Result<SendLimit, AsrError> {
        let mut state = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        if state.aborted {
            return Err(AsrError::new("aborted", "request interrupted"));
        }
        state.send_deadline = Some(Instant::now() + Duration::from_secs(5));
        Ok(SendLimit(self.0.clone()))
    }
}

impl Drop for SendLimit {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|poison| poison.into_inner()).send_deadline = None;
    }
}

impl Handle {
    pub fn raw(&self) -> *mut core::ffi::c_void {
        self.raw as *mut _
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some(index) = state.handles.iter().position(|raw| *raw == self.raw) {
            state.handles.swap_remove(index);
            unsafe {
                let _ = WinHttpCloseHandle(self.raw());
            }
        }
    }
}

impl Interrupt {
    pub fn new(control: Arc<AtomicU8>, timeout: Duration) -> Result<Self, AsrError> {
        let state = Arc::new(Mutex::new(State {
            deadline: Some(Instant::now() + timeout),
            stop_interrupts: true,
            ..Default::default()
        }));
        let done = Arc::new(AtomicBool::new(false));
        let watch_state = state.clone();
        let watch_done = done.clone();
        let join = std::thread::Builder::new()
            .name("airsnip-asr-cancel".into())
            .spawn(move || {
                while !watch_done.load(Ordering::Acquire) {
                    let mut state = watch_state.lock().unwrap_or_else(|poison| poison.into_inner());
                    let command = control.load(Ordering::Acquire);
                    if command >= 2
                        || (state.stop_interrupts && command != 0)
                        || state.deadline.is_some_and(|deadline| Instant::now() >= deadline)
                        || state.send_deadline.is_some_and(|deadline| Instant::now() >= deadline)
                    {
                        abort(&mut state);
                        return;
                    }
                    drop(state);
                    std::thread::park_timeout(Duration::from_millis(20));
                }
            })
            .map_err(|_| AsrError::new("start_failed", "cancel monitor unavailable"))?;
        Ok(Self {
            state,
            done,
            join: Some(join),
        })
    }

    pub fn track(&self, raw: *mut core::ffi::c_void) -> Result<Handle, AsrError> {
        if raw.is_null() {
            return Err(AsrError::network("WinHTTP handle unavailable"));
        }
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        if state.aborted {
            unsafe {
                let _ = WinHttpCloseHandle(raw);
            }
            return Err(AsrError::new("aborted", "request interrupted"));
        }
        state.handles.push(raw as usize);
        Ok(Handle {
            raw: raw as usize,
            state: self.state.clone(),
        })
    }

    pub fn phase(&self, timeout: Option<Duration>, stop_interrupts: bool) -> Result<(), AsrError> {
        let mut state = self.state.lock().unwrap_or_else(|poison| poison.into_inner());
        if state.aborted {
            return Err(AsrError::new("aborted", "request interrupted"));
        }
        state.deadline = timeout.map(|timeout| Instant::now() + timeout);
        state.stop_interrupts = stop_interrupts;
        Ok(())
    }

    pub fn close(&self) {
        abort(&mut self.state.lock().unwrap_or_else(|poison| poison.into_inner()));
    }

    pub fn send_watch(&self) -> SendWatch {
        SendWatch(self.state.clone())
    }
}

fn abort(state: &mut State) {
    state.aborted = true;
    for raw in state.handles.drain(..).rev() {
        unsafe {
            let _ = WinHttpCloseHandle(raw as *mut core::ffi::c_void);
        }
    }
}

impl Drop for Interrupt {
    fn drop(&mut self) {
        self.close();
        self.done.store(true, Ordering::Release);
        if let Some(join) = self.join.take() {
            join.thread().unpark();
            let _ = join.join();
        }
    }
}
