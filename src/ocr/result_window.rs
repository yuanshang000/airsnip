// SPDX-License-Identifier: GPL-3.0-only
//! Non-modal unified OCR / translation result window (ADR 0069 / OCR-01..10, RES-01..02).
//! 自绘窗口（tiny-skia + DirectWrite）；识别在共享 OcrService worker 中执行，
//! 翻译与原文解耦：同一窗口展示两张卡片，翻译失败不影响原文显示与复制。

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, PostMessageW, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_APP,
};

use crate::ocr::result_state::shared;
use crate::ocr::window_ui::post_message;
use crate::ocr::{OcrConfig, OcrError, OcrRuntimeState, OcrService, RgbImage};
use crate::settings::Config;

use super::result_thread::ocr_thread;
use super::result_translate;

pub(crate) use super::result_selection::window_contains;

pub(super) const MSG_REFRESH: u32 = WM_APP + 1;
/// 展示 / 还原并激活结果窗口（置顶 + 前台）；只在显式触发与 OCR 完成时发送一次。
pub(super) const MSG_PRESENT: u32 = WM_APP + 2;

pub(super) fn show_result_window(state: &super::result_state::State) {
    if state.ocr_hwnd == 0 {
        return;
    }
    post_message(state.ocr_hwnd, MSG_REFRESH);
    post_message(state.ocr_hwnd, MSG_PRESENT);
}

/// 显式 OCR 请求入口：窗口复用并立即回到「识别中…」，本次裁剪由后台解析组件并执行。
pub(crate) fn start(image: RgbImage, anchor: (i32, i32)) {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    result_translate::close_trans_window(&mut state);
    state.source = super::result_state::Source::Ocr;
    state.anchor = anchor;
    state.ocr_local_error = false;
    state.ocr_reposition = true;
    state.pending_translate = false;
    state.translation_requested = false;
    state.topmost = true;
    state.reset_for_new_ocr();
    let generation = state.model.begin(image.clone());
    ensure_ocr_window(&mut state);
    show_result_window(&state);
    drop(state);
    spawn_recognition(generation, image);
}

/// 工具栏「翻译」入口：同一裁剪已有 OCR 文本时直接翻译（不重复识别）；否则先识别，完成后自动翻译。
pub(crate) fn start_translate(image: RgbImage, anchor: (i32, i32)) {
    if let Ok(mut state) = shared().lock()
        && state.cached_crop(&image).is_some()
    {
        state.source = super::result_state::Source::Ocr;
        state.anchor = anchor;
        state.ocr_local_error = false;
        state.ocr_reposition = true;
        state.pending_translate = false;
        state.translation_requested = true;
        state.topmost = true;
        ensure_ocr_window(&mut state);
        show_result_window(&state);
        drop(state);
        result_translate::start_translation();
        return;
    }
    start_with_translate(image, anchor);
}

fn start_with_translate(image: RgbImage, anchor: (i32, i32)) {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    result_translate::close_trans_window(&mut state);
    state.source = super::result_state::Source::Ocr;
    state.anchor = anchor;
    state.ocr_local_error = false;
    state.ocr_reposition = true;
    state.pending_translate = true;
    state.translation_requested = true;
    state.topmost = true;
    state.reset_for_new_ocr();
    let generation = state.model.begin(image.clone());
    ensure_ocr_window(&mut state);
    show_result_window(&state);
    drop(state);
    spawn_recognition(generation, image);
}

/// 选区裁剪失败等本地错误：结果窗口展示错误且不提供无意义的重试。
pub(crate) fn show_local_error(anchor: (i32, i32)) {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    result_translate::close_trans_window(&mut state);
    state.source = super::result_state::Source::Ocr;
    state.anchor = anchor;
    state.ocr_local_error = true;
    state.ocr_reposition = true;
    state.pending_translate = false;
    state.translation_requested = false;
    state.topmost = true;
    state.reset_for_new_ocr();
    let generation = state.model.begin(RgbImage::new(1, 1, vec![0, 0, 0]).expect("1x1"));
    let _ = state
        .model
        .complete(generation, Err(OcrError::InvalidImage("selection crop failed".into())));
    ensure_ocr_window(&mut state);
    show_result_window(&state);
}

/// 设置保存后通知已打开的结果窗口刷新（翻译开关/配置/引擎名称实时生效，TR-02/SET-05）。
pub(crate) fn notify_settings_changed() {
    {
        let Ok(state) = shared().lock() else {
            return;
        };
        if state.ocr_hwnd != 0 {
            post_message(state.ocr_hwnd, MSG_REFRESH);
        }
    }
    result_translate::maybe_retranslate_on_settings_changed();
}

pub(super) fn ensure_ocr_window(state: &mut super::result_state::State) {
    if state.ocr_hwnd != 0 || state.ocr_starting {
        return;
    }
    state.ocr_starting = true;
    if std::thread::Builder::new()
        .name("airsnip-ocr-window".into())
        .spawn(ocr_thread)
        .is_err()
    {
        state.ocr_starting = false;
    }
}

