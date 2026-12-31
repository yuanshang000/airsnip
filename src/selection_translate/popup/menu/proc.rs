// SPDX-License-Identifier: GPL-3.0-only
//! 菜单窗口过程（ADR 0074）：悬停 / 按下 / 抬起 / 滚轮 / 重绘；
//! 鼠标在菜单内抬起选中条目后关闭菜单并回调业务动作。

use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::{INTERNAL_CLICK, Kind, MENU, MenuAction, close, repaint};

fn hit_index(x: i32, y: i32) -> Option<usize> {
    let guard = MENU.lock().ok()?;
    let ms = guard.as_ref()?.state.as_ref()?;
    if x < ms.shadow || x >= ms.win_w - ms.shadow || y < ms.shadow + ms.pad {
        return None;
    }
    let local = ((y - ms.shadow - ms.pad) / ms.item_h.max(1)) as usize;
    if local >= ms.visible {
        return None;
    }
    let idx = ms.scroll + local;
    ms.entries.get(idx).and_then(|e| e.action.map(|_| idx))
}

fn pointer_down(lparam: LPARAM) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    let idx = hit_index(x, y);
    if let Ok(mut guard) = MENU.lock()
        && let Some(ms) = guard.as_mut().and_then(|s| s.state.as_mut())
    {
        ms.pressed = idx;
    }
}

fn note_internal_click() {
    let mut pt = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
    }
    if let Ok(mut g) = INTERNAL_CLICK.lock() {
        *g = Some(((pt.x, pt.y), Instant::now()));
    }
}

fn pointer_up(lparam: LPARAM) -> Option<MenuAction> {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    let idx = hit_index(x, y);
    let action = if let Ok(mut guard) = MENU.lock() {
        if let Some(ms) = guard.as_mut().and_then(|s| s.state.as_mut()) {
            let was = ms.pressed.take();
            if was.is_some() && was == idx {
                ms.entries.get(idx?).and_then(|e| e.action)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    if action.is_some() {
        note_internal_click();
        close();
    }
    action
}

pub(super) unsafe extern "system" fn menu_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let idx = hit_index(x, y);
            let changed = if let Ok(mut guard) = MENU.lock() {
                if let Some(ms) = guard.as_mut().and_then(|s| s.state.as_mut()) {
                    let c = ms.hover != idx;
                    ms.hover = idx;
                    c
                } else {
                    false
                }
            } else {
                false
            };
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
                repaint();
            }
            LRESULT(0)
        }
        0x02A3 => {
            if let Ok(mut guard) = MENU.lock()
                && let Some(ms) = guard.as_mut().and_then(|s| s.state.as_mut())
            {
                ms.hover = None;
                ms.pressed = None;
            }
            repaint();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            unsafe {
                let _ = SetCapture(hwnd);
            }
            pointer_down(lparam);
            repaint();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            if let Some(action) = pointer_up(lparam) {
                super::super::actions::on_menu_action(action);
                return LRESULT(0);
            }
            repaint();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            let changed = if let Ok(mut guard) = MENU.lock() {
                if let Some(ms) = guard.as_mut().and_then(|s| s.state.as_mut())
                    && ms.kind == Kind::Lang
                {
                    let max_scroll = ms.entries.len().saturating_sub(ms.visible);
                    let next = if delta > 0 {
                        ms.scroll.saturating_sub(1)
                    } else {
                        (ms.scroll + 1).min(max_scroll)
                    };
                    let c = next != ms.scroll;
                    ms.scroll = next;
                    ms.hover = None;
                    c
                } else {
                    false
                }
            } else {
                false
            };
            if changed {
                repaint();
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let _ = unsafe { BeginPaint(hwnd, &mut ps) };
            repaint();
            let _ = unsafe { EndPaint(hwnd, &ps) };
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_DESTROY => {
            if let Ok(mut guard) = MENU.lock()
                && let Some(st) = guard.as_mut()
            {
                st.hwnd = 0;
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
