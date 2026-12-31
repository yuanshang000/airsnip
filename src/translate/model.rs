// SPDX-License-Identifier: GPL-3.0-only
//! 翻译窗口状态模型（ADR 0069 / TR-01..TR-12、RES-02）。

use crate::ocr::RgbImage;
use crate::settings::TranslationSettings;

use super::{TranslateError, TranslationResult};

/// 点击翻译（或重试）时对源文本与设置做的不可变快照。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationSnapshot {
    pub source_text: String,
    /// 原生图片翻译的选区截图；文本翻译与划词翻译为 `None`。
    pub source_image: Option<RgbImage>,
    pub settings: TranslationSettings,
}

/// 翻译窗口当前展示状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranslateViewState {
    Hidden,
    Loading {
        generation: u64,
    },
    Done {
        generation: u64,
        text: String,
    },
    Error {
        generation: u64,
        error: TranslateError,
        retryable: bool,
    },
    Cancelled {
        generation: u64,
    },
}

/// 翻译窗口模型。
pub struct TranslationModel {
    state: TranslateViewState,
    generation: u64,
    snapshot: Option<TranslationSnapshot>,
}

impl Default for TranslationModel {
    fn default() -> Self {
        Self::new()
    }
}

impl TranslationModel {
    pub fn new() -> Self {
        Self {
            state: TranslateViewState::Hidden,
            generation: 0,
            snapshot: None,
        }
    }

    pub fn state(&self) -> &TranslateViewState {
        &self.state
    }

    /// 窗口是否可见。
    pub fn is_open(&self) -> bool {
        !matches!(self.state, TranslateViewState::Hidden)
    }

    /// 请求是否仍在进行（此时只能取消，不能重复触发）。
    pub fn is_request_in_flight(&self) -> bool {
        matches!(self.state, TranslateViewState::Loading { .. })
    }

