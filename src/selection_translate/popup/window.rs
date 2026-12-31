// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮翻译弹窗窗口过程（ADR 0074）：无边框分层小窗、单实例复用；
//! 处理鼠标悬停、按钮点击、译文拖选、滚轮、Ctrl+C 与 Esc。

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use super::state::{Action, with_state};
use super::{TIMER_COPIED, actions, close, hit, menu, refresh};

const CLASS: PCWSTR = w!("airsnip.selection-popup");

fn cursor_xy(lparam: LPARAM) -> (i32, i32) {
    let v = lparam.0 as usize;
    (v as u32 as i16 as i32, (v >> 16) as u32 as i16 as i32)
}

pub(super) fn ensure_window(hinstance: isize) -> Option<isize> {
    if let Some(h) = with_state(|st| st.hwnd).filter(|h| *h != 0) {
        return Some(h);
    }
    let inst = HINSTANCE(hinstance as *mut core::ffi::c_void);
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(popup_proc),
            hInstance: inst,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST,
            CLASS,
            w!("AirSnip.SelectionTranslate"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(inst),
            None,
        )
        .ok()?;
        let raw = hwnd.0 as isize;
        with_state(|st| st.hwnd = raw);
        Some(raw)
    }
}

pub(super) fn destroy() {
    let raw = with_state(|st| st.hwnd).unwrap_or(0);
    if raw != 0 {
        with_state(|st| st.hwnd = 0);
        unsafe {
            let _ = DestroyWindow(HWND(raw as *mut core::ffi::c_void));
        }
    }
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER if wparam.0 == TIMER_COPIED => {
            let changed = with_state(|st| st.copied.take().is_some()).unwrap_or(false);
            if changed {
                refresh();
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            refresh();
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = cursor_xy(lparam);
            let changed = with_state(|st| {
                if !st.visible {
                    return false;
                }
                let hover = hit::hit_button(&st.geom, x, y, st.scroll);
                let mut changed = false;
                if st.hover != hover {
                    st.hover = hover;
                    changed = true;
                }
                if st.selection.dragging
                    && let Some(text) = st.done_text().map(str::to_string)
                    && let Some(idx) = hit::hit_translation_index(&st.geom, &text, st.scale, x, y, st.scroll)
                {
                    let before = st.selection.focus;
                    st.selection.drag_to(idx);
                    changed |= before != st.selection.focus;
                }
                changed
            })
            .unwrap_or(false);
            unsafe {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            if changed {
                refresh();
            }
            LRESULT(0)
        }
        0x02A3 => {
            let changed = with_state(|st| {
                if !st.visible {
                    return false;
                }
                let c = st.hover.is_some() || st.pressed.is_some();
                st.hover = None;
                st.pressed = None;
                c
            })
            .unwrap_or(false);
            if changed {
                refresh();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = cursor_xy(lparam);
            unsafe {
                let _ = SetCapture(hwnd);
            }
            with_state(|st| {
                if !st.visible {
                    return;
                }
                if let Some(action) = hit::hit_button(&st.geom, x, y, st.scroll) {
                    st.pressed = Some(action);
                    st.selection.clear();
                    return;
                }
                st.pressed = None;
                let idx = st
                    .done_text()
                    .and_then(|text| hit::hit_translation_index(&st.geom, text, st.scale, x, y, st.scroll));
                if let Some(idx) = idx {
                    st.selection.begin(idx);
                } else {
                    st.selection.clear();
                }
            });
            refresh();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = cursor_xy(lparam);
            unsafe {
                let _ = ReleaseCapture();
            }
            let action = with_state(|st| {
                if !st.visible {
                    return None;
                }
                st.selection.finish();
                let was = st.pressed.take();
                was.filter(|a| hit::hit_button(&st.geom, x, y, st.scroll) == Some(*a))
            })
            .flatten();
            if let Some(action) = action {
                actions::perform(action);
            } else {
                refresh();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let changed = with_state(|st| {
                if !st.visible || st.max_scroll <= 0.0 {
                    return false;
                }
                let next = (st.scroll - (delta as f32 / 120.0) * 40.0 * st.scale).clamp(0.0, st.max_scroll);
                let c = (next - st.scroll).abs() > 0.01;
                st.scroll = next;
                c
            })
            .unwrap_or(false);
            if changed {
                refresh();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u32;
            if vk == 0x1B {
                if menu::visible() {
                    menu::close();
                } else {
                    close();
                }
                return LRESULT(0);
            }
            let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
            if ctrl && vk == 0x43 {
                let text = with_state(|st| {
                    if !st.visible {
                        return None;
                    }
                    let done = st.done_text()?.to_string();
                    st.selection.selected_text(&done)
                })
                .flatten();
                if let Some(selected) = text
                    && crate::output::copy_text_to_clipboard(&selected).is_ok()
                {
                    actions::set_copied(Action::CopyTrans);
                    refresh();
                }
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            close();
            LRESULT(0)
        }
        WM_DESTROY => {
            with_state(|st| st.hwnd = 0);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
