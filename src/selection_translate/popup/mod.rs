// SPDX-License-Identifier: GPL-3.0-only
//! 划词翻译悬浮小窗（ADR 0074）：单个复用透明分层窗口，默认未固定、默认置顶；
//! 紧凑卡片自动高度、点击外部自动关闭（固定后保持）、Esc 关闭、新划词替换旧弹窗。

mod actions;
mod hit;
mod icons;
mod layered;
mod layout;
mod menu;
mod menu_draw;
mod place;
mod render;
mod render_content;
mod request;
pub(super) mod state;
mod tts;
mod view;
mod window;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, KillTimer, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SetWindowPos, ShowWindow,
};

use crate::selection_translate::positioning::RectPx;
use crate::settings::SelectionTranslateSettings;

use state::{Geom, with_state};
use view::PopupView;

/// 复制成功提示的显示时长与定时器（提示到期后重绘清除）。
pub(super) const COPIED_HINT_MS: u32 = 1500;
pub(super) const TIMER_COPIED: usize = 0x7D01;

/// 初始化（主线程一次）。
pub(super) fn init(main_hwnd: isize) {
    state::init_state(main_hwnd);
}

/// 打开 / 替换弹窗并立即发起翻译（复用同一窗口实例）。
#[allow(clippy::too_many_arguments)]
pub(super) fn open(
    hinstance: isize,
    main_hwnd: isize,
    text: String,
    selection_rect: Option<RectPx>,
    point: (i32, i32),
    cfg: &SelectionTranslateSettings,
) {
    menu::close();
    tts::stop();
    let Some(hwnd) = window::ensure_window(hinstance) else {
        return;
    };
    unsafe {
        let _ = KillTimer(Some(HWND(hwnd as *mut core::ffi::c_void)), TIMER_COPIED);
    }
    let anchor = selection_rect
        .map(|(x, y, w, h)| (x.saturating_add(w / 2), y.saturating_add(h / 2)))
        .unwrap_or(point);
    let (work, dpi) = crate::selection_translate::state::monitor_at(anchor.0, anchor.1);
    let full = crate::settings::Config::load();
    with_state(|st| {
        if let Some(token) = st.token.take() {
            token.cancel();
        }
        st.hwnd = hwnd;
        st.main_hwnd = main_hwnd;
        st.visible = true;
        st.source = text;
        st.selection_rect = selection_rect;
        st.point = point;
        st.work = work;
        st.dpi = dpi;
        st.scale = dpi.max(48) as f32 / 96.0;
        st.provider = full.ocr.translation.provider;
        st.target_code = full.ocr.translation.target_language.clone();
        st.dot_rgb = cfg.dot_rgb();
        st.theme = crate::theme::resolve(full.theme);
        st.translation.invalidate();
        st.token = None;
        st.notice = None;
        st.notice_detail = None;
        st.pinned = false;
        st.topmost = cfg.result_always_on_top;
        st.hover = None;
        st.pressed = None;
        st.scroll = 0.0;
        st.max_scroll = 0.0;
        st.selection.clear();
        st.geom = Geom::default();
        st.win_rect = (0, 0, 1, 1);
        st.copied = None;
    });
    request::start_translation();
}

/// 关闭弹窗（隐藏但保留窗口实例，供下次复用）；取消在途翻译与朗读。
pub(super) fn close() {
    menu::close();
    let hwnd = with_state(|st| {
        if st.visible {
            actions::cancel_for_close(st);
            st.visible = false;
        }
        st.hwnd
    })
    .unwrap_or(0);
    if hwnd != 0 {
        unsafe {
            let _ = KillTimer(Some(HWND(hwnd as *mut core::ffi::c_void)), TIMER_COPIED);
            let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_HIDE);
        }
    }
}

pub(super) fn is_visible() -> bool {
    with_state(|st| st.visible).unwrap_or(false)
}

