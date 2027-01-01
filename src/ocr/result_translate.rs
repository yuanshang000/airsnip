// SPDX-License-Identifier: GPL-3.0-only
//! Translation requests of the unified result window (ADR 0069 / TR-01..12、SET-05).
//!
//! 「翻译 / 重新翻译」每次读取当前设置（引擎、目标语言、端点），只发当前原文文本，
//! 不重新触发 OCR；OCR 原文与译文状态独立，翻译失败不影响原文显示和复制。

use std::sync::Arc;
use std::time::Duration;

use crate::ocr::OcrViewState;
use crate::ocr::result_state::{State, shared};
use crate::ocr::result_upload::confirm_image_upload;
use crate::ocr::result_window::MSG_REFRESH;
use crate::ocr::window_ui::post_message;
use crate::settings::{Config, ProviderKind};
use crate::translate::{
    ImageTranslationBackend, RestTranslationBackend, SecretStore, TranslateError, TranslateViewState,
    TranslationBackend, TranslationRequest, TranslationSnapshot, TranslationToken, WinHttpTransport, run_with_timeout,
    validate_translation_settings,
};

fn refresh(state: &State) {
    if state.ocr_hwnd != 0 {
        post_message(state.ocr_hwnd, MSG_REFRESH);
    }
}

fn cancel_in_flight(state: &mut State) {
    if let Some(token) = state.token.take() {
        token.cancel();
    }
    if let TranslateViewState::Loading { generation } = *state.translation.state() {
        state.translation.cancel(generation);
    }
}

/// 点击翻译 / 重新翻译：始终基于当前原文或截图与当前设置发起一次新请求。
/// 原生图片翻译会在上传前弹确认框，拒绝或配置无效时不发送任何内容。
pub(super) fn start_translation() -> bool {
    let full = Config::load();
    let api_key = SecretStore::load_api_key(&Config::config_dir());
    let has_key = api_key.is_some();
    let Ok(mut state) = shared().lock() else {
        return false;
    };
    let settings = full.ocr.translation;
    let errors = validate_translation_settings(&settings, has_key);
    state.translation_requested = true;
    let native = matches!(state.model.state(), OcrViewState::NativeImage { .. });
    if native {
        if !settings.uses_native_image() {
            cancel_in_flight(&mut state);
            state.translation.fail(TranslateError::SourceTextRequired);
            refresh(&state);
            return false;
        }
    } else if state.current_source().is_none() {
        refresh(&state);
        return false;
    }
    if !settings.enabled {
        refresh(&state);
        return false;
    }
    if let Some(error) = errors.into_iter().next() {
        cancel_in_flight(&mut state);
        state.translation.fail(TranslateError::Config(error));
        refresh(&state);
        return false;
    }
    if native {
        let Some(image) = state.model.image().cloned() else {
            refresh(&state);
            return false;
        };
        let owner = state.ocr_hwnd;
        drop(state);
        if !confirm_image_upload(owner, &settings) {
            return false;
        }
        let Ok(mut state) = shared().lock() else {
            return false;
        };
        if !matches!(state.model.state(), OcrViewState::NativeImage { .. }) || state.model.image() != Some(&image) {
            return false;
        }
        cancel_in_flight(&mut state);
        let Some((generation, snapshot)) = state.translation.start_image(image, &settings, has_key) else {
            refresh(&state);
            return false;
        };
        let token = TranslationToken::default();
        state.token = Some(token.clone());
        refresh(&state);
        drop(state);
        spawn_translation(generation, snapshot, String::new(), token);
        return true;
    }
    let Some(source) = state.current_source() else {
        refresh(&state);
        return false;
    };
    cancel_in_flight(&mut state);
    let api_key = if !settings.provider.requires_api_key() {
        String::new()
    } else {
        api_key.unwrap_or_default()
    };
    let Some((generation, snapshot)) = state.translation.start(source, &settings, has_key) else {
        refresh(&state);
        return false;
    };
    let token = TranslationToken::default();
    state.token = Some(token.clone());
    refresh(&state);
    drop(state);
    spawn_translation(generation, snapshot, api_key, token);
    true
}

/// 「重新翻译」：语义与首次翻译一致，但可在完成 / 错误 / 取消态直接发起新请求。
pub(super) fn retry_translation() -> bool {
    start_translation()
}

fn spawn_translation(generation: u64, snapshot: TranslationSnapshot, api_key: String, token: TranslationToken) {
    let worker_token = token.clone();
    let spawned = std::thread::Builder::new()
        .name("airsnip-translation-ui".into())
        .spawn(move || {
            let TranslationSnapshot {
                source_text,
                source_image,
                settings,
            } = snapshot;
            let request = TranslationRequest {
                text: source_text,
                source_language: Some(settings.source_language.clone()),
                target_language: settings.target_language.clone(),
            };
            let transport = Arc::new(WinHttpTransport);
            let backend: Arc<dyn TranslationBackend> = match source_image {
                Some(image) => Arc::new(ImageTranslationBackend::new(settings.clone(), image, transport)),
                None => Arc::new(RestTranslationBackend::new(settings.clone(), transport)),
            };
            let outcome = run_with_timeout(
                backend,
                request,
                api_key,
                worker_token,
                Duration::from_secs(settings.timeout_secs as u64),
            );
            let Ok(mut state) = shared().lock() else {
                return;
            };
            let auto_copy = state.source == crate::ocr::result_state::Source::Selection
                && Config::load().selection_translate.auto_copy_result;
            let copy_text = match (&outcome, auto_copy) {
                (Ok(result), true) => Some(result.text.clone()),
                _ => None,
            };
            if state.translation.complete(generation, outcome) {
                refresh(&state);
                drop(state);
                if let Some(text) = copy_text {
                    let _ = crate::output::copy_text_to_clipboard(&text);
                }
            }
        });
    if spawned.is_err()
        && let Ok(mut state) = shared().lock()
        && state.translation.complete(generation, Err(TranslateError::Network))
    {
        refresh(&state);
    }
}

