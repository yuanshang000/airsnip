// SPDX-License-Identifier: GPL-3.0-only
//! 音声入力の文言：日本語（ADR 0080）。

use crate::i18n::SpeechKey;

pub(in crate::i18n) fn speech(k: SpeechKey) -> &'static str {
    use SpeechKey::*;
    match k {
        SettingsProvider => "音声サービス",
        ProviderVivo => "vivo",
        ProviderDoubao => "豆包入力法",
        ConsentDoubao => {
            "豆包入力法はオンライン音声認識を使用します。オフラインではありません。\n\n• 認識中のマイク音声は豆包のサービスに送信されます\n• ショートカットをもう一度押すと録音を停止します\n• ランダムな匿名インストール ID で認証情報を取得し、ログインは不要です\n• 音声翻訳を明示的に使う場合、認識テキストのみを選択した翻訳サービスに送信します\n• エラー時に自動でサービスを切り替えたり録音を再送したりしません\n\n豆包のオンライン認識とマイクの使用を許可しますか？"
        }
        ErrToken => "認識用の認証情報を取得できません。接続を確認してください",
        ErrEncoding => "音声エンコードまたは送信キューに失敗しました。録音し直してください",
        ErrSegments => "音声区間を安全に結合できません。短く分けて録音し直してください",
        ChannelError => "{provider}：{error}",
        ManualSwitch => "設定で音声認識サービスを手動で切り替え、録音し直せます",
        SettingsEnable => "音声入力を有効化",
        SettingsAutoSubmit => "自動で入力する",
        SettingsPreview => "リアルタイム表示",
        SettingsFloating => "結果をポップアップ",
        SettingsTranslateLang => "音声翻訳先",
        SettingsMode => "音声入力モード",
        SettingsModeToggle => "押して開始 / もう一度押して停止",
        SettingsLanguage => "認識言語",
        SettingsLanguageZhCn => "簡体字中国語（標準語）",
        SettingsSummaryLabel => "音声モードと言語",
        SettingsSummaryValue => "押して開始 / もう一度押して停止 · 簡体字中国語",
        HotkeySpeech => "音声入力",
        ConsentTitle => "音声入力を有効にする",
        ConsentBody => {
            "音声入力は vivo のオンライン音声認識サービスを利用します。\n\n• インターネット接続が必要で、音声は vivo のオンライン音声認識サービスに送信されます（オフライン・ローカル認識ではありません）\n• マイクはショートカットを押して認識を開始している間だけ使用し、もう一度押すと停止します\n• 音声翻訳を使用すると、認識されたテキストは設定済みのオンライン翻訳サービスに送信されます\n• AirSnip にマイクの使用許可が必要です\n• 設定からいつでも無効にできます\n\n有効にしますか？"
        }
        Starting => "音声認識を起動しています…",
        Listening => "聞き取り中… もう一度押すと終了します",
        Processing => "認識を完了しています…",
        Translating => "翻訳中…",
        TranslateFailed => "翻訳に失敗しました。ネットワークまたは翻訳設定を確認してください。",
        Done => "入力しました",
        NoSpeech => "音声を検出できませんでした",
        NotReady => "音声サービスを初期化中です。しばらくお待ちください…",
        FailedHint => "音声サービスを利用できません。設定で音声入力をオフにしてから再度オンにしてください。",
        ResultTitle => "音声認識の結果",
        Copy => "コピー",
        Close => "閉じる",
        Copied => "コピーしました",
        CopiedFallback => "クリップボードにコピーしました（入力可能なフォーカスがありません）",
        ErrNetwork => {
            "ネットワークエラー：音声認識にはインターネット接続が必要です。接続を確認して再試行してください。"
        }
        ErrConnectTimeout => {
            "音声認識サービスへの接続がタイムアウトしました。ネットワークを確認して再試行してください。"
        }
        ErrTls => "安全な接続を確立できませんでした。システム時刻とネットワーク環境を確認して再試行してください。",
        ErrFinalTimeout => "認識結果の待機がタイムアウトしました。もう一度お試しください。",
        ErrProtocol => "音声認識サービスから解釈できない応答が返されました。しばらくしてから再試行してください。",
        ErrMicPermission => "マイクの権限が拒否されました：Windows の設定で AirSnip にマイクの使用を許可してください。",
        ErrMicBusy => {
            "マイクを利用できません：他のアプリが使用していないか、既定の入力デバイスが正常か確認してください。"
        }
        ErrUnsupported => "このデバイスまたはシステムは音声入力に必要な音声キャプチャに対応していません。",
        ErrInit => "音声サービスの起動に失敗しました：{reason}",
        ErrServiceEnded => "認識サービスが予期せず終了しました。もう一度お試しください。",
        ErrTimeout => "認識がタイムアウトしました。もう一度お試しください。",
        ErrLanguage => "音声サービスは選択した認識言語に対応していません。",
        ErrUnknown => "音声認識に失敗しました：{code}",
    }
}
