// SPDX-License-Identifier: GPL-3.0-only
//! 语音输入文案：简体中文（ADR 0080）。

use crate::i18n::SpeechKey;

pub(in crate::i18n) fn speech(k: SpeechKey) -> &'static str {
    use SpeechKey::*;
    match k {
        SettingsEnable => "启用语音输入",
        SettingsProvider => "识别渠道",
        ProviderVivo => "vivo",
        ProviderDoubao => "豆包输入法",
        ConsentDoubao => {
            "豆包输入法在线语音识别需要联网，并非离线识别。\n\n• 开始识别时，麦克风音频会发送至豆包在线识别服务\n• 仅在本轮识别期间采集麦克风，再按一次热键停止\n• 使用随机匿名安装标识申请凭据，无需登录\n• 主动使用语音翻译时，仅识别出的文字发送至当前翻译服务\n• 失败不会自动换渠道或转发录音，可在设置中手动切换\n\n是否同意使用豆包在线识别及麦克风？"
        }
        ErrToken => "获取在线识别凭据失败，请检查网络后重试",
        ErrEncoding => "音频编码或发送队列异常，请重新录音",
        ErrSegments => "收到无法安全合并的语音分段，请分段重新录音",
        ChannelError => "{provider}：{error}",
        ManualSwitch => "可在设置中手动切换语音渠道，然后重新录音",
        SettingsAutoSubmit => "自动提交结果",
        SettingsPreview => "实时识别预览",
        SettingsFloating => "无焦点悬浮窗",
        SettingsTranslateLang => "语音翻译到",
        SettingsMode => "语音输入模式",
        SettingsModeToggle => "按一下开始 / 再按停止",
        SettingsLanguage => "识别语言",
        SettingsLanguageZhCn => "简体中文（普通话）",
        SettingsSummaryLabel => "语音模式与识别语言",
        SettingsSummaryValue => "按一下开始 / 再按停止 · 简体中文",
        HotkeySpeech => "语音输入",
        ConsentTitle => "启用语音输入",
        ConsentBody => {
            "语音输入使用 vivo 在线语音识别服务：\n\n• 需要联网，音频会发送至 vivo 在线语音识别服务，并非离线或本地识别\n• 仅在按下快捷键开始识别期间采集麦克风，再次按下即停止\n• 使用语音翻译时，识别出的文字会发送至当前配置的在线翻译服务\n• 需要允许 AirSnip 使用麦克风\n• 可随时在设置中关闭\n\n是否启用？"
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
        ErrConnectTimeout => "连接语音识别服务超时，请检查网络后重试",
        ErrTls => "无法建立安全连接，请检查系统时间与网络环境后重试",
        ErrFinalTimeout => "等待识别结果超时，请重试",
        ErrProtocol => "语音识别服务返回了无法识别的响应，请稍后重试",
        ErrMicPermission => "麦克风权限被拒绝：请在 Windows 设置中允许 AirSnip 使用麦克风",
        ErrMicBusy => "麦克风不可用：请检查麦克风是否被其他程序占用，或默认输入设备是否正常",
        ErrUnsupported => "当前设备或系统不支持语音输入所需的音频采集能力",
        ErrInit => "语音服务启动失败：{reason}",
        ErrServiceEnded => "识别服务意外结束，请重试",
        ErrTimeout => "识别超时，请重试",
        ErrLanguage => "当前语音服务不支持所选识别语言",
        ErrUnknown => "语音识别失败：{code}",
    }
}
