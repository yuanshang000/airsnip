// SPDX-License-Identifier: GPL-3.0-only
//! 划词翻译悬浮结果弹窗状态（ADR 0074）：单窗口实例复用，所有可变内容集中在此。

use std::sync::Mutex;
use std::time::Instant;

use crate::overlay::geometry::SelRect;
use crate::selection_translate::positioning::RectPx;
use crate::translate::{TranslateError, TranslationModel, TranslationToken};

/// 弹窗内可点击动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Pin,
    More,
    TargetLang,
    CopySource,
    CopyTrans,
    SpeakSource,
    SpeakTrans,
    Settings,
}

/// 弹窗最近一次布局的命中几何（绘制后写回，鼠标命中与绘制共用）。
#[derive(Debug, Clone)]
pub(super) struct Geom {
    pub viewport: SelRect,
    pub trans_box: SelRect,
    pub trans_text_x: i32,
    pub trans_text_y: i32,
    pub trans_wrap: f32,
    pub trans_done: bool,
    pub fixed_buttons: Vec<(Action, SelRect)>,
    pub content_buttons: Vec<(Action, SelRect)>,
}

impl Default for Geom {
    fn default() -> Self {
        let zero = SelRect { x: 0, y: 0, w: 0, h: 0 };
        Self {
            viewport: zero,
            trans_box: zero,
            trans_text_x: 0,
            trans_text_y: 0,
            trans_wrap: 1.0,
            trans_done: false,
            fixed_buttons: Vec::new(),
            content_buttons: Vec::new(),
        }
    }
}

/// 译文文本选区（字符下标）。
#[derive(Default)]
pub(super) struct TextSel {
    pub anchor: Option<usize>,
    pub focus: Option<usize>,
    pub dragging: bool,
}

impl TextSel {
    pub(super) fn range(&self) -> Option<(usize, usize)> {
        let (a, f) = (self.anchor?, self.focus?);
        (a != f).then(|| (a.min(f), a.max(f)))
    }
    pub(super) fn begin(&mut self, index: usize) {
        self.anchor = Some(index);
        self.focus = Some(index);
        self.dragging = true;
    }
    pub(super) fn drag_to(&mut self, index: usize) {
        if self.dragging {
            self.focus = Some(index);
        }
    }
    pub(super) fn finish(&mut self) {
        self.dragging = false;
    }
    pub(super) fn clear(&mut self) {
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
    }
    pub(super) fn selected_text(&self, text: &str) -> Option<String> {
        let (s, e) = self.range()?;
        let chars: Vec<char> = text.chars().collect();
        let (s, e) = (s.min(chars.len()), e.min(chars.len()));
        (s < e).then(|| chars[s..e].iter().collect())
    }
}

pub(super) struct PopupState {
    pub hwnd: isize,
    pub main_hwnd: isize,
    pub visible: bool,
    pub source: String,
    pub selection_rect: Option<RectPx>,
    pub point: (i32, i32),
    pub work: RectPx,
    pub dpi: u32,
    pub scale: f32,
    pub provider: crate::settings::ProviderKind,
    pub target_code: String,
    pub dot_rgb: [u8; 3],
    pub theme: crate::theme::Theme,
    pub translation: TranslationModel,
    pub token: Option<TranslationToken>,
    pub notice: Option<String>,
    pub notice_detail: Option<String>,
    pub pinned: bool,
    pub topmost: bool,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub scroll: f32,
    pub max_scroll: f32,
    pub selection: TextSel,
    pub geom: Geom,
    pub win_rect: RectPx,
    pub copied: Option<(Action, Instant)>,
}

impl PopupState {
    pub(super) fn new() -> Self {
        Self {
            hwnd: 0,
            main_hwnd: 0,
            visible: false,
            source: String::new(),
            selection_rect: None,
            point: (0, 0),
            work: (0, 0, 1920, 1080),
            dpi: 96,
            scale: 1.0,
            provider: crate::settings::ProviderKind::GoogleGtx,
            target_code: String::new(),
            dot_rgb: [0xE8, 0x6B, 0x9E],
            theme: crate::theme::Theme::Dark,
            translation: TranslationModel::new(),
            token: None,
            notice: None,
            notice_detail: None,
            pinned: false,
            topmost: true,
            hover: None,
            pressed: None,
            scroll: 0.0,
            max_scroll: 0.0,
            selection: TextSel::default(),
            geom: Geom::default(),
            win_rect: (0, 0, 1, 1),
            copied: None,
        }
    }

    pub(super) fn cancel_translation(&mut self) {
        if let Some(token) = self.token.take() {
            token.cancel();
        }
        if let crate::translate::TranslateViewState::Loading { generation } = *self.translation.state() {
            self.translation.cancel(generation);
        }
    }

    pub(super) fn done_text(&self) -> Option<&str> {
        match self.translation.state() {
            crate::translate::TranslateViewState::Done { text, .. } => Some(text.as_str()),
            _ => None,
        }
    }

