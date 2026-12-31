// SPDX-License-Identifier: GPL-3.0-only
//! 统一结果窗口原文编辑（RES-01）：点击/拖选、插入/删除、Ctrl+A/C/V、光标与选区同步。
//! 编辑只改用户原文，不自动触发翻译；点击「重新翻译」时才把编辑后的文本发给翻译引擎。

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL};

pub(super) use crate::ocr::result_edit::Selection;
use crate::ocr::result_edit::{delete_backward, delete_forward, move_caret, replace_range};
use crate::ocr::result_layout::body_of;
use crate::ocr::result_unified_model::{OcrBody, UnifiedPaintModel};
use crate::ocr::window_ui::WindowCtx;
use crate::render::text::{self as dwrite, FontSpec};

/// 原文版本变化（重新识别 / 新截图）时清空光标与选区；普通输入时保留并同步文本。
pub(super) fn sync_with_model(ctx: &mut WindowCtx, model: &UnifiedPaintModel) {
    if ctx.edit_epoch != model.edit_epoch {
        ctx.edit_epoch = model.edit_epoch;
        ctx.selection.reset();
        ctx.editing = false;
        ctx.ocr_scroll = 0.0;
    }
    match &model.ocr_body {
        OcrBody::Text(text) => ctx.selection.sync_text(text),
        _ => {
            ctx.selection.reset();
            ctx.editing = false;
        }
    }
}

fn current_text(model: &UnifiedPaintModel) -> Option<&str> {
    match &model.ocr_body {
        OcrBody::Text(text) => Some(text.as_str()),
        _ => None,
    }
}

fn hit(ctx: &WindowCtx, text: &str, x: i32, y: i32, require_inside: bool) -> Option<usize> {
    let body = body_of(ctx.ocr_card, ctx.scale);
    if body.w <= 0 || body.h <= 0 {
        return None;
    }
    if require_inside && !(x >= body.x && x < body.x + body.w && y >= body.y && y < body.y + body.h) {
        return None;
    }
    let pad = 4.0 * ctx.scale;
    let wrap = (body.w as f32 - pad * 2.0).max(1.0);
    let size = crate::ocr::result_window_font_sizes().body * ctx.scale;
    Some(dwrite::hit_test_char(
        text,
        &FontSpec::new(size),
        Some(wrap),
        x as f32 - (body.x as f32 + pad),
        y as f32 - (body.y as f32 + pad - ctx.ocr_scroll),
    ))
}

pub(super) fn mouse_down(window: HWND, ctx: &mut WindowCtx, model: &UnifiedPaintModel, lparam: LPARAM) -> bool {
    let Some(text) = current_text(model) else {
        return false;
    };
    let (x, y) = cursor_pos(lparam);
    let Some(index) = hit(ctx, text, x, y, true) else {
        return false;
    };
    ctx.selection.begin(index);
    ctx.editing = true;
    unsafe {
        let _ = SetFocus(Some(window));
        let _ = SetCapture(window);
    }
    true
}

pub(super) fn mouse_move(ctx: &mut WindowCtx, model: &UnifiedPaintModel, lparam: LPARAM) -> bool {
    if !ctx.selection.is_dragging() {
        return false;
    }
    if let Some(text) = current_text(model) {
        let (x, y) = cursor_pos(lparam);
        if let Some(index) = hit(ctx, text, x, y, false) {
            ctx.selection.drag_to(index);
        }
    }
    true
}

pub(super) fn mouse_up(ctx: &mut WindowCtx, model: &UnifiedPaintModel, lparam: LPARAM) -> bool {
    if !ctx.selection.is_dragging() {
        return false;
    }
    if let Some(text) = current_text(model) {
        let (x, y) = cursor_pos(lparam);
        if let Some(index) = hit(ctx, text, x, y, false) {
            ctx.selection.drag_to(index);
        }
    }
    ctx.selection.finish();
    unsafe {
        let _ = ReleaseCapture();
    }
    true
}

pub(super) fn select_all(ctx: &mut WindowCtx, model: &UnifiedPaintModel) {
    if let Some(text) = current_text(model) {
        ctx.selection.select_all(text.chars().count());
        ctx.editing = true;
    }
}

pub(super) fn copy_text(ctx: &WindowCtx, model: &UnifiedPaintModel) -> Option<String> {
    let text = current_text(model)?;
    Some(ctx.selection.selected_text(text).unwrap_or_else(|| text.to_string()))
}

