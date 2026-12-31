// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口按钮动作分发（ADR 0069 / OCR-06/07、TR-01/13）。

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetClientRect, SW_MINIMIZE, ShowWindow};

use crate::ocr::result_frame::apply_topmost;
use crate::ocr::result_lang_menu;
use crate::ocr::result_render::{paint_unified, window_size};
use crate::ocr::result_select;
use crate::ocr::result_state::shared;
use crate::ocr::result_translate;
use crate::ocr::result_unified_model::build_unified_model;
use crate::ocr::result_window::{cleanup_all, open_settings, reposition_if_needed, retry_ocr};
use crate::ocr::result_window_ui::{ctx_from, scale_for};
use crate::ocr::window_ui::{WindowAction, palette, present_window};

pub(super) fn handle_action(window: HWND, action: WindowAction) {
    match action {
        WindowAction::Translate => result_translate::start_translation(),
        WindowAction::Retranslate => result_translate::retry_translation(),
        WindowAction::RecognizeAgain => retry_ocr(),
        WindowAction::Settings => open_settings(),
        WindowAction::Copy => copy_ocr_text(window),
        WindowAction::CopyTranslation => result_translate::copy_translation_text(),
        WindowAction::SelectAll => {
            if let (Some(ctx), Some(model)) = (unsafe { ctx_from(window) }, build_unified_model()) {
                result_select::select_all(ctx, &model);
                refresh_ocr(window);
            }
        }
        WindowAction::Pin => toggle_topmost(window),
        WindowAction::TargetLang => toggle_target_language(window),
        WindowAction::TabOcr => set_tab(window, 0),
        WindowAction::TabTrans => set_tab(window, 1),
        WindowAction::Cancel => result_translate::cancel_translation(),
        WindowAction::Minimize => {
            let _ = unsafe { ShowWindow(window, SW_MINIMIZE) };
        }
        WindowAction::Close => {
            cleanup_all();
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// 目标语言下拉：打开 / 收起窗口内自绘列表（与设置页同款）；选中项由
/// `result_lang_menu::on_mouse_down` 写回配置并触发重译（不重新 OCR）。
fn toggle_target_language(window: HWND) {
    let Some(ctx) = (unsafe { ctx_from(window) }) else {
        return;
    };
    if ctx.lang_menu.open {
        result_lang_menu::close_menu(&mut ctx.lang_menu);
    } else {
        ctx.editing = false;
        let code = build_unified_model()
            .map(|model| model.target_language_code)
            .unwrap_or_else(|| crate::settings::Config::load().ocr.translation.target_language);
        result_lang_menu::open_menu(&mut ctx.lang_menu, &code);
    }
    refresh_ocr(window);
}

fn set_tab(window: HWND, tab: u8) {
    if let Some(ctx) = unsafe { ctx_from(window) } {
        ctx.active_tab = tab;
        refresh_ocr(window);
    }
}

fn toggle_topmost(window: HWND) {
    let top = match shared().lock() {
        Ok(mut state) => {
            state.topmost = !state.topmost;
            state.topmost
        }
        Err(_) => return,
    };
    apply_topmost(window, top);
    refresh_ocr(window);
}

fn copy_ocr_text(window: HWND) {
    let (Some(ctx), Some(model)) = (unsafe { ctx_from(window) }, build_unified_model()) else {
        return;
    };
    if let Some(text) = result_select::copy_text(ctx, &model) {
        let _ = crate::output::copy_text_to_clipboard(&text);
    }
}

pub(super) fn refresh_ocr(window: HWND) {
    let Some(model) = build_unified_model() else {
        return;
    };
    reposition_if_needed(window);
    let Some(ctx) = (unsafe { ctx_from(window) }) else {
        return;
    };
    ctx.scale = scale_for(Some(window));
    result_select::sync_with_model(ctx, &model);
    let selection = ctx.selection.range();
    let caret = ctx.selection.caret();
    let editing = ctx.editing;
    let active_tab = ctx.active_tab;
    let lang_menu = result_lang_menu::LangMenuView {
        open: ctx.lang_menu.open,
        scroll: ctx.lang_menu.scroll,
        hover: ctx.lang_menu.hover,
    };
    let scale = ctx.scale;
    let p = palette();
    let mut rect = RECT::default();
    let (w, h) = if unsafe { GetClientRect(window, &mut rect) }.is_ok() && rect.right > 0 && rect.bottom > 0 {
        (rect.right, rect.bottom)
    } else {
        window_size(scale)
    };
    present_window(window, ctx, w, h, |pixmap, hover, ocr_scroll, trans_scroll| {
        paint_unified(
            pixmap,
            &model,
            scale,
            p,
            hover,
            ocr_scroll,
            trans_scroll,
            selection,
            caret,
            editing,
            active_tab,
            lang_menu,
        )
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn target_language_options_cover_google_languages() {
        use crate::translate::languages::{LANGUAGES, index_of};
        assert_eq!(LANGUAGES.len(), 249);
        assert_eq!(&LANGUAGES[..5], ["zh-CN", "en", "ru", "ko", "ja"]);
        assert_eq!(index_of("zh-Hans"), Some(0));
        assert_eq!(index_of("zh-Hant"), index_of("zh-TW"));
        assert_eq!(index_of("en-US"), Some(1));
        assert_eq!(index_of("ja"), Some(4));
        assert!(!index_of("ko").is_some_and(|i| i == 1));
        assert!(index_of("not-a-language").is_none());
    }
}
