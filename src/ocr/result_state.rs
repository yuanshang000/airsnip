// SPDX-License-Identifier: GPL-3.0-only
//! Shared state for the OCR and translation result windows (ADR 0069).

use std::sync::{Mutex, OnceLock};

use crate::ocr::{OcrResultModel, RgbImage};
use crate::translate::{TranslationModel, TranslationToken};

/// 结果窗口内容来源（ADR 0074）：OCR 裁剪识别 / 全局划词文本。两者共用同一窗口，不重复创建。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Ocr,
    Selection,
}

pub(super) struct State {
    pub(super) model: OcrResultModel,
    pub(super) translation: TranslationModel,
    pub(super) source: Source,
    pub(super) anchor: (i32, i32),
    pub(super) ocr_local_error: bool,
    pub(super) ocr_reposition: bool,
    pub(super) ocr_hwnd: isize,
    pub(super) ocr_starting: bool,
    pub(super) token: Option<TranslationToken>,
    /// 用户编辑后的原文；`None` 表示仍使用 OCR 原始结果。
    pub(super) edited: Option<String>,
    /// 本次 OCR 完成/失败后是否自动发起翻译（工具栏「翻译」在无缓存时使用）。
    pub(super) pending_translate: bool,
    /// 翻译面板是否已被用户打开（决定机翻卡片展示占位还是结果）。
    pub(super) translation_requested: bool,
    /// 窗口是否始终置顶（新结果窗口默认置顶，「固定窗口」按钮可取消/恢复）。
    pub(super) topmost: bool,
    /// 原文版本号：每次新识别 / 重新识别递増，用于清空旧光标与选区。
    pub(super) edit_epoch: u64,
}

impl State {
    pub(super) fn new() -> Self {
        Self {
            model: OcrResultModel::new(),
            translation: TranslationModel::new(),
            source: Source::Ocr,
            anchor: (120, 120),
            ocr_local_error: false,
            ocr_reposition: false,
            ocr_hwnd: 0,
            ocr_starting: false,
            token: None,
            edited: None,
            pending_translate: false,
            translation_requested: false,
            topmost: true,
            edit_epoch: 0,
        }
    }

    /// 同一裁剪已识别出文本（或用户编辑后的文本）时返回当前原文，供翻译直接复用。
    pub(super) fn cached_crop(&self, image: &RgbImage) -> Option<String> {
        if self.ocr_local_error || self.model.image() != Some(image) {
            return None;
        }
        self.current_source()
    }

    /// 当前原文：优先用户编辑结果，其次 OCR 原始文本；空白文本视为无可翻译内容。
    pub(super) fn current_source(&self) -> Option<String> {
        let text = match &self.edited {
            Some(edited) => edited.as_str(),
            None => self.model.source_text()?,
        };
        (!text.trim().is_empty()).then(|| text.to_string())
    }

    /// 写回编辑文本；与 OCR 原始结果完全一致时清除覆盖标记。
    pub(super) fn set_edited(&mut self, text: String) {
        self.edited = (self.model.source_text() != Some(text.as_str())).then_some(text);
    }

    /// 新识别开始：清空编辑覆盖、选区版本，保留翻译面板开关供自动重译。
    pub(super) fn reset_for_new_ocr(&mut self) {
        self.edited = None;
        self.edit_epoch = self.edit_epoch.wrapping_add(1);
    }
}

pub(super) fn shared() -> &'static Mutex<State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(State::new()))
}

pub(super) fn encode(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::{OcrLine, OcrRect, OcrViewState};
    use crate::settings::TranslationSettings;
    use crate::translate::{TranslateError, TranslationResult};

    fn line(text: &str) -> OcrLine {
        OcrLine {
            text: text.into(),
            confidence: 0.99,
            bbox: OcrRect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
        }
    }

    fn recognized(text: &str) -> (State, RgbImage) {
        let mut state = State::new();
        let image = RgbImage::new(2, 2, vec![10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120]).unwrap();
        let generation = state.model.begin(image.clone());
        assert!(state.model.complete(generation, Ok(vec![line(text)])));
        (state, image)
    }

    #[test]
    fn new_result_state_defaults_to_topmost() {
        assert!(State::new().topmost, "结果窗口默认始终置顶");
    }

    #[test]
    fn cached_crop_reuses_exact_crop_and_prefers_edited_text() {
        let (mut state, image) = recognized("Hello");
        assert_eq!(state.cached_crop(&image).as_deref(), Some("Hello"));
        let other = RgbImage::new(1, 1, vec![1, 2, 3]).unwrap();
        assert_eq!(state.cached_crop(&other), None, "不同裁剪不能复用缓存");

        state.set_edited("Hello edited".into());
        assert_eq!(state.current_source().as_deref(), Some("Hello edited"));
        assert_eq!(state.cached_crop(&image).as_deref(), Some("Hello edited"));

        state.set_edited("Hello".into());
        assert!(state.edited.is_none(), "改回 OCR 原文应清除编辑覆盖");
        assert_eq!(state.current_source().as_deref(), Some("Hello"));

        state.set_edited("Changed".into());
        state.reset_for_new_ocr();
        assert_eq!(state.current_source().as_deref(), Some("Hello"), "新识别清空编辑覆盖");
    }

    #[test]
    fn edited_source_retranslates_without_reocr_and_failure_is_isolated() {
        let (mut state, image) = recognized("Hello");
        state.set_edited("Hello edited".into());
        let mut settings = TranslationSettings::default();
        settings.enabled = true;
        // 编辑后仅基于当前文本翻译，不触碰 OCR 模型与原始结果。
        let (g1, snap1) = state
            .translation
            .start(state.current_source().unwrap(), &settings, false)
            .expect("内置翻译默认配置应可发起");
        assert_eq!(snap1.source_text, "Hello edited");
        assert!(
            state
                .translation
                .complete(g1, Ok(TranslationResult { text: "你好".into() }))
        );

        // 切换目标语言：仅重译编辑后的文本，不重新 OCR。
        let mut next = settings.clone();
        next.target_language = "en".into();
        assert_ne!(state.translation.snapshot().unwrap().settings, next);
        let (g2, snap2) = state
            .translation
            .start(state.current_source().unwrap(), &next, false)
            .expect("目标语言变化后应可重新发起");
        assert_eq!(snap2.source_text, "Hello edited");
        assert!(state.translation.complete(g2, Err(TranslateError::Timeout)));

        assert_eq!(state.model.source_text(), Some("Hello"), "OCR 原始结果保持不变");
        assert_eq!(state.current_source().as_deref(), Some("Hello edited"));
        assert!(matches!(state.model.state(), OcrViewState::Text { .. }));
        assert_eq!(state.model.image(), Some(&image));
    }

    #[test]
    fn empty_or_whitespace_source_is_not_translatable() {
        let (mut state, _) = recognized("Hello");
        state.set_edited("   \n  ".into());
        assert_eq!(state.current_source(), None);
        let mut settings = TranslationSettings::default();
        settings.enabled = true;
        assert!(state.translation.start("   ".into(), &settings, false).is_none());
    }
}
