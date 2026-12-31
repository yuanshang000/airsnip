// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口按钮反馈提示（Toast）：窗口顶部居中短时显示操作结果，定时器到期清除。
//! 覆盖复制 / 全选 / 重识别 / 固定窗口 / 打开设置 / 翻译与取消 / 切换语言与服务等动作。

use std::time::{Duration, Instant};

use tiny_skia::Pixmap;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

use crate::ocr::result_style::{PAD, draw_label, scaled, text_size};
use crate::ocr::window_ui::WindowCtx;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;

pub(super) const TOAST_MS: u32 = 1600;
pub(super) const TIMER_TOAST: usize = 0x7F01;
pub(super) const TOAST_FONT_DIP: f32 = 15.0;

pub(super) struct Toast {
    pub(super) text: String,
    pub(super) at: Instant,
}

/// 显示一条提示并重置定时器；后续 `WM_TIMER` 到期后清除。
pub(super) fn show(hwnd: HWND, ctx: &mut WindowCtx, text: impl Into<String>) {
    ctx.toast = Some(Toast {
        text: text.into(),
        at: Instant::now(),
    });
    unsafe {
        let _ = SetTimer(Some(hwnd), TIMER_TOAST, TOAST_MS, None);
    }
}

/// 当前仍在有效期内的提示文本。
pub(super) fn current(ctx: &WindowCtx) -> Option<String> {
    ctx.toast
        .as_ref()
        .filter(|toast| toast.at.elapsed() < Duration::from_millis(TOAST_MS as u64))
        .map(|toast| toast.text.clone())
}

/// 定时器到期：清除提示并停表；返回是否确实清掉了提示（需要重绘）。
pub(super) fn clear_on_timer(hwnd: HWND, ctx: &mut WindowCtx) -> bool {
    if ctx.toast.take().is_none() {
        return false;
    }
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_TOAST);
    }
    true
}

/// 绘制顶部居中的提示胶囊（位于标题栏下方、卡片上沿附近，不拦截鼠标）。
pub(super) fn paint(pixmap: &mut Pixmap, text: &str, scale: f32) {
    let (win_w, win_h) = (pixmap.width() as i32, pixmap.height() as i32);
    let pad = scaled(PAD - 2.0, scale).max(10);
    let top = pad + scaled(46.0, scale);
    let size = TOAST_FONT_DIP * scale;
    let (tw, th) = text_size(text, size, true);
    let pad_x = scaled(16.0, scale).max(10);
    let h = scaled(32.0, scale).max(24);
    let w = (tw.ceil() as i32 + pad_x * 2).min((win_w - pad * 2).max(1));
    let x = ((win_w - w) / 2).max(pad);
    let y = (top + scaled(8.0, scale)).min((win_h - h - pad).max(0));
    let rect = SelRect { x, y, w, h };
    rounded_rect(
        pixmap,
        rect,
        h as f32 / 2.0,
        [24, 28, 38, 238],
        Some([255, 255, 255, 40]),
    );
    draw_label(
        pixmap,
        rect.x as f32 + (rect.w as f32 - tw) / 2.0,
        rect.y as f32 + (rect.h as f32 - th) / 2.0,
        text,
        size,
        true,
        [255, 255, 255, 255],
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_font_meets_minimum() {
        assert!(TOAST_FONT_DIP >= 15.0, "提示正文不得小于 15px");
        assert!(TOAST_MS >= 1200, "提示停留时间足够可读");
    }

    #[test]
    fn toast_paints_visible_pill_inside_window() {
        let (w, h) = (760, 620);
        let mut pixmap = Pixmap::new(w as u32, h as u32).unwrap();
        pixmap.fill(tiny_skia::Color::from_rgba8(243, 245, 250, 255));
        let before = pixmap.data().to_vec();
        paint(&mut pixmap, "已复制译文", 1.0);
        assert_ne!(before, pixmap.data(), "提示应实际绘制到窗口上");
    }
}