    /// 快照当前源文本与设置并开始一次新请求；翻译关闭、配置无效或已有请求时返回 None。
    pub fn start(
        &mut self,
        source_text: String,
        settings: &TranslationSettings,
        has_api_key: bool,
    ) -> Option<(u64, TranslationSnapshot)> {
        if !settings.enabled
            || self.is_request_in_flight()
            || source_text.trim().is_empty()
            || !super::validate_translation_settings(settings, has_api_key).is_empty()
        {
            return None;
        }
        self.generation += 1;
        let snapshot = TranslationSnapshot {
            source_text,
            source_image: None,
            settings: settings.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.state = TranslateViewState::Loading {
            generation: self.generation,
        };
        Some((self.generation, snapshot))
    }

    /// 原生图片翻译：快照截图与设置并开始一次新请求（仅 Index-Translate 原生图片模式）。
    pub fn start_image(
        &mut self,
        image: RgbImage,
        settings: &TranslationSettings,
        has_api_key: bool,
    ) -> Option<(u64, TranslationSnapshot)> {
        if !settings.uses_native_image()
            || !settings.enabled
            || self.is_request_in_flight()
            || !super::validate_translation_settings(settings, has_api_key).is_empty()
        {
            return None;
        }
        self.generation += 1;
        let snapshot = TranslationSnapshot {
            source_text: String::new(),
            source_image: Some(image),
            settings: settings.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.state = TranslateViewState::Loading {
            generation: self.generation,
        };
        Some((self.generation, snapshot))
    }

    /// 后台结果回传；仅当前代号且仍在加载时生效，迟到结果一律丢弃。
    pub fn complete(&mut self, generation: u64, result: Result<TranslationResult, TranslateError>) -> bool {
        if !matches!(self.state,TranslateViewState::Loading{generation:g} if g==generation) {
            return false;
        }
        self.state = match result {
            Ok(value) => TranslateViewState::Done {
                generation,
                text: value.text,
            },
            Err(error) => {
                let retryable = error.retryable();
                TranslateViewState::Error {
                    generation,
                    error,
                    retryable,
                }
            }
        };
        true
    }

    /// 用户取消当前翻译。
    pub fn cancel(&mut self, generation: u64) -> bool {
        if !matches!(self.state,TranslateViewState::Loading{generation:g} if g==generation) {
            return false;
        }
        self.generation += 1;
        self.state = TranslateViewState::Cancelled { generation };
        true
    }

    /// 进入配置错误态（不发请求、不产生快照）；界面用于展示本地校验失败。
    pub fn fail(&mut self, error: TranslateError) {
        self.generation += 1;
        self.snapshot = None;
        self.state = TranslateViewState::Error {
            generation: self.generation,
            retryable: error.retryable(),
            error,
        };
    }

    /// 关闭翻译窗口并丢弃迟到结果。
    pub fn close(&mut self) {
        self.generation += 1;
        self.state = TranslateViewState::Hidden;
    }

    /// 模型级重试：仅对可重试错误 / 已取消态使用原请求快照重新校验并开始请求；
    /// 配置错误等不可重试态返回 None（界面应走 `retry_with` 重新读取当前设置）。
    pub fn retry(&mut self) -> Option<(u64, TranslationSnapshot)> {
        if !matches!(
            self.state,
            TranslateViewState::Cancelled { .. } | TranslateViewState::Error { retryable: true, .. }
        ) {
            return None;
        }
        let snapshot = self.snapshot.clone()?;
        if let Some(image) = snapshot.source_image.clone() {
            return self.retry_image_with(image, &snapshot.settings, true);
        }
        self.retry_with(snapshot.source_text, &snapshot.settings, true)
    }

    /// 取消或错误（含配置错误）后点击重试：对**当前**源文本、配置与目标语言重新做快照。
    /// 配置仍无效时进入字段级配置错误态并不发请求；修正设置后再次重试即可发起请求。
    pub fn retry_with(
        &mut self,
        source_text: String,
        settings: &TranslationSettings,
        has_api_key: bool,
    ) -> Option<(u64, TranslationSnapshot)> {
        if !settings.enabled || source_text.trim().is_empty() || !self.can_retry() {
            return None;
        }
        if self.fail_if_invalid(settings, has_api_key) {
            return None;
        }
        self.generation += 1;
        let snapshot = TranslationSnapshot {
            source_text,
            source_image: None,
            settings: settings.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.state = TranslateViewState::Loading {
            generation: self.generation,
        };
        Some((self.generation, snapshot))
    }

    /// 原生图片翻译重试：用当前截图与当前设置重新发起请求（配置无效时进入字段错误态）。
    pub fn retry_image_with(
        &mut self,
        image: RgbImage,
        settings: &TranslationSettings,
        has_api_key: bool,
    ) -> Option<(u64, TranslationSnapshot)> {
        if !settings.uses_native_image() || !settings.enabled || !self.can_retry() {
            return None;
        }
        if self.fail_if_invalid(settings, has_api_key) {
            return None;
        }
        self.generation += 1;
        let snapshot = TranslationSnapshot {
            source_text: String::new(),
            source_image: Some(image),
            settings: settings.clone(),
        };
        self.snapshot = Some(snapshot.clone());
        self.state = TranslateViewState::Loading {
            generation: self.generation,
        };
        Some((self.generation, snapshot))
    }

    fn can_retry(&self) -> bool {
        matches!(
            self.state,
            TranslateViewState::Cancelled { .. } | TranslateViewState::Error { .. }
        )
    }

    /// 重试前校验：首个字段错误写入不可重试错误态并返回 true。
    fn fail_if_invalid(&mut self, settings: &TranslationSettings, has_api_key: bool) -> bool {
        let Some(error) = super::validate_translation_settings(settings, has_api_key)
            .into_iter()
            .next()
        else {
            return false;
        };
        self.generation += 1;
        self.snapshot = None;
        self.state = TranslateViewState::Error {
            generation: self.generation,
            retryable: false,
            error: TranslateError::Config(error),
        };
        true
    }

    /// 新 OCR 请求开始 / 结果窗口重置：旧翻译立即作废。
    pub fn invalidate(&mut self) {
        self.generation += 1;
        self.snapshot = None;
        self.state = TranslateViewState::Hidden;
    }

    /// 最近一次请求快照（包括错误后供重试使用）。
    pub fn snapshot(&self) -> Option<&TranslationSnapshot> {
        self.snapshot.as_ref()
    }
}

/// 新增翻译窗口与设置面板的基准字号。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TranslateWindowFontSizes {
    pub body: f32,
    pub secondary: f32,
}

/// 翻译窗口 / 设置页的字号（供最小字号回归测试守门）。
pub fn translation_window_font_sizes() -> TranslateWindowFontSizes {
    TranslateWindowFontSizes {
        body: 16.0,
        secondary: 15.0,
    }
}
