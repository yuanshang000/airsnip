// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-005：方案 B 参数来自用户提供的 pc_asr.py；Android 字段仅为协议兼容常量。

use crate::speech::asr::AsrError;

pub fn url(did: &str) -> Result<String, AsrError> {
    let mut url = url::Url::parse("wss://frontier-audio-ime-ws.doubao.com/api/v1/ws")
        .map_err(|_| AsrError::network("invalid ASR endpoint"))?;
    url.query_pairs_mut().extend_pairs([
        ("aid", "401734"),
        ("app_name", "oime"),
        ("channel", "official"),
        ("device_platform", "android"),
        ("device_type", "PC"),
        ("did", did),
        ("forwarded", ""),
        ("iid", did),
        ("install_id", did),
        ("mobile", ""),
        ("os_version", "13"),
        ("target", ""),
        ("update_version_code", "100513012"),
        ("user_agent", ""),
        ("vendor_brand", "PC"),
        ("version_code", "100513012"),
        ("version_name", "1.5.13"),
    ]);
    Ok(url.into())
}

pub const HEADERS: &str = "proto-version: v2\r\nsdk-version: 2\r\npragma: no-cache\r\ncache-control: no-cache\r\nx-custom-keepalive: true\r\naccept-encoding: gzip, deflate\r\nuser-agent: pc-asr/1.0 (Cronet/TTNetVersion:f264ad78)\r\n";

pub fn session(did: &str) -> String {
    serde_json::json!({
        "audio_info": { "channel": 1, "format": "speech_opus", "sample_rate": 16000 },
        "enable_punctuation": true, "enable_speech_rejection": false,
        "extra": {
            "app_name": "oime", "app_version": "1.5.13", "asr_params": "{}", "context": "",
            "ddc_mode": 1, "deep_text_format": 0, "deep_text_format_v2": 0, "deep_text_param": "",
            "did": did, "disable_user_words": true, "enable_asr_threepass": 1, "enable_asr_twopass": 1,
            "enable_print_chinese": 0, "format_space_at_newline": 1, "input_mode": "pinyin",
            "join_user_experience_improve_program": 0, "last_uid": "", "os": "Android", "os_version": "13",
            "retry_server_code": [], "s2a_send_commands": [], "s2a_send_enable": false,
            "show_punc_type": 1, "use_twopass_retry": 1
        }
    })
    .to_string()
}
