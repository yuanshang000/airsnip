// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-001/003：语音渠道选项写回与独立隐私同意，拒绝时恢复旧选择。

use super::Panel;

pub(super) fn apply_provider(panel: &mut Panel, index: usize) -> bool {
    let Some(provider) = crate::speech::config::SpeechProvider::ALL.get(index).copied() else {
        return false;
    };
    let previous = panel.config.speech.provider;
    panel.config.speech.provider = provider;
    if !panel.config.speech.has_consent() {
        if !crate::app::confirm(
            panel.hwnd,
            crate::i18n::SpeechKey::ConsentTitle.text(),
            panel.config.speech.consent_body(),
        ) {
            panel.config.speech.provider = previous;
            return false;
        }
        panel.config.speech.grant_consent();
    }
    true
}