fn resolve_runtime() -> Result<OcrConfig, OcrError> {
    match Config::load().ocr.resolve_runtime() {
        OcrRuntimeState::Ready(config) => Ok(config),
        OcrRuntimeState::Missing => Err(OcrError::ComponentMissing),
        OcrRuntimeState::Damaged => Err(OcrError::ComponentDamaged),
    }
}

pub(super) fn spawn_recognition(generation: u64, image: RgbImage) {
    let spawned = std::thread::Builder::new()
        .name("airsnip-ocr-wait".into())
        .spawn(move || {
            let result = match resolve_runtime() {
                Ok(config) => match OcrService::global().submit(config, image) {
                    Ok(receiver) => receiver.recv().unwrap_or(Err(OcrError::WorkerClosed)),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            };
            finish_ocr(generation, result);
        });
    if spawned.is_err() {
        finish_ocr(generation, Err(OcrError::WorkerClosed));
    }
}

fn finish_ocr(generation: u64, result: Result<Vec<crate::ocr::OcrLine>, OcrError>) {
    let auto_translate = {
        let Ok(mut state) = shared().lock() else {
            return;
        };
        if !state.model.complete(generation, result) {
            return;
        }
        let ok = state.model.source_text().is_some();
        let auto = ok && std::mem::take(&mut state.pending_translate);
        if !ok {
            state.pending_translate = false;
        }
        if state.ocr_hwnd != 0 {
            post_message(state.ocr_hwnd, MSG_REFRESH);
            // 识别完成后再次确保窗口可见、置顶并回到前台，避免被其他窗口遮挡。
            post_message(state.ocr_hwnd, MSG_PRESENT);
        }
        auto
    };
    if auto_translate {
        result_translate::start_translation();
    }
}

/// 重新识别：保留同一裁剪重跑 OCR（失败后重试与原文区「重新识别」共用）。
/// 清空编辑覆盖与旧译文；若翻译面板已打开，识别完成后自动重新翻译。
pub(super) fn retry_ocr() {
    let retry = {
        let Ok(mut state) = shared().lock() else {
            return;
        };
        if state.ocr_local_error {
            None
        } else {
            state.model.begin_retry()
        }
    };
    let Some((generation, image)) = retry else {
        return;
    };
    if let Ok(mut state) = shared().lock() {
        state.reset_for_new_ocr();
        state.pending_translate = state.translation_requested;
        if let Some(token) = state.token.take() {
            token.cancel();
        }
        state.translation.invalidate();
        if state.ocr_hwnd != 0 {
            post_message(state.ocr_hwnd, MSG_REFRESH);
        }
    }
    spawn_recognition(generation, image);
}

pub(super) fn open_settings() {
    if let Some(main) = crate::app::main_window() {
        let _ = unsafe { PostMessageW(Some(main), crate::app::WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0)) };
    }
}

pub(super) fn reset_ocr_starting() {
    if let Ok(mut state) = shared().lock() {
        state.ocr_starting = false;
    }
}

pub(super) fn cleanup_all() {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    result_translate::close_state(&mut state);
    state.model.close();
    state.ocr_local_error = false;
    state.ocr_hwnd = 0;
    state.ocr_starting = false;
    state.edited = None;
    state.pending_translate = false;
    state.translation_requested = false;
    state.source = super::result_state::Source::Ocr;
    // 关闭后恢复默认：下次识图 / 翻译仍默认置顶。
    state.topmost = true;
}

/// 计算外框尺寸并把窗口左上角夹进选区所在显示器的工作区（RES-02）。
pub(super) fn outer_geometry(anchor: (i32, i32), client_w: i32, client_h: i32) -> (i32, i32, i32, i32) {
    // 无边框窗口客户区覆盖整个窗口，外框尺寸即客户区尺寸（不再叠加系统标题栏 / 边框）。
    let (w, h) = (client_w, client_h);
    let work = crate::app::work_area_at(anchor.0, anchor.1);
    let (x, y) = crate::ocr::place_result_window(
        anchor,
        (work.left, work.top, work.right - work.left, work.bottom - work.top),
        (w, h),
    );
    (x, y, w, h)
}

/// 复用窗口时按最新选区所在显示器重新夹取位置。
pub(super) fn reposition_if_needed(window: HWND) {
    let needs = {
        let Ok(mut state) = shared().lock() else {
            return;
        };
        if !state.ocr_reposition {
            return;
        }
        state.ocr_reposition = false;
        state.anchor
    };
    unsafe {
        let mut rect = RECT::default();
        if GetWindowRect(window, &mut rect).is_err() {
            return;
        }
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let work = crate::app::work_area_at(needs.0, needs.1);
        let (x, y) = crate::ocr::place_result_window(
            needs,
            (work.left, work.top, work.right - work.left, work.bottom - work.top),
            (w, h),
        );
        let _ = SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER);
    }
}
