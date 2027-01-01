// SPDX-License-Identifier: GPL-3.0-only
//! 宿主生命周期（ADR 0080）：宿主窗口 / 状态窗 / 结果窗创建与线程退出时的完整释放。
//! 退出时取消并回收识别工作线程（含麦克风与 WebSocket），不保留任何子进程或残留线程。

use std::sync::mpsc::{Receiver, sync_channel};

use windows::Win32::Foundation::{HINSTANCE, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::super::diag;
use super::super::result::ResultWindow;
use super::super::session::SessionData;
use super::super::session::worker::{SessionWorker, WorkerEvent};
use super::super::state::Machine;
use super::super::status::StatusWindow;
use super::super::{Cmd, SpeechSettings};
use super::{HOST_CLASS, Host, hook};

pub(super) fn new(
    rx: Receiver<Cmd>,
    hinstance: HINSTANCE,
    cfg: SpeechSettings,
    key: u32,
    mods: u32,
    translate_key: u32,
    translate_mods: u32,
) -> Option<Host> {
    let (hwnd, status, result) = unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(hook::host_proc),
            hInstance: hinstance,
            lpszClassName: HOST_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let mut pt = POINT::default();
        let work = if GetCursorPos(&mut pt).is_ok() {
            crate::app::work_area_at(pt.x, pt.y)
        } else {
            crate::app::work_area_at(0, 0)
        };
        // 宿主窗口仅用于接收热键钩子/工作线程消息，从不显示。
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            HOST_CLASS,
            w!(""),
            WS_POPUP,
            work.right - 16,
            work.bottom - 16,
            16,
            16,
            None,
            None,
            Some(hinstance),
            None,
        )
        .ok()?;
        (hwnd, StatusWindow::create(hinstance), ResultWindow::create(hinstance))
    };
    let hook = hook::install(hwnd, hinstance, key, translate_key, translate_mods);
    if hook.is_none() {
        diag::log("hook", "install_failed");
    }
    let (events_tx, events_rx) = sync_channel::<WorkerEvent>(64);
    Some(Host {
        hwnd,
        rx,
        events_rx,
        events_tx,
        worker: None,
        retired: Vec::new(),
        machine: Machine::new(),
        session_cfg: cfg.clone(),
        cfg,
        hotkey_key: key,
        hotkey_mods: mods,
        translate_key,
        translate_mods,
        active_translate: false,
        translation_gen: 0,
        translation_token: None,
        translation_provider: crate::settings::ProviderKind::default(),
        session: SessionData::new(),
        error_for_session: None,
        discard_current: false,
        target: None,
        status,
        result,
        hook,
        watchdog_since: None,
        deadline_at: None,
        shutting_down: false,
    })
}

/// 取消并等待一个工作线程；边等边清空事件通道，避免发送端阻塞在已满队列上。
fn cancel_and_join(host: &Host, worker: &mut SessionWorker) {
    worker.cancel();
    while !worker.is_finished() {
        while host.events_rx.try_recv().is_ok() {}
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    worker.join();
}

pub(super) fn shutdown(host: &mut Host) {
    if let Some(token) = host.translation_token.take() {
        token.cancel();
    }
    host.translation_gen = 0;
    host.shutting_down = true;
    hook::uninstall(host.hwnd, host.hook.take());
    host.deadline_at = None;
    unsafe {
        let _ = KillTimer(Some(host.hwnd), 0x5A02);
    }
    if let Some(s) = &host.status {
        s.hide();
    }
    if let Some(mut w) = host.worker.take() {
        cancel_and_join(host, &mut w);
    }
    for mut w in std::mem::take(&mut host.retired) {
        cancel_and_join(host, &mut w);
    }
    host.machine.disable();
    diag::log("state", "disabled");
    host.status = None;
    host.result = None;
    if !host.hwnd.0.is_null() {
        unsafe {
            let _ = DestroyWindow(host.hwnd);
        }
    }
}
