// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口按钮动作分发（ADR 0069 / OCR-06/07、TR-01/13）。

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CreatePopupMenu, DestroyMenu, DestroyWindow, GetClientRect, GetCursorPos, MF_BYCOMMAND,
    MF_CHECKED, MF_STRING, PostMessageW, SW_MINIMIZE, SetForegroundWindow, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::PCWSTR;

use crate::i18n::OverlayKey;

use crate::ocr::result_frame::apply_topmost;
use crate::ocr::result_render::{paint_unified, window_size};
use crate::ocr::result_select;
use crate::ocr::result_state::{encode, shared};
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
        WindowAction::TargetLang => choose_target_language(window),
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

const TARGET_LANGS: [(&str, OverlayKey); 4] = [
    ("zh-Hans", OverlayKey::OcrLangZhHans),
    ("zh-Hant", OverlayKey::OcrLangZhHant),
    ("en", OverlayKey::OcrLangEn),
    ("ja", OverlayKey::OcrLangJa),
];

fn matches_language(current: &str, code: &str) -> bool {
    let norm = current.trim().to_ascii_lowercase();
    match code {
        "zh-Hans" => matches!(norm.as_str(), "zh-hans" | "zh-cn" | "zh_cn" | "zh"),
        "zh-Hant" => matches!(norm.as_str(), "zh-hant" | "zh-tw" | "zh_tw"),
        "en" => matches!(norm.as_str(), "en" | "en-us" | "en-gb"),
        "ja" => matches!(norm.as_str(), "ja" | "ja-jp"),
        _ => false,
    }
}

/// 目标语言下拉：原生弹出菜单，选中后只更新语言并触发重新翻译（不重新 OCR）。
fn choose_target_language(window: HWND) {
    let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
        return;
    };
    let current = crate::settings::Config::load()
        .ocr
        .translation
        .target_language
        .to_ascii_lowercase();
    for (index, (code, key)) in TARGET_LANGS.iter().enumerate() {
        let id = index + 1;
        let label = encode(key.text());
        unsafe {
            let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(label.as_ptr()));
            if matches_language(&current, code) {
                CheckMenuItem(menu, id as u32, MF_BYCOMMAND.0 | MF_CHECKED.0);
            }
        }
    }
    let mut point = POINT::default();
    let _ = unsafe { GetCursorPos(&mut point) };
    let _ = unsafe { SetForegroundWindow(window) };
    let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
    let command = unsafe { TrackPopupMenu(menu, flags, point.x, point.y, None, window, None) }.0;
    unsafe {
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
    }
    if command > 0
        && let Some((code, _)) = TARGET_LANGS.get((command - 1) as usize)
    {
        result_translate::set_target_language(code);
    }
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
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_language_options_cover_common_codes() {
        let codes: Vec<&str> = TARGET_LANGS.iter().map(|(code, _)| *code).collect();
        assert_eq!(codes, ["zh-Hans", "zh-Hant", "en", "ja"]);
        assert!(matches_language("zh-cn", "zh-Hans"));
        assert!(matches_language("zh_TW", "zh-Hant"));
        assert!(matches_language("en-US", "en"));
        assert!(matches_language("ja", "ja"));
        assert!(!matches_language("ko", "en"));
        for (_, key) in TARGET_LANGS {
            assert!(!key.text().is_empty());
        }
    }
}
