// SPDX-License-Identifier: GPL-3.0-only
//! 宿主生命周期（ADR 0072）：宿主窗口/状态窗/结果窗创建与线程退出时的完整释放。

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Receiver;

use windows::Win32::Foundation::{HINSTANCE, HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use super::super::diag;
use super::super::ipc::SessionLog;
use super::super::result::ResultWindow;
use super::super::state::Machine;
use super::super::status::StatusWindow;
use super::super::webview::EventQueue;
use super::super::{Cmd, SpeechSettings};
use super::{HOST_CLASS, Host, hook};

pub(super) fn new(
    rx: Receiver<Cmd>,
    main_hwnd: HWND,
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
        // 宿主窗口创建后从不调用 ShowWindow（保持隐藏）；控制器保持可见标志
        // （Phase 0 实测：隐藏宿主 + 可见控制器时识别正常，控制器不可见时 start 会静默失败）。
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
    let queue: EventQueue = Rc::new(RefCell::new(Vec::new()));
    let hook = hook::install(hwnd, hinstance, key, translate_key, translate_mods);
    if hook.is_none() {
        diag::log("hook", "install_failed");
    }
    Some(Host {
        hwnd,
        main_hwnd,
        rx,
        queue,
        webview: None,
        machine: Machine::new(),
        cfg,
        hotkey_key: key,
        hotkey_mods: mods,
        translate_key,
        translate_mods,
        active_translate: false,
        translation_gen: 0,
        session: SessionLog::new(),
        error_for_session: None,
        discard_current: false,
        target: None,
        status,
        result,
        hook,
        stage_since: None,
        watchdog_since: None,
        deadline_at: None,
        recovery_at: None,
        recovery_count: 0,
        shutting_down: false,
    })
}

pub(super) fn shutdown(host: &mut Host) {
    host.shutting_down = true;
    hook::uninstall(host.hwnd, host.hook.take());
    host.deadline_at = None;
    unsafe {
        let _ = KillTimer(Some(host.hwnd), 0x5A02);
    }
    if let Some(s) = &host.status {
        s.hide();
    }
    if let Some(wv) = host.webview.take() {
        let pids = super::super::process::pids(wv.env());
        let _ = wv.set_visible(false);
        wv.close();
        let gone = super::super::process::ensure_gone(&pids, 2000);
        diag::log("release", &format!("pids={} gone={gone}", pids.len()));
    }
    super::super::process::log_snapshot("after_release", None);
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
