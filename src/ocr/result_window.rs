// SPDX-License-Identifier: GPL-3.0-only
//! Non-modal unified OCR / translation result window (ADR 0069 / OCR-01..10, RES-01..02).
//! 自绘窗口（tiny-skia + DirectWrite）；识别在共享 OcrService worker 中执行，
//! 翻译与原文解耦：同一窗口展示两张卡片，翻译失败不影响原文显示与复制。

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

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

/// 工具栏「翻译」入口：Index-Translate 原生图片模式直接使用截图（不运行本地 OCR）；
/// 其它模式同一裁剪已有 OCR 文本时直接翻译（不重复识别），否则先识别，完成后自动翻译。
pub(crate) fn start_translate(image: RgbImage, anchor: (i32, i32)) {
    let native_mode = Config::load().ocr.translation.uses_native_image();
    let has_cached = shared()
        .lock()
        .ok()
        .is_some_and(|state| state.cached_crop(&image).is_some());
    match super::result_route::translate_route(native_mode, has_cached) {
        super::result_route::TranslateRoute::NativeImage => {
            start_with_native_image(image, anchor);
            return;
        }
        super::result_route::TranslateRoute::RecognizeThenTranslate => {
            start_with_translate(image, anchor);
            return;
        }
        super::result_route::TranslateRoute::CachedText => {}
    }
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

/// 原生图片翻译入口：只保存截图并进入原生图片态，实际请求由结果窗口翻译动作显式确认后发起。
fn start_with_native_image(image: RgbImage, anchor: (i32, i32)) {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    result_translate::close_trans_window(&mut state);
    state.source = super::result_state::Source::Ocr;
    state.anchor = anchor;
    state.ocr_local_error = false;
    state.ocr_reposition = true;
    state.pending_translate = false;
    state.translation_requested = true;
    state.topmost = true;
    state.reset_for_new_ocr();
    let _generation = state.model.begin_native_image(image);
    ensure_ocr_window(&mut state);
    show_result_window(&state);
    drop(state);
    result_translate::start_translation();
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

/// 只刷新已打开的结果窗口，不触发任何翻译请求（原生图片模式切换目标语言时先刷新再显式确认上传）。
pub(crate) fn refresh_window() {
    if let Ok(state) = shared().lock()
        && state.ocr_hwnd != 0
    {
        post_message(state.ocr_hwnd, MSG_REFRESH);
    }
}

/// 设置保存后通知已打开的结果窗口刷新（翻译开关/配置/引擎名称实时生效，TR-02/SET-05）。
pub(crate) fn notify_settings_changed() {
    refresh_window();
    super::result_auto_retranslate::maybe_retranslate_on_settings_changed();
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
pub(super) fn retry_ocr() -> bool {
    let retry = {
        let Ok(mut state) = shared().lock() else {
            return false;
        };
        if state.ocr_local_error {
            None
        } else {
            state.model.begin_retry()
        }
    };
    let Some((generation, image)) = retry else {
        return false;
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
    true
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
    crate::translate::google_verify::reset();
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

pub(super) use super::result_place::{outer_geometry, reposition_if_needed};
