// SPDX-License-Identifier: GPL-3.0-only
#![allow(dead_code)]
//! 结果窗口的「划词翻译」入口（ADR 0074）：复用现有 OCR/翻译结果窗口显示选中文本并翻译，
//! 不新建窗口、不触发 OCR。与 OCR 内容冲突时拒绝静默覆盖。

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

use crate::ocr::result_state::{Source, shared};

use super::result_translate;
use super::result_window::{ensure_ocr_window, show_result_window};

/// 结果窗口是否被 OCR 内容占用且不可静默覆盖：置顶固定、用户正在编辑或 OCR 识别中。
fn ocr_conflict(ocr: bool, open: bool, edited: bool, loading: bool, topmost: bool) -> bool {
    ocr && open && (edited || loading || topmost)
}

/// 划词翻译入口：把选中文本作为原文放进现有结果窗口并发起翻译。
///
/// 返回 false 表示与置顶 / 编辑中 / 识别中的 OCR 内容冲突，本次不覆盖（不静默丢弃用户内容）。
pub(crate) fn start_selection_text(text: String, anchor: (i32, i32), always_on_top: bool) -> bool {
    let Ok(mut state) = shared().lock() else {
        return false;
    };
    if ocr_conflict(
        state.source == Source::Ocr,
        state.model.state().is_open(),
        state.edited.is_some(),
        state.model.state().is_loading(),
        state.topmost,
    ) {
        return false;
    }
    result_translate::close_trans_window(&mut state);
    state.source = Source::Selection;
    state.anchor = anchor;
    state.ocr_local_error = false;
    state.ocr_reposition = true;
    state.pending_translate = false;
    state.translation_requested = true;
    state.topmost = always_on_top;
    state.reset_for_new_ocr();
    state.model.begin_text(text);
    ensure_ocr_window(&mut state);
    show_result_window(&state);
    drop(state);
    result_translate::start_translation();
    true
}

/// 点是否落在当前结果窗口内（小蓝点点击外区域判断用；不触发任何窗口状态变更）。
pub(crate) fn window_contains(x: i32, y: i32) -> bool {
    let Ok(state) = shared().lock() else {
        return false;
    };
    if state.ocr_hwnd == 0 {
        return false;
    }
    let hwnd = windows::Win32::Foundation::HWND(state.ocr_hwnd as *mut core::ffi::c_void);
    let mut rect = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
    }
    x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_pinned_edited_or_loading_ocr_only() {
        assert!(ocr_conflict(true, true, false, false, true));
        assert!(ocr_conflict(true, true, true, false, false));
        assert!(ocr_conflict(true, true, false, true, false));
        assert!(!ocr_conflict(true, true, false, false, false));
        assert!(!ocr_conflict(true, false, true, true, true));
        assert!(!ocr_conflict(false, true, true, true, true));
    }
}
