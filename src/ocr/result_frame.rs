// SPDX-License-Identifier: GPL-3.0-only
//! 无边框结果窗口（Frameless）：去掉系统标题栏与非客户区，用 `WM_NCHITTEST` 提供
//! 自绘标题栏拖动与边缘缩放；窗口默认置顶并在展示/完成时正常激活到前台。
//! 见 ADR 0069（结果窗口第二轮 UI）。

use windows::Win32::Foundation::{HWND, LRESULT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ocr::result_state::shared;
use crate::ocr::result_style::{PAD, scaled};

/// 去掉 `WS_CAPTION` / `WS_SYSMENU` / `WS_MAXIMIZEBOX`：系统不再绘制标题栏与关闭按钮，
/// 自绘顶部栏是唯一标题区域；保留 `WS_THICKFRAME` 让系统仍按 `WM_NCHITTEST` 执行缩放。
pub(super) fn window_style() -> WINDOW_STYLE {
    WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX
}

/// 把 `WM_NCHITTEST` 命中结果映射为窗口消息返回值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HitZone {
    Client,
    Caption,
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// 自绘标题栏高度（与 `paint_header` 的 `pad + header_h` 保持一致）。
pub(super) fn titlebar_height(scale: f32) -> i32 {
    scaled(PAD - 2.0, scale).max(10) + scaled(46.0, scale)
}

/// 缩放边框厚度：随界面缩放调整，最小 5px 保证可抓取。
pub(super) fn border_width(scale: f32) -> i32 {
    scaled(7.0, scale).max(5)
}

/// 纯几何命中测试：边缘优先，其次按钮（必须返回 Client 才能收到自绘点击），
/// 标题栏空白处返回 Caption 交给系统拖动，其余返回 Client。
pub(super) fn hit_zone(x: i32, y: i32, w: i32, h: i32, scale: f32, over_button: bool) -> HitZone {
    let bw = border_width(scale).min(w / 3).min(h / 3).max(1);
    let left = x < bw;
    let right = x >= w - bw;
    let top = y < bw;
    let bottom = y >= h - bw;
    match (top, bottom, left, right) {
        (true, _, true, _) => return HitZone::TopLeft,
        (true, _, _, true) => return HitZone::TopRight,
        (_, true, true, _) => return HitZone::BottomLeft,
        (_, true, _, true) => return HitZone::BottomRight,
        (true, _, _, _) => return HitZone::Top,
        (_, true, _, _) => return HitZone::Bottom,
        (_, _, true, _) => return HitZone::Left,
        (_, _, _, true) => return HitZone::Right,
        _ => {}
    }
    if over_button {
        return HitZone::Client;
    }
    if y < titlebar_height(scale) {
        HitZone::Caption
    } else {
        HitZone::Client
    }
}

pub(super) fn hit_zone_result(zone: HitZone) -> LRESULT {
    let value = match zone {
        HitZone::Client => HTCLIENT,
        HitZone::Caption => HTCAPTION,
        HitZone::Left => HTLEFT,
        HitZone::Right => HTRIGHT,
        HitZone::Top => HTTOP,
        HitZone::Bottom => HTBOTTOM,
        HitZone::TopLeft => HTTOPLEFT,
        HitZone::TopRight => HTTOPRIGHT,
        HitZone::BottomLeft => HTBOTTOMLEFT,
        HitZone::BottomRight => HTBOTTOMRIGHT,
    };
    LRESULT(value as isize)
}

/// 正常展示窗口：最小化则还原；按 `state.topmost`（默认 true）设置 TOPMOST 并置于前台。
/// 只在显式展示事件（首次创建、新 OCR/翻译/错误展示、OCR 完成）调用，不轮询、不循环抢焦点。
pub(super) fn present_result_window(window: HWND) {
    let topmost = shared().lock().map(|state| state.topmost).unwrap_or(true);
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        } else if !IsWindowVisible(window).as_bool() {
            let _ = ShowWindow(window, SW_SHOW);
        }
        let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(window, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
        let _ = BringWindowToTop(window);
        if GetForegroundWindow() != window {
            let _ = SetForegroundWindow(window);
        }
    }
}

/// 置顶开关：同步窗口 Z 序与共享状态（用户取消置顶后保留状态，新一次识别/翻译恢复默认置顶）。
pub(super) fn apply_topmost(window: HWND, topmost: bool) {
    let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let _ = unsafe { SetWindowPos(window, Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_has_no_native_caption_or_system_close() {
        let s = window_style();
        assert_ne!(s.0 & WS_POPUP.0, 0);
        assert_ne!(s.0 & WS_THICKFRAME.0, 0, "保留缩放边框");
        assert_eq!(s.0 & WS_CAPTION.0, 0, "不得有原生标题栏");
        assert_eq!(s.0 & WS_SYSMENU.0, 0, "不得有系统关闭按钮");
        assert_eq!(s.0 & WS_MAXIMIZEBOX.0, 0, "不显示系统最大化按钮");
    }

    #[test]
    fn hit_zone_edges_corners_titlebar_and_buttons() {
        let (w, h, s) = (760, 620, 1.0);
        assert_eq!(hit_zone(1, 300, w, h, s, false), HitZone::Left);
        assert_eq!(hit_zone(w - 2, 300, w, h, s, false), HitZone::Right);
        assert_eq!(hit_zone(300, 1, w, h, s, false), HitZone::Top);
        assert_eq!(hit_zone(300, h - 2, w, h, s, false), HitZone::Bottom);
        assert_eq!(hit_zone(1, 1, w, h, s, false), HitZone::TopLeft);
        assert_eq!(hit_zone(w - 2, 1, w, h, s, false), HitZone::TopRight);
        assert_eq!(hit_zone(1, h - 2, w, h, s, false), HitZone::BottomLeft);
        assert_eq!(hit_zone(w - 2, h - 2, w, h, s, false), HitZone::BottomRight);
        assert_eq!(hit_zone(200, 30, w, h, s, false), HitZone::Caption, "标题栏空白可拖动");
        assert_eq!(
            hit_zone(200, 30, w, h, s, true),
            HitZone::Client,
            "按钮区域不能变标题栏"
        );
        assert_eq!(hit_zone(200, 200, w, h, s, false), HitZone::Client, "正文区域正常交互");
        assert_eq!(hit_zone(200, titlebar_height(s) + 1, w, h, s, false), HitZone::Client);
    }

    #[test]
    fn hit_zone_scales_border_with_ui_scale() {
        let (w, h) = (1140, 930);
        assert_eq!(hit_zone(8, 300, w, h, 1.5, false), HitZone::Left);
        assert_eq!(hit_zone(12, 300, w, h, 1.5, false), HitZone::Client);
        assert_eq!(hit_zone(200, 80, w, h, 1.5, false), HitZone::Caption);
        assert_eq!(hit_zone(200, 110, w, h, 1.5, false), HitZone::Client);
    }
}