/// 键盘：导航、删除与 Ctrl 组合键；字符输入走 `char_input`（WM_CHAR）。
pub(super) fn key_down(ctx: &mut WindowCtx, model: &UnifiedPaintModel, vk: u32) -> bool {
    let Some(text) = current_text(model) else {
        return false;
    };
    if !ctx.editing {
        return false;
    }
    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
    let shift = unsafe { GetKeyState(windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32) } < 0;
    let len = text.chars().count();
    if ctrl {
        return match vk {
            0x41 => {
                ctx.selection.select_all(len);
                true
            }
            0x43 => {
                if let Some(selected) = copy_text(ctx, model) {
                    let _ = crate::output::copy_text_to_clipboard(&selected);
                }
                true
            }
            0x56 => {
                if let Some(paste) = crate::output::read_text_from_clipboard() {
                    let (start, end) = ctx.selection.range().unwrap_or_else(|| {
                        (
                            ctx.selection.caret().unwrap_or(len),
                            ctx.selection.caret().unwrap_or(len),
                        )
                    });
                    return replace_range(ctx, text, start, end, &paste);
                }
                false
            }
            0x58 => {
                if let Some(selected) = ctx.selection.selected_text(text) {
                    let _ = crate::output::copy_text_to_clipboard(&selected);
                    let (start, end) = ctx.selection.range().unwrap_or((0, 0));
                    return replace_range(ctx, text, start, end, "");
                }
                false
            }
            _ => false,
        };
    }
    let caret = ctx.selection.caret().unwrap_or(len);
    match vk {
        0x25 => move_caret(ctx, len, caret.saturating_sub(1), shift),
        0x27 => move_caret(ctx, len, caret + 1, shift),
        0x24 => move_caret(ctx, len, 0, shift),
        0x23 => move_caret(ctx, len, len, shift),
        0x08 => delete_backward(ctx, text),
        0x2E => delete_forward(ctx, text),
        _ => false,
    }
}

/// WM_CHAR：只接收可打印字符与换行；控制字符（含 Backspace / Ctrl 组合产生的 WM_CHAR）忽略。
pub(super) fn char_input(ctx: &mut WindowCtx, model: &UnifiedPaintModel, ch: char) -> bool {
    if !ctx.editing {
        return false;
    }
    let Some(text) = current_text(model) else {
        return false;
    };
    let insert = match ch {
        '\r' | '\n' => "\n",
        c if c >= ' ' && c != '\u{7f}' => {
            return {
                let len = text.chars().count();
                let (start, end) = ctx.selection.range().unwrap_or_else(|| {
                    (
                        ctx.selection.caret().unwrap_or(len),
                        ctx.selection.caret().unwrap_or(len),
                    )
                });
                replace_range(ctx, text, start, end, &c.to_string())
            };
        }
        _ => return false,
    };
    let len = text.chars().count();
    let (start, end) = ctx.selection.range().unwrap_or_else(|| {
        (
            ctx.selection.caret().unwrap_or(len),
            ctx.selection.caret().unwrap_or(len),
        )
    });
    replace_range(ctx, text, start, end, insert)
}

fn cursor_pos(lparam: LPARAM) -> (i32, i32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::result_state::shared;

    fn model(text: &str) -> UnifiedPaintModel {
        UnifiedPaintModel {
            ocr_body: OcrBody::Text(text.into()),
            edited: false,
            topmost: false,
            ocr_retry: true,
            ocr_settings: false,
            source_present: true,
            translation_enabled: true,
            translate_reason: None,
            trans_body: crate::ocr::result_unified_model::TransPanelBody::Idle,
            cancel_translation: false,
            target_language: "简体中文".into(),
            target_language_code: "zh-CN".into(),
            provider: "Google GTX".into(),
            edit_epoch: 0,
        }
    }

    #[test]
    fn selection_range_is_normalized_and_extracts_text() {
        let mut sel = Selection::new();
        sel.sync_text("Hello\nWorld");
        sel.begin(8);
        sel.drag_to(2);
        sel.finish();
        assert_eq!(sel.range(), Some((2, 8)));
        assert_eq!(sel.selected_text("Hello\nWorld"), Some("llo\nWo".into()));
        assert_eq!(sel.selected_text("ab"), None);
        sel.select_all(11);
        assert_eq!(sel.selected_text("Hello\nWorld"), Some("Hello\nWorld".into()));
    }

    #[test]
    fn edit_helpers_mutate_in_memory_text_and_move_caret() {
        let previous = shared().lock().ok().and_then(|s| s.edited.clone());
        let mut ctx = WindowCtx::new();
        let m = model("Hello");
        ctx.selection.set_caret(5);
        ctx.editing = true;
        assert!(char_input(&mut ctx, &m, '!'));
        assert_eq!(ctx.selection.caret(), Some(6));
        assert_eq!(
            shared().lock().ok().and_then(|s| s.edited.clone()),
            Some("Hello!".into())
        );
        ctx.selection.set_caret(5);
        assert!(delete_backward(&mut ctx, "Hello!"));
        assert_eq!(
            shared().lock().ok().and_then(|s| s.edited.clone()),
            Some("Hell!".into())
        );
        ctx.selection.set_caret(0);
        assert!(delete_forward(&mut ctx, "Hell!"));
        assert_eq!(shared().lock().ok().and_then(|s| s.edited.clone()), Some("ell!".into()));
        if let Ok(mut state) = shared().lock() {
            state.edited = previous;
        }
    }

    #[test]
    fn text_change_keeps_clamped_selection_and_reset_clears() {
        let mut sel = Selection::new();
        sel.sync_text("Hello");
        sel.select_all(5);
        sel.sync_text("Hi");
        assert_eq!(sel.range(), Some((0, 2)));
        sel.reset();
        assert_eq!(sel.range(), None);
    }
}
