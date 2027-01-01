// SPDX-License-Identifier: GPL-3.0-only
//! 划词翻译后台请求（ADR 0074）：复用现有翻译 Provider / 校验 / 凭据，
//! 新请求先取消旧请求并作废旧代号，迟到结果不会覆盖新内容。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::i18n::OverlayKey;
use crate::selection_translate::WM_SEL_POPUP_DONE;
use crate::settings::Config;
use crate::translate::{
    FieldError, RestTranslationBackend, SecretStore, TranslateError, TranslationRequest, TranslationResult,
    TranslationToken, WinHttpTransport, run_with_timeout, validate_translation_settings,
};

use super::refresh;
use super::state::with_state;

static OUTCOMES: Mutex<Vec<(u64, Result<TranslationResult, TranslateError>)>> = Mutex::new(Vec::new());

pub(super) fn drain_outcomes() -> Vec<(u64, Result<TranslationResult, TranslateError>)> {
    OUTCOMES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

fn field_reason(field: FieldError) -> &'static str {
    let key = match field {
        FieldError::BaseUrlNotHttps => OverlayKey::OcrFieldBaseUrl,
        FieldError::TargetLanguageEmpty => OverlayKey::OcrFieldTargetLanguage,
        FieldError::UnsupportedSourceLanguage => {
            return crate::i18n::ExtraSettingsKey::TransErrSourceUnsupported.text();
        }
        FieldError::UnsupportedTargetLanguage => {
            return crate::i18n::ExtraSettingsKey::TransErrTargetUnsupported.text();
        }
        FieldError::ModelEmpty | FieldError::ModelPlaceholderWithoutModel => OverlayKey::OcrFieldModel,
        FieldError::ApiKeyMissing | FieldError::ApiKeyPlaceholderWithoutKey => OverlayKey::OcrFieldApiKey,
        FieldError::TimeoutOutOfRange => OverlayKey::OcrFieldTimeout,
        FieldError::TemplateEmpty
        | FieldError::TemplateInvalidJson
        | FieldError::TemplateNotObject
        | FieldError::UnknownPlaceholder(_) => OverlayKey::OcrFieldTemplate,
        FieldError::PointerEmpty => OverlayKey::OcrFieldPointer,
        FieldError::HeaderNameInvalid | FieldError::HeaderValueInvalid | FieldError::HeaderDuplicate(_) => {
            OverlayKey::OcrFieldHeaders
        }
    };
    key.text()
}

/// 立即按当前设置发起一次新翻译（取消并作废旧请求）。
pub(super) fn start_translation() {
    let full = Config::load();
    let api_key = SecretStore::load_api_key(&Config::config_dir());
    let has_key = api_key.is_some();
    let settings = full.ocr.translation.clone();
    let errors = validate_translation_settings(&settings, has_key);
    let prepared = with_state(|st| {
        if !st.visible {
            return None;
        }
        st.provider = settings.provider;
        st.target_code = settings.target_language.clone();
        st.dot_rgb = full.selection_translate.dot_rgb();
        st.theme = crate::theme::resolve(full.theme);
        if let Some(token) = st.token.take() {
            token.cancel();
        }
        st.translation.invalidate();
        st.notice = None;
        st.notice_detail = None;
        if !settings.enabled {
            st.notice = Some(OverlayKey::OcrTranslateOff.text().to_string());
            return None;
        }
        if let Some(err) = errors.into_iter().next() {
            st.notice = Some(field_reason(err).to_string());
            st.notice_detail = Some(OverlayKey::OcrHintTranslationConfig.text().to_string());
            return None;
        }
        let source = st.source.clone();
        let (generation, snapshot) = st.translation.start(source, &settings, has_key)?;
        let token = TranslationToken::default();
        st.token = Some(token.clone());
        Some((generation, snapshot, token, st.main_hwnd))
    });
    let Some(Some((generation, snapshot, token, main_hwnd))) = prepared else {
        refresh();
        return;
    };
    refresh();
    spawn_translation(generation, snapshot, api_key.unwrap_or_default(), token, main_hwnd);
}

fn spawn_translation(
    generation: u64,
    snapshot: crate::translate::TranslationSnapshot,
    api_key: String,
    token: TranslationToken,
    main_hwnd: isize,
) {
    let worker_token = token.clone();
    let spawned = std::thread::Builder::new()
        .name("airsnip-selection-translate".into())
        .spawn(move || {
            let settings = snapshot.settings;
            let request = TranslationRequest {
                text: snapshot.source_text,
                source_language: Some(settings.source_language.clone()),
                target_language: settings.target_language.clone(),
            };
            let backend = Arc::new(RestTranslationBackend::new(
                settings.clone(),
                Arc::new(WinHttpTransport),
            ));
            let outcome = run_with_timeout(
                backend,
                request,
                api_key,
                worker_token,
                Duration::from_secs(settings.timeout_secs as u64),
            );
            if let Ok(mut q) = OUTCOMES.lock() {
                q.push((generation, outcome));
            }
            if main_hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(main_hwnd as *mut core::ffi::c_void)),
                        WM_SEL_POPUP_DONE,
                        WPARAM(generation as usize),
                        LPARAM(0),
                    );
                }
            }
        });
    if spawned.is_err() {
        if let Ok(mut q) = OUTCOMES.lock() {
            q.push((generation, Err(TranslateError::Network)));
        }
        if main_hwnd != 0 {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(main_hwnd as *mut core::ffi::c_void)),
                    WM_SEL_POPUP_DONE,
                    WPARAM(generation as usize),
                    LPARAM(0),
                );
            }
        }
    }
}
