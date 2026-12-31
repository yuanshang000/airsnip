// SPDX-License-Identifier: GPL-3.0-only
//! Speech input texts: English (ADR 0072).

use crate::i18n::SpeechKey;

pub(in crate::i18n) fn speech(k: SpeechKey) -> &'static str {
    use SpeechKey::*;
    match k {
        SettingsEnable => "Enable voice input",
        SettingsAutoSubmit => "Auto-submit final",
        SettingsPreview => "Live preview",
        SettingsFloating => "Popup if no focus",
        SettingsTranslateLang => "Speech translation target language",
        SettingsMode => "Voice input mode",
        SettingsModeToggle => "Press to start / press again to stop",
        SettingsLanguage => "Recognition language",
        SettingsLanguageZhCn => "Simplified Chinese (Mandarin)",
        SettingsSummaryLabel => "Voice mode & language",
        SettingsSummaryValue => "Press to start / press again to stop · Simplified Chinese",
        HotkeySpeech => "Voice input",
        ConsentTitle => "Enable voice input",
        ConsentBody => {
            "Voice input uses an online speech recognition service:\n\n• Internet access is required; audio is sent to a third-party online recognition service and is not processed offline\n• The microphone is captured only while recognition is active, and stops when you press the hotkey again\n• With speech translation, the recognized text is sent to the configured online translation service\n• AirSnip must be allowed to use the microphone\n• You can turn this off in Settings at any time\n\nEnable voice input?"
        }
        Starting => "Starting speech recognition…",
        Listening => "Listening… press again to finish",
        Processing => "Finishing recognition…",
        Translating => "Translating…",
        TranslateFailed => "Translation failed. Check your network or translation settings.",
        Done => "Text entered",
        NoSpeech => "No speech detected",
        NotReady => "Speech service is starting, please wait…",
        FailedHint => "Speech service is unavailable. Turn voice input off and on again in Settings.",
        ResultTitle => "Speech recognition result",
        Copy => "Copy",
        Close => "Close",
        Copied => "Copied",
        CopiedFallback => "Copied to clipboard (no available input focus)",
        ErrNetwork => "Network error: speech recognition needs internet. Check your connection and try again.",
        ErrMicPermission => "Microphone permission denied: allow AirSnip to use the microphone in Windows Settings.",
        ErrMicBusy => {
            "Microphone unavailable: check whether another app is using it or the default input device is working."
        }
        ErrUnsupported => {
            "This WebView2 Runtime does not support speech recognition (Web Speech API); voice input cannot be used."
        }
        ErrInit => "Speech service failed to start: {reason}",
        ErrRecovery => "Speech service failed to recover: {reason}",
        ErrServiceEnded => "The recognition service ended unexpectedly. Please try again.",
        ErrTimeout => "Recognition timed out. Please try again.",
        ErrLanguage => "The speech service does not support the selected language.",
        ErrUnknown => "Speech recognition failed: {code}",
    }
}
