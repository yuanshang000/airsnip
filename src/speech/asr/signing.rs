// SPDX-License-Identifier: GPL-3.0-only
//! vivo ASR 鉴权与 URL 构造（ADR 0080）：匿名 user_id、一次性 nonce、毫秒时间戳与 MD5 签名。
//! 签名只使用原始字段值；URL 编码只作用于最终 Query，绝不反向参与签名计算。
//! 本模块不打印完整 URL、APP_KEY 或签名。

use std::time::{SystemTime, UNIX_EPOCH};

use md5::{Digest, Md5};
use url::form_urlencoded::Serializer;

use super::error::AsrError;

pub const VIVO_ASR_URL: &str = "wss://aispeech.vivo.com.cn/asr/v2";
pub const VIVO_APP_ID: &str = "szz531vgefek1q39";
pub const VIVO_APP_KEY: &str = "zr9pz4ozxgagls7ngj362634jbnxhxtg";
pub const VIVO_PACKAGE: &str = "com.vivo.ai.ime";
pub const VIVO_SDK_VERSION: &str = "5.0.5.9";
pub const VIVO_CLIENT_VERSION: &str = "2.6.0.2302210";

// 原逆向协议已验证的兼容设备参数。AirSnip 是 Windows 程序，这些字段集中在此，
// 不把 Windows 系统信息冒充为 Android 设备信息。
pub const VIVO_DEVICE_MODEL: &str = "vivo Y35";
pub const VIVO_SYSTEM_VERSION: &str = "PD2230_A_13.0.15.8.W10.V000L1";
pub const VIVO_PRODUCT: &str = "PD2230";
pub const VIVO_ANDROID_VERSION: &str = "33";
pub const VIVO_NET_TYPE: &str = "1";

const NONCE_ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";

pub fn current_timestamp_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn random_bytes<const N: usize>() -> Result<[u8; N], AsrError> {
    let mut out = [0u8; N];
    getrandom::fill(&mut out).map_err(|e| AsrError::new("random", format!("getrandom: {e}")))?;
    Ok(out)
}

/// 每个安装实例复用同一个匿名 ID（32 位小写十六进制），不含任何真实设备标识。
pub fn random_user_id() -> Result<String, AsrError> {
    let bytes = random_bytes::<16>()?;
    Ok(hex_lower(&bytes))
}

pub fn valid_user_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 每次建立新识别会话都生成新的 16 位字母数字 nonce。
pub fn random_nonce() -> Result<String, AsrError> {
    let bytes = random_bytes::<16>()?;
    let mut out = String::with_capacity(16);
    for b in bytes {
        // 62 个字符；模偏差可忽略，但避免直接截断导致的轻微偏向。
        out.push(NONCE_ALPHABET[(b as usize) % NONCE_ALPHABET.len()] as char);
    }
    Ok(out)
}

