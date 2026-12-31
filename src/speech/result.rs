// SPDX-License-Identifier: GPL-3.0-only
//! 无输入焦点时的原生语音结果悬浮窗（ADR 0072）：自绘圆角卡片（tiny-skia + DirectWrite），
//! 显示最终文本，提供「复制」「关闭」，可拖动，不引入浏览器/系统对话框；不抢焦点地展示
//! （`SW_SHOWNOACTIVATE`），仅用户点击按钮或拖动时才与本窗口交互。

mod view;

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBITMAP, HDC};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::overlay::geometry::SelRect;

use super::layered;
use view::{anchor, layout, repaint, repaint_at};

const CLASS: PCWSTR = w!("airsnip.speech.result");
pub(super) const BG: [u8; 4] = [32, 32, 32, 246];
pub(super) const BORDER: [u8; 4] = [255, 255, 255, 55];
pub(super) const FG: [u8; 4] = [255, 255, 255, 255];
pub(super) const FG_DIM: [u8; 4] = [220, 220, 220, 200];
pub(super) const ACCENT: [u8; 4] = [26, 115, 232, 255];
pub(super) const BTN_BG: [u8; 4] = [64, 64, 64, 255];
pub(super) const HOVER: [u8; 4] = [88, 88, 88, 255];
pub(super) const MAX_BODY_H: f32 = 240.0;

struct Inner {
    pub(super) hwnd: HWND,
    pub(super) mem_dc: HDC,
    pub(super) bmp: HBITMAP,
    pub(super) bits: *mut u8,
    pub(super) buf_w: i32,
    pub(super) buf_h: i32,
    pub(super) alloc_w: i32,
    pub(super) alloc_h: i32,
    pub(super) scale: f32,
    pub(super) text: String,
    pub(super) copied: bool,
    pub(super) copy_btn: SelRect,
    pub(super) close_btn: SelRect,
    pub(super) hover: u8,
    pub(super) drag: Option<(POINT, i32, i32)>,
}

/// 结果悬浮窗（语音线程持有，内部状态固定堆地址供窗口过程访问）。
pub struct ResultWindow {
    inner: Box<Inner>,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if ptr == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let inner = unsafe { &mut *(ptr as *mut Inner) };
    match msg {
        WM_LBUTTONDOWN => {
            let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            if in_rect(inner.close_btn, x, y) {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
            } else if in_rect(inner.copy_btn, x, y) {
                let _ = crate::output::copy_text_to_clipboard(&inner.text);
                inner.copied = true;
                repaint(inner);
            } else {
                let mut pt = POINT::default();
                let mut rc = RECT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = GetWindowRect(hwnd, &mut rc);
                }
                inner.drag = Some((pt, rc.left, rc.top));
                unsafe {
                    SetCapture(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
            if let Some((start, wx, wy)) = inner.drag {
                let mut pt = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        wx + (pt.x - start.x),
                        wy + (pt.y - start.y),
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            } else {
                let h = if in_rect(inner.copy_btn, x, y) {
                    1
                } else if in_rect(inner.close_btn, x, y) {
                    2
                } else {
                    0
                };
                if h != inner.hover {
                    inner.hover = h;
                    repaint(inner);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if inner.drag.take().is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
            }
            LRESULT(0)
        }
        WM_DESTROY | WM_PAINT => LRESULT(0),
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn in_rect(r: SelRect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

impl ResultWindow {
    pub fn create(hinstance: HINSTANCE) -> Option<Self> {
        let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: hinstance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                Some(hinstance),
                None,
            )
            .ok()?;
            let inner = Box::new(Inner {
                hwnd,
                mem_dc: HDC::default(),
                bmp: HBITMAP::default(),
                bits: std::ptr::null_mut(),
                buf_w: 0,
                buf_h: 0,
                alloc_w: 0,
                alloc_h: 0,
                scale,
                text: String::new(),
                copied: false,
                copy_btn: SelRect { x: 0, y: 0, w: 0, h: 0 },
                close_btn: SelRect { x: 0, y: 0, w: 0, h: 0 },
                hover: 0,
                drag: None,
            });
            let mut me = Self { inner };
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, me.inner.as_mut() as *mut Inner as isize);
            let _ = ShowWindow(hwnd, SW_HIDE);
            Some(me)
        }
    }

    /// 显示结果文本（无焦点回退或关闭自动提交时）。
    pub fn show(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.inner.text = text.to_string();
        self.inner.copied = false;
        self.inner.hover = 0;
        layout(&mut self.inner);
        let (w, h) = (self.inner.buf_w, self.inner.buf_h);
        let (x, y) = anchor(w, h, self.inner.scale);
        repaint_at(&mut self.inner, x, y);
        unsafe {
            let _ = ShowWindow(self.inner.hwnd, SW_SHOWNOACTIVATE);
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.inner.hwnd, SW_HIDE);
        }
    }
}

impl Drop for ResultWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.inner.hwnd);
        }
        layered::free_dib(self.inner.bmp, self.inner.mem_dc);
    }
}
