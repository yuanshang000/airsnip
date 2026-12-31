// SPDX-License-Identifier: GPL-3.0-only
//! 语音状态浮窗（ADR 0072）：待机时不显示；开始/聆听/完成/错误时在光标所在显示器
//! 工作区底部居中显示不抢焦点、鼠标穿透的原生分层小窗。无动画、无轮询定时器，
//! 仅成功/提示类消息用一次性定时器自动收起。

use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{HBITMAP, HDC};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

use crate::editor::Point as Pt;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text::{self as dwrite, FontSpec};

use super::layered;

const CLASS: PCWSTR = w!("airsnip.speech.status");
const TIMER_HIDE: usize = 1;
const TIMER_ID: usize = 1;
/// 浮窗底色：与覆盖层提示同一套深色不透明风格。
const BG: [u8; 4] = [32, 32, 32, 242];
const BORDER: [u8; 4] = [255, 255, 255, 42];
const FG: [u8; 4] = [255, 255, 255, 255];
const FG_DIM: [u8; 4] = [220, 220, 220, 210];
const ACCENT: [u8; 4] = [26, 115, 232, 255];
const ERR: [u8; 4] = [224, 82, 72, 255];
const OK: [u8; 4] = [76, 184, 112, 255];

/// 浮窗语义色。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Info,
    Listening,
    Error,
    Success,
}

impl Tone {
    fn dot(self) -> [u8; 4] {
        match self {
            Tone::Info => ACCENT,
            Tone::Listening => ACCENT,
            Tone::Error => ERR,
            Tone::Success => OK,
        }
    }
}

/// 状态浮窗（语音线程持有）。
pub struct StatusWindow {
    hwnd: HWND,
    mem_dc: HDC,
    bmp: HBITMAP,
    bits: *mut u8,
    max_w: i32,
    max_h: i32,
    scale: f32,
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam.0 == TIMER_ID => {
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_HIDE);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

impl StatusWindow {
    pub fn create(hinstance: HINSTANCE) -> Option<Self> {
        let scale = unsafe { GetDpiForSystem() } as f32 / 96.0;
        let max_w = (640.0 * scale) as i32;
        let max_h = (300.0 * scale) as i32;
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: hinstance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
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
            let (mem_dc, bmp, bits) = crate::overlay::surface::create_dib_surface(max_w as u32, max_h as u32).ok()?;
            Some(Self {
                hwnd,
                mem_dc,
                bmp,
                bits,
                max_w,
                max_h,
                scale,
            })
        }
    }

    /// 显示状态：`title` 主行，`detail` 可选（预览或错误详情，自动折行）。
    /// `auto_hide_ms = Some(ms)` 时启动一次性定时器自动隐藏。
    pub fn show(&self, tone: Tone, title: &str, detail: Option<&str>, auto_hide_ms: Option<u32>) {
        let s = self.scale;
        let pad = (14.0 * s).round();
        let dot = (10.0 * s).round();
        let gap = (10.0 * s).round();
        let title_size = 16.0 * s;
        let detail_size = 15.0 * s;
        let max_text_w = (420.0 * s).min(self.max_w as f32 - pad * 2.0 - dot - gap);
        let title_spec = FontSpec::new(title_size);
        let (tw, th) = dwrite::measure_wrapped(title, &title_spec, Some(max_text_w));
        let detail_layout = detail.filter(|d| !d.is_empty()).map(|d| {
            let spec = FontSpec::new(detail_size);
            let (dw, dh) = dwrite::measure_wrapped(d, &spec, Some(max_text_w));
            (d, spec, dw.min(max_text_w), dh)
        });
        let text_w = tw
            .min(max_text_w)
            .max(detail_layout.as_ref().map(|d| d.2).unwrap_or(0.0));
        let title_h = th.max(dot + 4.0 * s);
        let detail_h = detail_layout.as_ref().map(|d| (4.0 * s) + d.3).unwrap_or(0.0);
        let w = (pad * 2.0 + dot + gap + text_w).ceil() as i32;
        let h = (pad * 2.0 + title_h + detail_h).ceil() as i32;
        let (w, h) = (w.clamp(120, self.max_w), h.clamp(40, self.max_h));
        let Some(mut pix) = tiny_skia::Pixmap::new(w as u32, h as u32) else {
            return;
        };
        let card = SelRect { x: 0, y: 0, w, h };
        rounded_rect(&mut pix, card, 10.0 * s, BG, Some(BORDER));
        // 状态圆点
        let dot_rect = SelRect {
            x: pad as i32,
            y: ((h as f32 - title_h) / 2.0 + pad + (title_h - dot) / 2.0).round() as i32,
            w: dot as i32,
            h: dot as i32,
        };
        rounded_rect(&mut pix, dot_rect, dot / 2.0, tone.dot(), None);
        let tx = pad + dot + gap;
        dwrite::draw_wrapped(
            &mut pix,
            Pt::new(tx, pad),
            title,
            &title_spec,
            FG,
            tiny_skia::Transform::identity(),
            Some(max_text_w),
        );
        if let Some((text, spec, _, _)) = detail_layout {
            dwrite::draw_wrapped(
                &mut pix,
                Pt::new(tx, pad + title_h + 4.0 * s),
                text,
                &spec,
                FG_DIM,
                tiny_skia::Transform::identity(),
                Some(max_text_w),
            );
        }
        let (mx, my) = anchor_bottom_center(w, h, 72.0 * s);
        let ok = layered::present(self.hwnd, self.mem_dc, self.bits, self.max_w, &pix, mx, my);
        if ok {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_HIDE);
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                if let Some(ms) = auto_hide_ms {
                    let _ = SetTimer(Some(self.hwnd), TIMER_HIDE, ms.max(300), None);
                }
            }
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_HIDE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for StatusWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        layered::free_dib(self.bmp, self.mem_dc);
    }
}

/// 光标所在显示器工作区底部居中（多屏定位遵循 ADR 0059/0060，不使用 SM_CXSCREEN）。
fn anchor_bottom_center(w: i32, h: i32, margin: f32) -> (i32, i32) {
    let mut pt = POINT::default();
    let work: RECT = unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            crate::app::work_area_at(pt.x, pt.y)
        } else {
            crate::app::work_area_at(0, 0)
        }
    };
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.bottom - h - margin.round() as i32;
    (x.max(work.left), y.max(work.top))
}
