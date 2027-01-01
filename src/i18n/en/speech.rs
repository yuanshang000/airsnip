// SPDX-License-Identifier: GPL-3.0-only
//! Speech input texts: English (ADR 0080).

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
            "Voice input uses the vivo online speech recognition service:\n\n• Internet access is required; audio is sent to the vivo online speech recognition service and is not processed offline or locally\n• The microphone is captured only while recognition is active, and stops when you press the hotkey again\n• With speech translation, the recognized text is sent to the configured online translation service\n• AirSnip must be allowed to use the microphone\n• You can turn this off in Settings at any time\n\nEnable voice input?"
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
        ErrConnectTimeout => {
            "Connecting to the speech recognition service timed out. Check your network and try again."
        }
        ErrTls => {
            "Could not establish a secure connection. Check your system time and network environment, then try again."
        }
        ErrFinalTimeout => "Timed out waiting for the recognition result. Please try again.",
        ErrProtocol => "The speech recognition service returned an unrecognized response. Please try again later.",
        ErrMicPermission => "Microphone permission denied: allow AirSnip to use the microphone in Windows Settings.",
        ErrMicBusy => {
            "Microphone unavailable: check whether another app is using it or the default input device is working."
        }
        ErrUnsupported => "This device or system does not support the audio capture required for voice input.",
        ErrInit => "Speech service failed to start: {reason}",
        ErrServiceEnded => "The recognition service ended unexpectedly. Please try again.",
        ErrTimeout => "Recognition timed out. Please try again.",
        ErrLanguage => "The speech service does not support the selected language.",
        ErrUnknown => "Speech recognition failed: {code}",
    }
}