/// 随机数字 request_id（9 位，首位非零），用于 started 与结果关联。
pub fn random_request_id() -> Result<String, AsrError> {
    let v = getrandom::u32().map_err(|e| AsrError::new("random", format!("getrandom: {e}")))?;
    Ok(format!("{}", 100_000_000 + (v % 900_000_000)))
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// vivo 签名：五个字段按 ASCII 升序排序，各自后接 `&`，末尾追加 `key=<APP_KEY>`，取 MD5 小写十六进制。
pub fn make_sign(user_id: &str, system_time: &str, nonce: &str) -> String {
    let mut fields = vec![
        format!("package={VIVO_PACKAGE}"),
        format!("nonce_str={nonce}"),
        format!("system_time={system_time}"),
        format!("appid={VIVO_APP_ID}"),
        format!("user_id={user_id}"),
    ];
    fields.sort();
    let mut raw = String::new();
    for field in fields {
        raw.push_str(&field);
        raw.push('&');
    }
    raw.push_str("key=");
    raw.push_str(VIVO_APP_KEY);
    let digest = Md5::digest(raw.as_bytes());
    hex_lower(&digest)
}

/// 构造最终 WSS URL：所有 Query 值统一 UTF-8 URL 编码；签名使用未编码原始值计算。
pub fn build_ws_url(user_id: &str, nonce: &str, system_time: &str) -> String {
    let sign = make_sign(user_id, system_time, nonce);
    let query = Serializer::new(String::new())
        .append_pair("model", VIVO_DEVICE_MODEL)
        .append_pair("system_version", VIVO_SYSTEM_VERSION)
        .append_pair("client_version", VIVO_CLIENT_VERSION)
        .append_pair("product", VIVO_PRODUCT)
        .append_pair("package", VIVO_PACKAGE)
        .append_pair("sdk_version", VIVO_SDK_VERSION)
        .append_pair("android_version", VIVO_ANDROID_VERSION)
        .append_pair("net_type", VIVO_NET_TYPE)
        .append_pair("system_time", system_time)
        .append_pair("user_id", user_id)
        .append_pair("asr", "1")
        .append_pair("tts", "0")
        .append_pair("nlu", "0")
        .append_pair("business_name", "")
        .append_pair("nonce_str", nonce)
        .append_pair("appid", VIVO_APP_ID)
        .append_pair("sign", &sign)
        .finish();
    format!("{VIVO_ASR_URL}?{query}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use url::Url;

    #[test]
    fn signature_matches_verified_protocol_sample() {
        let sign = make_sign("e97b8ebcdb1f463d91348b3cb1121848", "1798770180942", "CMsf2DFIsZLvzfJL");
        assert_eq!(sign, "cf923a7ccdadab1c658d1de7125d9e38");
    }

    #[test]
    fn signature_changes_with_time_nonce_and_user() {
        let base = make_sign("e97b8ebcdb1f463d91348b3cb1121848", "1798770180942", "CMsf2DFIsZLvzfJL");
        assert_ne!(
            base,
            make_sign("e97b8ebcdb1f463d91348b3cb1121848", "1798770180943", "CMsf2DFIsZLvzfJL"),
            "时间戳变化签名必须变化"
        );
        assert_ne!(
            base,
            make_sign("e97b8ebcdb1f463d91348b3cb1121848", "1798770180942", "CMsf2DFIsZLvzfJM"),
            "nonce 变化签名必须变化"
        );
        assert_ne!(
            base,
            make_sign("00000000000000000000000000000000", "1798770180942", "CMsf2DFIsZLvzfJL"),
            "user_id 变化签名必须变化"
        );
    }

    #[test]
    fn url_encodes_values_but_sign_uses_raw_values() {
        let user = "e97b8ebcdb1f463d91348b3cb1121848";
        let nonce = "CMsf2DFIsZLvzfJL";
        let ts = "1798770180942";
        let url = build_ws_url(user, nonce, ts);
        assert!(!url.contains(' '), "Query 不得含未编码空格");
        assert!(url.contains("model=vivo+Y35") || url.contains("model=vivo%20Y35"));
        assert!(!url.contains(VIVO_APP_KEY), "URL 不得包含 APP_KEY");
        let parsed = Url::parse(&url).expect("URL 应可解析");
        let pairs: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(pairs.get("model").map(String::as_str), Some(VIVO_DEVICE_MODEL));
        assert_eq!(pairs.get("business_name").map(String::as_str), Some(""));
        assert_eq!(pairs.get("user_id").map(String::as_str), Some(user));
        assert_eq!(pairs.get("nonce_str").map(String::as_str), Some(nonce));
        assert_eq!(pairs.get("system_time").map(String::as_str), Some(ts));
        assert_eq!(
            pairs.get("sign").map(String::as_str),
            Some(make_sign(user, ts, nonce).as_str())
        );
        assert_eq!(pairs.get("appid").map(String::as_str), Some(VIVO_APP_ID));
    }

    #[test]
    fn random_identifiers_have_expected_shape() {
        let id = random_user_id().unwrap();
        assert!(valid_user_id(&id));
        assert_eq!(id.len(), 32);
        let a = random_nonce().unwrap();
        let b = random_nonce().unwrap();
        assert_eq!(a.len(), 16);
        assert_eq!(b.len(), 16);
        assert_ne!(a, b, "必须使用安全随机源");
        assert!(a.bytes().all(|c| NONCE_ALPHABET.contains(&c)));
        let rid = random_request_id().unwrap();
        assert_eq!(rid.len(), 9);
        assert!(rid.bytes().all(|c| c.is_ascii_digit()));
        assert!(rid.as_bytes()[0] != b'0');
    }
}
