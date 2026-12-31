// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入文案：简体中文（ADR 0072）。

use crate::i18n::SpeechKey;

pub(in crate::i18n) fn speech(k: SpeechKey) -> &'static str {
    use SpeechKey::*;
    match k {
        SettingsEnable => "启用语音输入",
        SettingsAutoSubmit => "自动提交结果",
        SettingsPreview => "实时识别预览",
        SettingsFloating => "无焦点悬浮窗",
        SettingsTranslateLang => "语音翻译目标语言",
        SettingsMode => "语音输入模式",
        SettingsModeToggle => "按一下开始 / 再按停止",
        SettingsLanguage => "识别语言",
        SettingsLanguageZhCn => "简体中文（普通话）",
        SettingsSummaryLabel => "语音模式与识别语言",
        SettingsSummaryValue => "按一下开始 / 再按停止 · 简体中文",
        HotkeySpeech => "语音输入",
        ConsentTitle => "启用语音输入",
        ConsentBody => {
            "语音输入使用在线语音识别服务：\n\n• 需要联网，音频会发送至第三方在线识别服务，并非离线识别\n• 仅在按下快捷键开始识别期间采集麦克风，再次按下即停止\n• 使用语音翻译时，识别出的文字会发送至当前配置的在线翻译服务\n• 需要允许 AirSnip 使用麦克风\n• 可随时在设置中关闭\n\n是否启用？"
        }
        Starting => "正在启动语音识别…",
        Listening => "正在聆听，再按一下结束…",
        Processing => "正在完成识别…",
        Translating => "正在翻译…",
        TranslateFailed => "翻译失败，请检查网络或翻译设置",
        Done => "已输入",
        NoSpeech => "未检测到语音",
        NotReady => "语音服务正在初始化，请稍候…",
        FailedHint => "语音服务不可用，请在设置中关闭后重新开启语音输入",
        ResultTitle => "语音识别结果",
        Copy => "复制",
        Close => "关闭",
        Copied => "已复制",
        CopiedFallback => "已复制到剪贴板（当前无可用输入焦点）",
        ErrNetwork => "网络错误：语音识别需要联网，请检查网络连接后重试",
        ErrMicPermission => "麦克风权限被拒绝：请在 Windows 设置中允许 AirSnip 使用麦克风",
        ErrMicBusy => "麦克风不可用：请检查麦克风是否被其他程序占用，或默认输入设备是否正常",
        ErrUnsupported => "当前 WebView2 运行时不支持语音识别（Web Speech API），无法使用语音输入",
        ErrInit => "语音服务启动失败：{reason}",
        ErrRecovery => "语音服务恢复失败：{reason}",
        ErrServiceEnded => "识别服务意外结束，请重试",
        ErrTimeout => "识别超时，请重试",
        ErrLanguage => "当前语音服务不支持所选识别语言",
        ErrUnknown => "语音识别失败：{code}",
    }
}