/// 复制译文（仅完成态有内容）；返回 `None` 表示当前没有可复制译文，`Some(ok)` 表示剪贴板写入结果。
pub(super) fn copy_translation_text() -> Option<bool> {
    let Ok(state) = shared().lock() else {
        return None;
    };
    let text = match state.translation.state() {
        TranslateViewState::Done { text, .. } => text.clone(),
        _ => return None,
    };
    drop(state);
    Some(crate::output::copy_text_to_clipboard(&text).is_ok())
}

pub(super) fn cancel_translation() {
    let Ok(mut state) = shared().lock() else {
        return;
    };
    cancel_in_flight(&mut state);
    // 取消也中止「先识别再自动翻译」的挂起意图，避免识别完成后又自动发起。
    state.pending_translate = false;
    refresh(&state);
}

pub(super) fn close_state(state: &mut State) {
    if let Some(token) = state.token.take() {
        token.cancel();
    }
    state.translation.close();
    state.pending_translate = false;
}

/// 新 OCR 开始或结果窗口关闭时作废旧翻译并丢弃迟到结果。
pub(super) fn close_trans_window(state: &mut State) {
    if let Some(token) = state.token.take() {
        token.cancel();
    }
    state.translation.invalidate();
    state.pending_translate = false;
}

/// 把服务类型写回设置；切到 Index-Translate 时与设置页一致，预置官方地址与模型。
/// 返回是否真的发生了变化。
pub(super) fn apply_provider_settings(
    settings: &mut crate::settings::TranslationSettings,
    provider: ProviderKind,
) -> bool {
    if settings.provider == provider {
        return false;
    }
    settings.provider = provider;
    if provider == ProviderKind::IndexTranslate {
        settings.base_url = crate::settings::INDEX_TRANSLATE_DEFAULT_BASE_URL.to_string();
        settings.model = crate::settings::INDEX_TRANSLATE_DEFAULT_MODEL.to_string();
    }
    true
}

/// 选择目标语言：只更新目标语言并立即重译（不重新 OCR）；未打开翻译时只保存设置。
pub(super) fn set_target_language(code: &str) {
    let mut cfg = Config::load();
    if cfg.ocr.translation.target_language == code {
        return;
    }
    cfg.ocr.translation.target_language = code.to_string();
    cfg.save();
    let native_open = shared().lock().ok().is_some_and(|state| {
        state.translation_requested && matches!(state.model.state(), OcrViewState::NativeImage { .. })
    });
    if native_open {
        // 目标语言切换属于用户显式操作：原生图片模式先刷新，再走带上传确认的重译。
        crate::ocr::result_window::refresh_window();
        start_translation();
    } else {
        crate::ocr::result_window::notify_settings_changed();
    }
}

/// 选择翻译服务类型：写回配置并重译（不重新 OCR）；原生图片模式先刷新再走带确认的重译。
pub(super) fn set_provider(provider: ProviderKind) {
    let mut cfg = Config::load();
    if !apply_provider_settings(&mut cfg.ocr.translation, provider) {
        return;
    }
    cfg.save();
    let native_open = shared().lock().ok().is_some_and(|state| {
        state.translation_requested && matches!(state.model.state(), OcrViewState::NativeImage { .. })
    });
    if native_open {
        crate::ocr::result_window::refresh_window();
        let _ = start_translation();
    } else {
        crate::ocr::result_window::notify_settings_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::result_auto_retranslate::should_retranslate;
    use crate::ocr::result_state::State;

    #[test]
    fn provider_switch_presets_index_defaults_once() {
        let mut settings = crate::settings::TranslationSettings::default();
        assert_eq!(settings.provider, ProviderKind::GoogleGtx);
        assert!(apply_provider_settings(&mut settings, ProviderKind::IndexTranslate));
        assert_eq!(settings.provider, ProviderKind::IndexTranslate);
        assert_eq!(settings.base_url, crate::settings::INDEX_TRANSLATE_DEFAULT_BASE_URL);
        assert_eq!(settings.model, crate::settings::INDEX_TRANSLATE_DEFAULT_MODEL);
        assert!(!apply_provider_settings(&mut settings, ProviderKind::IndexTranslate));
        assert!(apply_provider_settings(&mut settings, ProviderKind::BingWeb));
        assert_eq!(settings.provider, ProviderKind::BingWeb);
        assert_eq!(settings.base_url, crate::settings::INDEX_TRANSLATE_DEFAULT_BASE_URL);
    }

    #[test]
    fn in_flight_translation_with_stale_snapshot_restarts_on_settings_change() {
        let mut state = State::new();
        let mut settings = crate::settings::TranslationSettings::default();
        settings.enabled = true;
        let (_, _) = state
            .translation
            .start("Hello".into(), &settings, false)
            .expect("应开始请求");
        assert!(state.translation.is_request_in_flight());
        let mut next = settings.clone();
        next.target_language = "en".into();
        let changed = state.translation.snapshot().is_some_and(|snap| snap.settings != next);
        assert!(
            should_retranslate(true, true, true, changed, false),
            "请求进行中切换引擎 / 目标语言也必须重启翻译"
        );
    }
}
