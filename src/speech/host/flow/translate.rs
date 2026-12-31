// SPDX-License-Identifier: GPL-3.0-only
//! 语音翻译（ADR 0072）：识别结束后在线翻译，再把译文走与语音输入相同的提交出口
//! （光标处输入 / 无焦点悬浮窗 / 剪贴板），不打开 OCR 结果窗口。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::i18n::SpeechKey as K;
use crate::settings::Config;
use crate::speech::diag;
use crate::speech::host::Host;
use crate::speech::host::hook::WM_SPEECH_TRANSLATED;
use crate::speech::status::Tone;
use crate::translate::{
    RestTranslationBackend, SecretStore, TranslationRequest, TranslationToken, WinHttpTransport, run_with_timeout,
    validate_translation_settings,
};

use super::ui;

static NEXT_GEN: AtomicU64 = AtomicU64::new(0);
static DONE: Mutex<Option<(u64, Result<String, String>)>> = Mutex::new(None);

/// 识别结束：取当前语音翻译设置发起一次在线翻译，完成后由宿主线程提交译文。
pub(super) fn start(host: &mut Host, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    let full = Config::load();
    let mut settings = full.ocr.translation;
    // 语音翻译由用户主动按热键触发，不受 OCR 翻译总开关限制，目标语言取语音设置。
    settings.enabled = true;
    // 口语内容由翻译端自动识别源语言（默认说中文译成设置的目标语言）。
    settings.source_language = "auto".into();
    settings.target_language = full.speech.translate_target.clone();
    let api_key = SecretStore::load_api_key(&Config::config_dir());
    let has_key = api_key.is_some();
    if validate_translation_settings(&settings, has_key)
        .into_iter()
        .next()
        .is_some()
    {
        ui::show_status(host, Tone::Error, K::TranslateFailed.text(), None, Some(4000));
        return;
    }
    let request_id = NEXT_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    host.translation_gen = request_id;
    ui::show_status(host, Tone::Info, K::Translating.text(), None, None);
    let hwnd = host.hwnd.0 as isize;
    let source = text.to_string();
    let api_key = api_key.unwrap_or_default();
    let spawned = std::thread::Builder::new()
        .name("airsnip-speech-translate".into())
        .spawn(move || {
            let request = TranslationRequest {
                text: source,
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
                TranslationToken::default(),
                Duration::from_secs(settings.timeout_secs as u64),
            )
            .map(|r| r.text)
            .map_err(|e| format!("{e:?}"));
            if let Ok(mut g) = DONE.lock() {
                *g = Some((request_id, outcome));
            }
            if hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd as *mut core::ffi::c_void)),
                        WM_SPEECH_TRANSLATED,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    if spawned.is_err() {
        host.translation_gen = 0;
        ui::show_status(host, Tone::Error, K::TranslateFailed.text(), None, Some(4000));
    }
}

/// 宿主线程取走翻译结果（后台线程投递后由 `tick` 取用）。
pub(super) fn take() -> Option<(u64, Result<String, String>)> {
    DONE.lock().ok().and_then(|mut g| g.take())
}

/// 处理翻译结果：仍是当前请求且文本有效时，按语音输入的同一出口输出译文。
pub(super) fn on_result(host: &mut Host, request_id: u64, outcome: Result<String, String>) {
    if request_id != host.translation_gen {
        return;
    }
    host.translation_gen = 0;
    match outcome {
        Ok(text) if !text.trim().is_empty() => {
            ui::submit_final(host, &text);
            diag::log("submit", &format!("translated chars={}", text.chars().count()));
        }
        Ok(_) => {
            ui::show_status(host, Tone::Error, K::TranslateFailed.text(), None, Some(4000));
        }
        Err(code) => {
            diag::log("translate", &format!("failed code={code}"));
            ui::show_status(host, Tone::Error, K::TranslateFailed.text(), None, Some(4000));
        }
    }
}
