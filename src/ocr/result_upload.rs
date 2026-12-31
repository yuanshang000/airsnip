// SPDX-License-Identifier: GPL-3.0-only
//! 原生图片翻译上传确认（ADR 0075）：每次发送截图前显式告知用户目标地址，拒绝则不上传。

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::i18n::{Key, OverlayKey, t_with};
use crate::settings::TranslationSettings;

/// 原生图片上传前的确认文案（标题，正文含目标 URL）；界面与测试共用。
/// 原生图片上传前的确认文案（标题，正文含目标 URL）；界面与测试共用。
pub(super) fn upload_confirm_text(settings: &TranslationSettings) -> (String, String) {
    let url = settings.effective_base_url();
    let body = t_with(Key::Overlay(OverlayKey::OcrImageUploadConfirm), &[("url", url)]);
    (OverlayKey::OcrImageUploadConfirmTitle.text().to_string(), body)
}

pub(super) fn confirm_image_upload(owner_hwnd: isize, settings: &TranslationSettings) -> bool {
    let owner = if owner_hwnd != 0 {
        HWND(owner_hwnd as *mut _)
    } else {
        // 从全屏置顶覆盖层触发时结果窗口尚未创建：以当前前台窗口（覆盖层）作 owner，
        // 确保确认框显示在覆盖层之上而不是被遮挡。
        let foreground = unsafe { GetForegroundWindow() };
        if !foreground.0.is_null() {
            foreground
        } else {
            crate::app::main_window().unwrap_or_default()
        }
    };
    let (title, body) = upload_confirm_text(settings);
    crate::app::confirm(owner, &title, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_image_upload_confirmation_mentions_target_url() {
        let mut settings = TranslationSettings::default();
        settings.provider = crate::settings::ProviderKind::IndexTranslate;
        settings.screenshot_mode = crate::settings::ScreenshotTranslateMode::NativeImage;
        settings.base_url = "https://index.example.test/v1".into();
        let (title, body) = upload_confirm_text(&settings);
        assert!(!title.trim().is_empty());
        assert!(
            body.contains("https://index.example.test/v1"),
            "确认文案必须明确显示上传地址：{body}"
        );
    }
}