/// 屏幕点是否属于弹窗或它的下拉菜单交互区（用于不误关闭 / 不触发划词）。
pub(super) fn contains_point(x: i32, y: i32) -> bool {
    if menu::contains(x, y) {
        return true;
    }
    popup_rect_contains(x, y)
}

/// 仅弹窗窗口矩形（不含菜单）。
pub(super) fn popup_rect_contains(x: i32, y: i32) -> bool {
    with_state(|st| {
        if !st.visible {
            return false;
        }
        let (wx, wy, ww, wh) = st.win_rect;
        x >= wx && x < wx + ww && y >= wy && y < wy + wh
    })
    .unwrap_or(false)
}

pub(super) fn menu_open() -> bool {
    menu::visible()
}

pub(super) fn is_pinned() -> bool {
    with_state(|st| st.pinned).unwrap_or(false)
}

/// 当前点是否正落在可见菜单窗口上。
pub(super) fn point_on_menu(x: i32, y: i32) -> bool {
    menu::visible_contains(x, y)
}

pub(super) fn close_menu_only() {
    menu::close();
}

/// 菜单项点击后到达的滞后钩子事件是否属于该次内部点击。
pub(super) fn internal_click(x: i32, y: i32) -> bool {
    menu::internal_click_at(x, y)
}

pub(super) fn clear_internal_click() {
    menu::clear_internal_click();
}

/// 后台翻译完成通知（主线程消息）：仅当前代号的完成态生效，迟到结果丢弃。
pub(super) fn on_translation_done() {
    let outcomes = request::drain_outcomes();
    let mut copy: Option<String> = None;
    let auto_copy = crate::settings::Config::load().selection_translate.auto_copy_result;
    with_state(|st| {
        if !st.visible {
            return;
        }
        for (generation, outcome) in outcomes {
            let ok = outcome.is_ok();
            if st.translation.complete(generation, outcome) && ok && auto_copy {
                copy = st.done_text().map(str::to_string);
            }
        }
    });
    if let Some(text) = copy
        && crate::output::copy_text_to_clipboard(&text).is_ok()
    {
        actions::set_copied(state::Action::CopyTrans);
    }
    refresh();
}

/// 重新计算布局 / 位置并重绘（自动高度、翻译完成后重算窗口尺寸）。
pub(super) fn refresh() {
    let prepared = with_state(|st| {
        if !st.visible {
            return None;
        }
        let mut view = PopupView::build(st);
        let layout = layout::compute(&view);
        if st.scroll > layout.max_scroll {
            st.scroll = layout.max_scroll;
        }
        view.scroll = st.scroll;
        let (win_w, win_h) = (layout.win_w, layout.win_h);
        let (x, y) = place::place(st.selection_rect, st.point, win_w, win_h, st.scale, st.work);
        let rect = (x, y, win_w, win_h);
        let changed = st.win_rect != rect;
        st.win_rect = rect;
        st.geom = layout.geom();
        st.max_scroll = layout.max_scroll;
        let hwnd = st.hwnd;
        let topmost = st.topmost;
        Some((view, layout, hwnd, x, y, win_w, win_h, topmost, changed))
    })
    .flatten();
    let Some((view, layout, hwnd, x, y, win_w, win_h, topmost, changed)) = prepared else {
        return;
    };
    if hwnd == 0 || win_w <= 0 || win_h <= 0 {
        return;
    }
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let z = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
    if changed {
        unsafe {
            let _ = SetWindowPos(hwnd, Some(z), x, y, win_w, win_h, SWP_NOACTIVATE);
        }
    }
    let Some(mut pixmap) = tiny_skia::Pixmap::new(win_w as u32, win_h as u32) else {
        return;
    };
    render::paint(&mut pixmap, &view, &layout);
    layered::present(hwnd, x, y, &pixmap);
    unsafe {
        if !windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

/// 应用退出时销毁弹窗与菜单窗口并停止朗读线程。
pub(super) fn shutdown() {
    menu::close_for_shutdown();
    tts::stop();
    close();
    window::destroy();
}
