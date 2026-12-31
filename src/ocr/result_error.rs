// SPDX-License-Identifier: GPL-3.0-only
//! OCR 错误分类到界面文案键的映射（ADR 0069 / OCR-06/07）。

use crate::i18n::OverlayKey;
use crate::ocr::OcrErrorKind;

pub(super) fn error_key(kind: OcrErrorKind) -> OverlayKey {
    match kind {
        OcrErrorKind::ComponentMissing => crate::i18n::OverlayKey::OcrErrorComponentMissing,
        OcrErrorKind::ComponentDamaged => crate::i18n::OverlayKey::OcrErrorComponentDamaged,
        OcrErrorKind::ComponentIncomplete => crate::i18n::OverlayKey::OcrErrorComponentIncomplete,
        OcrErrorKind::InitFailed => crate::i18n::OverlayKey::OcrErrorInitFailed,
        OcrErrorKind::RecognizeFailed => crate::i18n::OverlayKey::OcrErrorRecognizeFailed,
        OcrErrorKind::InvalidImage => crate::i18n::OverlayKey::OcrErrorInvalidImage,
        OcrErrorKind::ServiceUnavailable => crate::i18n::OverlayKey::OcrErrorServiceUnavailable,
    }
}

pub(super) fn hint_key(kind: OcrErrorKind) -> OverlayKey {
    match kind {
        OcrErrorKind::ComponentMissing => crate::i18n::OverlayKey::OcrHintComponentMissing,
        OcrErrorKind::ComponentDamaged => crate::i18n::OverlayKey::OcrHintComponentDamaged,
        OcrErrorKind::ComponentIncomplete => crate::i18n::OverlayKey::OcrHintComponentIncomplete,
        OcrErrorKind::InitFailed => crate::i18n::OverlayKey::OcrHintInit,
        OcrErrorKind::RecognizeFailed => crate::i18n::OverlayKey::OcrHintRetry,
        OcrErrorKind::InvalidImage => crate::i18n::OverlayKey::OcrHintInvalidImage,
        OcrErrorKind::ServiceUnavailable => crate::i18n::OverlayKey::OcrHintService,
    }
}
