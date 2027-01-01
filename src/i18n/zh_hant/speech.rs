// SPDX-License-Identifier: GPL-3.0-only
//! 語音輸入文案：繁體中文（ADR 0080）。

use crate::i18n::SpeechKey;

pub(in crate::i18n) fn speech(k: SpeechKey) -> &'static str {
    use SpeechKey::*;
    match k {
        SettingsEnable => "啟用語音輸入",
        SettingsProvider => "辨識管道",
        ProviderVivo => "vivo",
        ProviderDoubao => "豆包輸入法",
        ConsentDoubao => {
            "豆包輸入法線上語音辨識需要連線，並非離線辨識。\n\n• 開始辨識時，麥克風音訊會傳送至豆包線上辨識服務\n• 僅在本輪辨識期間使用麥克風，再按一次快捷鍵停止\n• 使用隨機匿名安裝識別碼取得憑證，無需登入\n• 主動使用語音翻譯時，僅辨識文字傳送至目前翻譯服務\n• 失敗不會自動切換管道或轉傳錄音，可在設定中手動切換\n\n是否同意使用豆包線上辨識及麥克風？"
        }
        ErrToken => "取得線上辨識憑證失敗，請檢查網路後重試",
        ErrEncoding => "音訊編碼或傳送佇列異常，請重新錄音",
        ErrSegments => "收到無法安全合併的語音分段，請分段重新錄音",
        ChannelError => "{provider}：{error}",
        ManualSwitch => "可在設定中手動切換語音管道，再重新錄音",
        SettingsAutoSubmit => "自動提交結果",
        SettingsPreview => "即時辨識預覽",
        SettingsFloating => "無焦點懸浮窗",
        SettingsTranslateLang => "語音翻譯至",
        SettingsMode => "語音輸入模式",
        SettingsModeToggle => "按一下開始 / 再按停止",
        SettingsLanguage => "辨識語言",
        SettingsLanguageZhCn => "簡體中文（普通話）",
        SettingsSummaryLabel => "語音模式與辨識語言",
        SettingsSummaryValue => "按一下開始 / 再按停止 · 簡體中文",
        HotkeySpeech => "語音輸入",
        ConsentTitle => "啟用語音輸入",
        ConsentBody => {
            "語音輸入使用 vivo 線上語音辨識服務：\n\n• 需要連網，音訊會傳送至 vivo 線上語音辨識服務，並非離線或本機辨識\n• 僅在按下快捷鍵開始辨識期間擷取麥克風，再按一下即停止\n• 使用語音翻譯時，辨識出的文字會傳送至目前設定的線上翻譯服務\n• 需要允許 AirSnip 使用麥克風\n• 可隨時在設定中關閉\n\n是否啟用？"
        }
        Starting => "正在啟動語音辨識…",
        Listening => "正在聆聽，再按一下結束…",
        Processing => "正在完成辨識…",
        Translating => "正在翻譯…",
        TranslateFailed => "翻譯失敗，請檢查網路或翻譯設定",
        Done => "已輸入",
        NoSpeech => "未偵測到語音",
        NotReady => "語音服務正在初始化，請稍候…",
        FailedHint => "語音服務無法使用，請在設定中關閉後重新啟用語音輸入",
        ResultTitle => "語音辨識結果",
        Copy => "複製",
        Close => "關閉",
        Copied => "已複製",
        CopiedFallback => "已複製到剪貼簿（目前沒有可用的輸入焦點）",
        ErrNetwork => "網路錯誤：語音辨識需要連網，請檢查網路連線後重試",
        ErrConnectTimeout => "連線語音辨識服務逾時，請檢查網路後重試",
        ErrTls => "無法建立安全連線，請檢查系統時間與網路環境後重試",
        ErrFinalTimeout => "等待辨識結果逾時，請重試",
        ErrProtocol => "語音辨識服務傳回無法辨識的回應，請稍後重試",
        ErrMicPermission => "麥克風權限被拒絕：請在 Windows 設定中允許 AirSnip 使用麥克風",
        ErrMicBusy => "麥克風無法使用：請檢查麥克風是否被其他程式佔用，或預設輸入裝置是否正常",
        ErrUnsupported => "目前的裝置或系統不支援語音輸入所需的音訊擷取能力",
        ErrInit => "語音服務啟動失敗：{reason}",
        ErrServiceEnded => "辨識服務意外結束，請重試",
        ErrTimeout => "辨識逾時，請重試",
        ErrLanguage => "目前的語音服務不支援所選的辨識語言",
        ErrUnknown => "語音辨識失敗：{code}",
    }
}
