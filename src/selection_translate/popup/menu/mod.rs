// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗内的下拉菜单（目标语言 / 更多操作，ADR 0074）：独立透明分层小窗、
//! 窗口本身复用；点击内部选项不关闭主弹窗，点击外部由主钩子统一关闭。

use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::selection_translate::positioning::RectPx;
use crate::settings::ProviderKind;
use crate::theme::Palette;

use super::layered;

mod open;
mod proc;

pub(super) use open::{open_lang, open_more};

const CLASS: PCWSTR = w!("airsnip.selection-menu");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuAction {
    Lang(usize),
    Retranslate,
    Provider(ProviderKind),
    Settings,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Lang,
    More,
}

#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub label: String,
    pub action: Option<MenuAction>,
    pub selected: bool,
}

#[derive(Clone)]
pub(super) struct MenuState {
    pub kind: Kind,
    pub entries: Vec<Entry>,
    pub visible: usize,
    pub scroll: usize,
    pub hover: Option<usize>,
    pub pressed: Option<usize>,
    pub scale: f32,
    pub item_h: i32,
    pub pad: i32,
    pub shadow: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub palette: &'static Palette,
}

struct OpenState {
    hwnd: isize,
    visible: bool,
    rect: RectPx,
    state: Option<MenuState>,
}

static MENU: Mutex<Option<OpenState>> = Mutex::new(None);
static INTERNAL_CLICK: Mutex<Option<((i32, i32), Instant)>> = Mutex::new(None);

fn ensure_window(instance: isize) -> Option<HWND> {
    let mut guard = MENU.lock().ok()?;
    let st = guard.get_or_insert_with(|| OpenState {
        hwnd: 0,
        visible: false,
        rect: (0, 0, 1, 1),
        state: None,
    });
    if st.hwnd != 0 {
        return Some(HWND(st.hwnd as *mut core::ffi::c_void));
    }
    let hinst = HINSTANCE(instance as *mut core::ffi::c_void);
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc::menu_proc),
            hInstance: hinst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
            CLASS,
            w!("AirSnip.SelectionMenu"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(hinst),
            None,
        )
        .ok()?;
        st.hwnd = hwnd.0 as isize;
        Some(hwnd)
    }
}

pub(super) fn close() {
    let hwnd = if let Ok(mut guard) = MENU.lock() {
        let Some(st) = guard.as_mut() else {
            return;
        };
        if !st.visible {
            return;
        }
        st.visible = false;
        st.state = None;
        st.hwnd
    } else {
        0
    };
    if hwnd != 0 {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

/// 当前可见菜单窗口矩形是否包含该点（不含刚关闭后的宽限矩形）。
pub(super) fn visible_contains(x: i32, y: i32) -> bool {
    MENU.lock()
        .ok()
        .and_then(|g| {
            g.as_ref().filter(|s| s.visible).map(|s| {
                let r = s.rect;
                x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
            })
        })
        .unwrap_or(false)
}

pub(super) fn visible() -> bool {
    MENU.lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.visible))
        .unwrap_or(false)
}

/// 当前可见菜单窗口矩形是否包含该点。
pub(super) fn contains(x: i32, y: i32) -> bool {
    visible_contains(x, y)
}

pub(super) fn close_for_shutdown() {
    close();
    let hwnd = if let Ok(mut guard) = MENU.lock() {
        guard.take().map(|s| s.hwnd).unwrap_or(0)
    } else {
        0
    };
    if hwnd != 0 {
        unsafe {
            let _ = DestroyWindow(HWND(hwnd as *mut core::ffi::c_void));
        }
    }
}

fn repaint() {
    let snapshot = match MENU.lock() {
        Ok(guard) => guard
            .as_ref()
            .filter(|s| s.visible)
            .map(|s| (s.hwnd, s.rect, s.state.clone())),
        Err(_) => None,
    };
    let Some((hwnd, rect, Some(ms))) = snapshot else {
        return;
    };
    if hwnd == 0 {
        return;
    }
    let Some(mut pix) = tiny_skia::Pixmap::new(ms.win_w.max(1) as u32, ms.win_h.max(1) as u32) else {
        return;
    };
    super::menu_draw::paint(&mut pix, &ms);
    layered::present(HWND(hwnd as *mut core::ffi::c_void), rect.0, rect.1, &pix);
}

/// 菜单项点击的“内部点击”保护：菜单已关闭后，主钩子的异步按下 / 抬起消息才到达时，
/// 据此识别为同一次点击，避免被误判为点击弹窗外部而关闭弹窗或触发新划词。
pub(super) fn internal_click_at(x: i32, y: i32) -> bool {
    INTERNAL_CLICK
        .lock()
        .ok()
        .and_then(|g| *g)
        .is_some_and(|((px_, py_), at)| {
            at.elapsed() < Duration::from_millis(400) && (px_ - x).abs() <= 8 && (py_ - y).abs() <= 8
        })
}

pub(super) fn clear_internal_click() {
    if let Ok(mut g) = INTERNAL_CLICK.lock() {
        *g = None;
    }
}
