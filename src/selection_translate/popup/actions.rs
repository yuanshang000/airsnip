// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗按钮动作与菜单动作（ADR 0074）：固定、复制、朗读、设置、切换语言 / 引擎；
//! 翻译请求本体在 request 子模块。

use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetTimer};

use crate::overlay::geometry::SelRect;
use crate::settings::Config;

use super::menu::{self, MenuAction};
use super::request::start_translation;
use super::state::{Action, PopupState};
use super::{close, refresh, state::with_state, tts};

fn screen_rect_for(action: Action) -> Option<(SelRect, u32, crate::selection_translate::positioning::RectPx)> {
    with_state(|st| {
        if !st.visible {
            return None;
        }
        let (wx, wy, _, _) = st.win_rect;
        if let Some((_, r)) = st.geom.fixed_buttons.iter().find(|(a, _)| *a == action) {
            return Some((
                SelRect {
                    x: wx + r.x,
                    y: wy + r.y,
                    w: r.w,
                    h: r.h,
                },
                st.dpi,
                st.work,
            ));
        }
        let offset = st.scroll.round() as i32;
        st.geom
            .content_buttons
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, r)| {
                (
                    SelRect {
                        x: wx + st.geom.viewport.x + r.x,
                        y: wy + st.geom.viewport.y + r.y - offset,
                        w: r.w,
                        h: r.h,
                    },
                    st.dpi,
                    st.work,
                )
            })
    })
    .flatten()
}

fn open_settings() {
    let main = with_state(|st| st.main_hwnd).unwrap_or(0);
    if main != 0 {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(main as *mut core::ffi::c_void)),
                crate::app::WM_OPEN_SETTINGS,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// 记录复制成功并启动提示定时器；到期由弹窗 `WM_TIMER` 清除并重绘。
pub(super) fn set_copied(action: Action) {
    let hwnd = with_state(|st| {
        st.copied = Some((action, Instant::now()));
        st.hwnd
    })
    .unwrap_or(0);
    if hwnd != 0 {
        unsafe {
            let _ = SetTimer(
                Some(HWND(hwnd as *mut core::ffi::c_void)),
                super::TIMER_COPIED,
                super::COPIED_HINT_MS,
                None,
            );
        }
    }
}

/// 弹窗内按钮点击。
pub(super) fn perform(action: Action) {
    match action {
        Action::Pin => {
            with_state(|st| st.pinned = !st.pinned);
            refresh();
        }
        Action::More => {
            if menu::visible() {
                menu::close();
                return;
            }
            if let Some((anchor, dpi, work)) = screen_rect_for(Action::More) {
                let provider = Config::load().ocr.translation.provider;
                if let Some(inst) = window_instance() {
                    menu::open_more(inst, anchor, dpi, work, provider);
                }
            }
        }
        Action::TargetLang => {
            if menu::visible() {
                menu::close();
                return;
            }
            if let Some((anchor, dpi, work)) = screen_rect_for(Action::TargetLang) {
                let code = with_state(|st| {
                    st.translation
                        .snapshot()
                        .map(|s| s.settings.target_language.clone())
                        .unwrap_or_else(|| Config::load().ocr.translation.target_language.clone())
                })
                .unwrap_or_default();
                if let Some(inst) = window_instance() {
                    menu::open_lang(inst, anchor, dpi, work, &code);
                }
            }
        }
        Action::CopySource => {
            let text = with_state(|st| st.source.clone());
            if let Some(t) = text
                && crate::output::copy_text_to_clipboard(&t).is_ok()
            {
                set_copied(Action::CopySource);
                refresh();
            }
        }
        Action::CopyTrans => {
            let text = with_state(|st| st.done_text().map(str::to_string));
            if let Some(Some(t)) = text
                && crate::output::copy_text_to_clipboard(&t).is_ok()
            {
                set_copied(Action::CopyTrans);
                refresh();
            }
        }
        Action::SpeakSource => {
            if let Some(t) = with_state(|st| st.source.clone()) {
                tts::speak(&t);
            }
        }
        Action::SpeakTrans => {
            if let Some(Some(t)) = with_state(|st| st.done_text().map(str::to_string)) {
                tts::speak(&t);
            }
        }
        Action::Settings => open_settings(),
    }
}

/// 菜单项 / 弹窗动作携带的 hinstance（复用弹窗窗口自身的模块实例）。
fn window_instance() -> Option<isize> {
    // 模块实例在整个进程内一致；懒加载弹窗窗口已注册的模块句柄即可。
    with_state(|st| st.hwnd).filter(|h| *h != 0)?;
    let h = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None) }.ok()?;
    Some(h.0 as isize)
}

/// 菜单项点击后的业务动作。
pub(super) fn on_menu_action(action: MenuAction) {
    match action {
        MenuAction::Lang(index) => {
            let mut cfg = Config::load();
            let Some(code) = crate::translate::languages::codes_for(cfg.ocr.translation.provider)
                .get(index)
                .copied()
            else {
                return;
            };
            if cfg.ocr.translation.target_language != code {
                cfg.ocr.translation.target_language = code.to_string();
                cfg.save();
            }
            start_translation();
        }
        MenuAction::Retranslate => start_translation(),
        MenuAction::Provider(p) => {
            let mut cfg = Config::load();
            if cfg.ocr.translation.provider != p {
                cfg.ocr.translation.provider = p;
                cfg.save();
            }
            start_translation();
        }
        MenuAction::Settings => open_settings(),
        MenuAction::Close => {
            tts::stop();
            close();
        }
    }
}

/// 关闭时取消在途翻译、停止朗读。
pub(super) fn cancel_for_close(st: &mut PopupState) {
    st.cancel_translation();
    st.hover = None;
    st.pressed = None;
    st.selection.clear();
    tts::stop();
}
