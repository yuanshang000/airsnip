// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-004：匿名 token 的受限解析及进程内保守缓存；JWT 不作修改、不落盘、不打印。

use super::{APP_KEY, interrupt::Interrupt, net::Request};
use crate::speech::{asr::AsrError, config::task_id};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

struct Cached {
    did: String,
    token: String,
    acquired: u64,
    expires: u64,
}
static CACHE: Mutex<Option<Cached>> = Mutex::new(None);

fn now() -> Result<u64, AsrError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(|_| failure("invalid system clock"))
}

pub fn get(did: &str, interrupt: &Interrupt) -> Result<String, AsrError> {
    let current = now()?;
    if let Some(cache) = CACHE.lock().unwrap_or_else(|poison| poison.into_inner()).as_ref()
        && reusable(cache, did, current)
    {
        return Ok(cache.token.clone());
    }
    let request = Request::new("https://ime.oceancloudapi.com/api/v1/user/get_config", true, interrupt)
        .map_err(|_| failure("token connection failed"))?;
    let body = serde_json::json!({ "sami_app_key": APP_KEY, "uid": "0", "did": did, "app_name": "oime", "app_version": "1.5.13", "sdk_version": "", "platform": "android", "experience_improve": false });
    let headers = format!(
        "Content-Type: application/json\r\napp_version: 1.5.13\r\napp_id: 401734\r\nos_type: Android\r\nX-Api-Resource-Id: asr.user.context\r\nX-Api-App-Key: {APP_KEY}\r\nX-Api-Token: \r\nX-Api-Request-Id: {}\r\nX-Api-Sequence: -1\r\nUser-Agent: okhttp/3.12.1\r\n",
        task_id()?
    );
    let response = request
        .post(
            &headers,
            &serde_json::to_vec(&body).map_err(|_| failure("token request encoding"))?,
        )
        .map_err(|error| failure(&error.detail))?;
    let token = parse(&response)?;
    let acquired = now()?;
    let expires = expiry(&token).unwrap_or(0);
    let mut cache = CACHE.lock().unwrap_or_else(|poison| poison.into_inner());
    *cache = if expires > acquired.saturating_add(600) {
        Some(Cached {
            did: did.into(),
            token: token.clone(),
            acquired,
            expires,
        })
    } else {
        None
    };
    Ok(token)
}

fn failure(detail: &str) -> AsrError {
    AsrError::new("token", detail)
}

fn reusable(cache: &Cached, did: &str, current: u64) -> bool {
    cache.did == did && current >= cache.acquired && cache.expires.saturating_sub(current) > 600
}

fn parse(bytes: &[u8]) -> Result<String, AsrError> {
    let value: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| failure("invalid token response"))?;
    for key in ["Code", "code"] {
        if let Some(code) = value.get(key) {
            let code = code.as_i64().ok_or_else(|| failure("invalid token status"))?;
            if code != 0 {
                return Err(failure(&format!("token business code {code}")));
            }
        }
    }
    let token = value
        .pointer("/Data/sami_token")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty())
        .or_else(|| value.pointer("/data/sami_token").and_then(|value| value.as_str()))
        .filter(|value| !value.is_empty() && value.len() <= 16_384 && !value.chars().any(char::is_whitespace))
        .ok_or_else(|| failure("missing or invalid token"))?;
    Ok(token.into())
}

fn expiry(token: &str) -> Option<u64> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload).ok()?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    value.get("exp")?.as_u64()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_case_and_business_errors_are_safe() {
        for section in ["Data", "data"] {
            let response = serde_json::json!({ section: { "sami_token": "opaque.jwt.value" }, "Code": 0 });
            assert_eq!(
                parse(&serde_json::to_vec(&response).unwrap()).unwrap(),
                "opaque.jwt.value"
            );
        }
        let error = parse(br#"{"Code":401,"Msg":"secret jwt and did"}"#).unwrap_err();
        assert_eq!(error.detail, "token business code 401");
        assert!(parse(br#"{"Data":{}}"#).is_err());
        assert!(parse(br#"{"Code":"bad"}"#).is_err());
    }

    #[test]
    fn cache_is_conservative_about_expiry_clock_and_identity() {
        let cache = Cached {
            did: "installation".into(),
            token: "opaque".into(),
            acquired: 1000,
            expires: 3000,
        };
        assert!(reusable(&cache, "installation", 2000));
        assert!(!reusable(&cache, "installation", 2400));
        assert!(!reusable(&cache, "installation", 999));
        assert!(!reusable(&cache, "other", 2000));
        assert_eq!(expiry("not.jwt"), None);
        let payload = URL_SAFE_NO_PAD.encode(br#"{"exp":3000}"#);
        assert_eq!(expiry(&format!("header.{payload}.signature")), Some(3000));
    }
}
