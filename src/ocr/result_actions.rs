// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口按钮动作分发（ADR 0069 / OCR-06/07、TR-01/13）与点击反馈提示。

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, GetClientRect, SW_MINIMIZE, ShowWindow};

use crate::i18n::OverlayKey;
use crate::ocr::result_frame::apply_topmost;
use crate::ocr::result_lang_menu;
use crate::ocr::result_layout::window_size;
use crate::ocr::result_provider_menu::{self, ProviderMenuView};
use crate::ocr::result_render::{OverlayView, paint_unified};
use crate::ocr::result_select;
use crate::ocr::result_state::shared;
use crate::ocr::result_toast;
use crate::ocr::result_translate;
use crate::ocr::result_unified_model::build_unified_model;
use crate::ocr::result_window::{cleanup_all, open_settings, reposition_if_needed, retry_ocr};
use crate::ocr::result_window_ctx::{ctx_from, scale_for};
use crate::ocr::window_ui::{SelectTarget, WindowAction, palette, present_window};

pub(super) fn handle_action(window: HWND, action: WindowAction) {
    match action {
        WindowAction::Translate => {
            if result_translate::start_translation() {
                toast(window, OverlayKey::OcrTranslating.text());
            }
        }
        WindowAction::Retranslate => {
            if result_translate::retry_translation() {
                toast(window, OverlayKey::OcrTranslating.text());
            }
        }
        WindowAction::RecognizeAgain => {
            if retry_ocr() {
                toast(window, OverlayKey::OcrToastRecognizing.text());
            }
        }
        WindowAction::Settings => {
            open_settings();
            toast(window, OverlayKey::OcrToastSettingsOpened.text());
        }
        WindowAction::Copy => copy_ocr_text(window),
        WindowAction::CopyTranslation => copy_translation(window),
        WindowAction::SelectAll => {
            let selected = match (unsafe { ctx_from(window) }, build_unified_model()) {
                (Some(ctx), Some(model)) => {
                    result_select::select_all(ctx, &model);
                    true
                }
                _ => false,
            };
            if selected {
                toast(window, OverlayKey::OcrToastSelectAll.text());
            }
        }
        WindowAction::GoogleVerifyOpen => open_google_verify(window),
        WindowAction::GoogleVerifyRetry => retry_after_google_verify(window),
        WindowAction::Pin => toggle_topmost(window),
        WindowAction::TargetLang => toggle_target_language(window),
        WindowAction::Provider => toggle_provider_menu(window),
        WindowAction::TabOcr => set_tab(window, 0),
        WindowAction::TabTrans => set_tab(window, 1),
        WindowAction::Cancel => {
            result_translate::cancel_translation();
            toast(window, OverlayKey::OcrCancelled.text());
        }
        WindowAction::Minimize => {
            let _ = unsafe { ShowWindow(window, SW_MINIMIZE) };
        }
        WindowAction::Close => {
            cleanup_all();
            let _ = unsafe { DestroyWindow(window) };
        }
    }
}

/// Google 人工验证（ADR 0079）：用系统默认浏览器打开 Google 的 `/sorry` 验证页。
/// 只在用户点击时打开一次，不自动重复打开；地址来自内存记录，缺失时回落官方入口。
fn open_google_verify(window: HWND) {
    let url = crate::translate::google_verify::verification_url();
    let opened = crate::app::open::url_checked(&url);
    crate::translate::google_verify::log_browser_opened(opened);
    let key = if opened {
        OverlayKey::OcrToastBrowserOpened
    } else {
        OverlayKey::OcrToastBrowserFailed
    };
    toast(window, key.text());
}

/// 用户确认已完成浏览器验证：只重试一次原翻译请求，成功与否以真实响应为准。
fn retry_after_google_verify(window: HWND) {
    crate::translate::google_verify::mark_retry();
    if result_translate::retry_translation() {
        toast(window, OverlayKey::OcrTranslating.text());
    } else {
        crate::translate::google_verify::abort_retry();
    }
}

/// 显示操作反馈并立即重绘；同一时间只保留最新一条提示。
fn toast(window: HWND, text: impl Into<String>) {
    if let Some(ctx) = unsafe { ctx_from(window) } {
        result_toast::show(window, ctx, text);
    }
    refresh_ocr(window);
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
        result_provider_menu::close_menu(&mut ctx.provider_menu);
        let code = build_unified_model()
            .map(|model| model.target_language_code)
            .unwrap_or_else(|| crate::settings::Config::load().ocr.translation.target_language);
        result_lang_menu::open_menu(&mut ctx.lang_menu, &code);
    }
    refresh_ocr(window);
}

/// 服务类型下拉：打开 / 收起；选中项由 `result_provider_menu::on_mouse_down` 写回配置并重译。
fn toggle_provider_menu(window: HWND) {
    let Some(ctx) = (unsafe { ctx_from(window) }) else {
        return;
    };
    if ctx.provider_menu.open {
        result_provider_menu::close_menu(&mut ctx.provider_menu);
    } else {
        ctx.editing = false;
        result_lang_menu::close_menu(&mut ctx.lang_menu);
        result_provider_menu::open_menu(&mut ctx.provider_menu);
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
    let key = if top {
        OverlayKey::OcrToastPinned
    } else {
        OverlayKey::OcrToastUnpinned
    };
    toast(window, key.text());
}

fn copy_ocr_text(window: HWND) {
    let copied = match (unsafe { ctx_from(window) }, build_unified_model()) {
        (Some(ctx), Some(model)) => {
            result_select::copy_text(ctx, &model).map(|text| crate::output::copy_text_to_clipboard(&text).is_ok())
        }
        _ => None,
    };
    let key = match copied {
        Some(true) => OverlayKey::OcrToastSourceCopied,
        _ => OverlayKey::OcrToastCopyFailed,
    };
    toast(window, key.text());
}

fn copy_translation(window: HWND) {
    let selected = match (unsafe { ctx_from(window) }, build_unified_model()) {
        (Some(ctx), Some(model)) => result_select::copy_translation_selection(ctx, &model),
        _ => None,
    };
    let result = match selected {
        Some(text) => Some(crate::output::copy_text_to_clipboard(&text).is_ok()),
        None => result_translate::copy_translation_text(),
    };
    let key = match result {
        Some(true) => OverlayKey::OcrToastTranslationCopied,
        _ => OverlayKey::OcrToastCopyFailed,
    };
    toast(window, key.text());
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
    let selection = ctx
        .selection
        .range()
        .filter(|_| ctx.selection_target == SelectTarget::Ocr);
    let trans_selection = ctx
        .selection
        .range()
        .filter(|_| ctx.selection_target == SelectTarget::Trans);
    let caret = ctx.selection.caret();
    let editing = ctx.editing;
    let active_tab = ctx.active_tab;
    let overlay = OverlayView {
        lang_menu: result_lang_menu::LangMenuView {
            open: ctx.lang_menu.open,
            scroll: ctx.lang_menu.scroll,
            hover: ctx.lang_menu.hover,
        },
        provider_menu: ProviderMenuView {
            open: ctx.provider_menu.open,
            hover: ctx.provider_menu.hover,
        },
        toast: result_toast::current(ctx),
        trans_selection,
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
            overlay,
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