    pub(super) fn error_text(error: &TranslateError) -> (String, Option<String>) {
        use crate::i18n::OverlayKey as O;
        let simple = |k: O| (k.text().to_string(), None);
        match error {
            TranslateError::Config(field) => {
                let key = match field {
                    crate::translate::FieldError::BaseUrlNotHttps => O::OcrFieldBaseUrl,
                    crate::translate::FieldError::TargetLanguageEmpty => O::OcrFieldTargetLanguage,
                    crate::translate::FieldError::UnsupportedSourceLanguage => {
                        return (
                            crate::i18n::ExtraSettingsKey::TransErrSourceUnsupported.text().into(),
                            None,
                        );
                    }
                    crate::translate::FieldError::UnsupportedTargetLanguage => {
                        return (
                            crate::i18n::ExtraSettingsKey::TransErrTargetUnsupported.text().into(),
                            None,
                        );
                    }
                    crate::translate::FieldError::ModelEmpty
                    | crate::translate::FieldError::ModelPlaceholderWithoutModel => O::OcrFieldModel,
                    crate::translate::FieldError::ApiKeyMissing
                    | crate::translate::FieldError::ApiKeyPlaceholderWithoutKey => O::OcrFieldApiKey,
                    crate::translate::FieldError::TimeoutOutOfRange => O::OcrFieldTimeout,
                    crate::translate::FieldError::TemplateEmpty
                    | crate::translate::FieldError::TemplateInvalidJson
                    | crate::translate::FieldError::TemplateNotObject
                    | crate::translate::FieldError::UnknownPlaceholder(_) => O::OcrFieldTemplate,
                    crate::translate::FieldError::PointerEmpty => O::OcrFieldPointer,
                    crate::translate::FieldError::HeaderNameInvalid
                    | crate::translate::FieldError::HeaderValueInvalid
                    | crate::translate::FieldError::HeaderDuplicate(_) => O::OcrFieldHeaders,
                };
                (
                    key.text().to_string(),
                    Some(O::OcrHintTranslationConfig.text().to_string()),
                )
            }
            TranslateError::Timeout => simple(O::OcrTimeout),
            TranslateError::Doubao { kind, .. } => {
                let text = match kind {
                    crate::translate::DoubaoFailure::RateLimited => O::OcrErrorRateLimited.text(),
                    crate::translate::DoubaoFailure::Language => {
                        crate::i18n::ExtraSettingsKey::TransErrTargetUnsupported.text()
                    }
                    crate::translate::DoubaoFailure::Request => {
                        crate::i18n::ExtraSettingsKey::TransDoubaoRequestError.text()
                    }
                    crate::translate::DoubaoFailure::Service => O::OcrErrorServer.text(),
                };
                (
                    format!("{}: {text}", crate::i18n::ExtraSettingsKey::TransProviderDoubao.text()),
                    Some(error.sanitized_detail()),
                )
            }
            TranslateError::Cancelled => simple(O::OcrCancelled),
            TranslateError::Network => simple(O::OcrErrorNetwork),
            TranslateError::Http(429) => simple(O::OcrErrorRateLimited),
            TranslateError::Http(500..=599) => simple(O::OcrErrorServer),
            TranslateError::Http(s) | TranslateError::Redirect(s) => {
                (format!("{} (HTTP {s})", O::OcrErrorHttp.text()), None)
            }
            TranslateError::ResponseTooLarge => simple(O::OcrErrorResponseTooLarge),
            TranslateError::EmptyTranslation => simple(O::OcrErrorEmptyTranslation),
            TranslateError::InvalidUtf8
            | TranslateError::InvalidJson
            | TranslateError::InvalidPointer
            | TranslateError::MissingTranslation => simple(O::OcrErrorResponseInvalid),
            TranslateError::ImageEncode => simple(O::OcrErrorInvalidImage),
            TranslateError::SourceTextRequired => {
                (crate::i18n::ExtraSettingsKey::TransDoubaoNeedsOcr.text().into(), None)
            }
        }
    }
}

pub(super) static POPUP: Mutex<Option<PopupState>> = Mutex::new(None);

pub(super) fn with_state<R>(f: impl FnOnce(&mut PopupState) -> R) -> Option<R> {
    let mut guard = POPUP.lock().ok()?;
    let st = guard.get_or_insert_with(PopupState::new);
    Some(f(st))
}

pub(super) fn init_state(main_hwnd: isize) {
    if let Ok(mut guard) = POPUP.lock() {
        let st = guard.get_or_insert_with(PopupState::new);
        st.main_hwnd = main_hwnd;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::OverlayKey as O;

    #[test]
    fn popup_maps_rate_limit_and_server_errors_to_localized_text() {
        assert_eq!(
            PopupState::error_text(&TranslateError::Http(429)).0,
            O::OcrErrorRateLimited.text()
        );
        assert_eq!(
            PopupState::error_text(&TranslateError::Http(503)).0,
            O::OcrErrorServer.text()
        );
        assert!(
            PopupState::error_text(&TranslateError::Http(400))
                .0
                .contains("HTTP 400")
        );
        assert_eq!(PopupState::error_text(&TranslateError::Timeout).0, O::OcrTimeout.text());
    }
}
