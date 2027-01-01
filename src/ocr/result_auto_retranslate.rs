// SPDX-License-Identifier: GPL-3.0-only
//! 设置保存后的自动重译决策（ADR 0069 / TR-01..12、SET-05）：
//! 只根据快照变化重启翻译，原生图片模式绝不自动上传截图。

use crate::ocr::OcrViewState;
use crate::ocr::result_state::shared;
use crate::ocr::result_translate::start_translation;
use crate::settings::Config;
use crate::translate::{TranslateError, TranslateViewState};

/// 自动重译总开关：原生图片结果一律不在设置变化时自动上传。
pub(super) fn should_auto_retranslate(
    native_image: bool,
    translation_requested: bool,
    has_source: bool,
    enabled: bool,
    snapshot_changed: bool,
    config_error: bool,
) -> bool {
    !native_image
        && should_retranslate(
            translation_requested,
            has_source,
            enabled,
            snapshot_changed,
            config_error,
        )
}

/// 设置变化后是否需要基于当前原文重译（只重启翻译，不重新 OCR）。
pub(super) fn should_retranslate(
    translation_requested: bool,
    has_source: bool,
    enabled: bool,
    snapshot_changed: bool,
    config_error: bool,
) -> bool {
    translation_requested && has_source && enabled && (snapshot_changed || config_error)
}

/// 设置保存后：若翻译面板已打开且配置发生变化，只重新发起翻译（不重新识别）。
pub(super) fn maybe_retranslate_on_settings_changed() {
    let should = {
        let Ok(mut state) = shared().lock() else {
            return;
        };
        let cfg = Config::load().ocr.translation;
        let snapshot_changed = state.translation.snapshot().is_some_and(|snap| snap.settings != cfg);
        let config_error = matches!(
            state.translation.state(),
            TranslateViewState::Error {
                error: TranslateError::Config(_),
                ..
            }
        );
        // 原生图片模式不得在设置保存后自动上传截图：仅刷新窗口，由用户点击重试并确认。
        let native_image = matches!(state.model.state(), OcrViewState::NativeImage { .. })
            || state
                .translation
                .snapshot()
                .is_some_and(|snap| snap.source_image.is_some());
        if native_image && cfg.provider == crate::settings::ProviderKind::DoubaoIme && state.translation_requested {
            if let Some(token) = state.token.take() {
                token.cancel();
            }
            state.translation.fail(TranslateError::SourceTextRequired);
            return;
        }
        should_auto_retranslate(
            native_image,
            state.translation_requested,
            state.current_source().is_some(),
            cfg.enabled,
            snapshot_changed,
            config_error,
        )
    };
    if should {
        start_translation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_image_never_auto_retranslates_on_settings_change() {
        assert!(!should_auto_retranslate(true, true, true, true, true, false));
        assert!(!should_auto_retranslate(true, true, true, true, false, true));
        assert!(should_auto_retranslate(false, true, true, true, true, false));
        assert!(should_auto_retranslate(false, true, true, true, false, true));
    }

    #[test]
    fn retranslate_decision_requires_open_panel_source_and_enabled() {
        assert!(!should_retranslate(false, true, true, true, false));
        assert!(!should_retranslate(true, false, true, true, false));
        assert!(!should_retranslate(true, true, false, true, false));
        assert!(!should_retranslate(true, true, true, false, false));
        assert!(should_retranslate(true, true, true, true, false));
        assert!(should_retranslate(true, true, true, false, true));
    }
}
