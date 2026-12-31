// SPDX-License-Identifier: GPL-3.0-only
//! Google 人工验证识别（ADR 0079）：`/sorry` 重定向、异常流量 HTML 与验证地址校验。
//!
//! 只做分类与脱敏日志：不跟随重定向、不解析 / 破解验证码、不读取浏览器 Cookie；
//! 验证地址仅保存在内存，供用户主动点击按钮时打开浏览器。

use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// 最近一次检测到的 Google 验证地址（仅内存，供用户主动打开浏览器）。
static VERIFY_URL: Mutex<Option<String>> = Mutex::new(None);
/// 用户是否在验证后主动重试过（决定是否记录重试结果）。
static RETRY_PENDING: AtomicBool = AtomicBool::new(false);
/// 最近一次用户重试是否仍被验证拦截（界面据此提示「浏览器验证未恢复」）。
static LAST_RETRY_FAILED: AtomicBool = AtomicBool::new(false);
/// 地址长度上限：避免异常响应撑大内存。
const MAX_URL_LEN: usize = 2048;
/// 没有记录到具体地址时的固定验证入口（Google 官方 `/sorry`）。
const FALLBACK_URL: &str = "https://www.google.com/sorry/index";
/// 诊断日志文件名（与长截图日志同在 `%TEMP%\airsnip\`）与体积上限。
const LOG_NAME: &str = "airsnip-google-translate.log";
const MAX_LOG_BYTES: u64 = 512 * 1024;

/// 脱敏诊断输出：只含状态码 / 事件名，不含地址、原文、译文或密钥；测试里不写。
fn diag(line: &str) {
    eprintln!("[GoogleTranslate] {line}");
    if !crate::longshot::debug::enabled() {
        return;
    }
    let path = crate::longshot::debug::log_dir().join(LOG_NAME);
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[GoogleTranslate] {line}");
    }
}

/// 重定向目标是否为 Google 的 `/sorry` 验证页（仅 https 且为 Google 官方域名）。
pub fn is_verification_location(location: &str) -> bool {
    let Some((host, path)) = split_https(location) else {
        return false;
    };
    is_google_host(host) && is_sorry_path(path)
}

fn split_https(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("HTTPS://"))?;
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('#') {
        return None;
    }
    let host = authority.split(':').next()?;
    (!host.is_empty()).then_some((host, path))
}

fn is_google_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    lower == "google.com" || lower.ends_with(".google.com")
}

fn is_sorry_path(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/sorry") else {
        return false;
    };
    rest.is_empty() || rest.starts_with('/') || rest.starts_with('?')
}

/// 200 响应却是 Google 异常流量 / 验证页 HTML 时识别为验证拦截。
/// 必须以 `'<'` 开头，正常翻译响应（JSON）不会被误判。
pub fn looks_like_verification_html(body: &[u8]) -> bool {
    let start = body.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(body.len());
    if body.get(start) != Some(&b'<') {
        return false;
    }
    let head = &body[start..body.len().min(start + 64 * 1024)];
    let text = String::from_utf8_lossy(head).to_ascii_lowercase();
    if text.contains("google.com/sorry") {
        return true;
    }
    text.contains("unusual traffic") && text.contains("google")
}

/// 记录内存中的验证地址；只接受 Google `/sorry` 地址，非法值不覆盖已有记录。
pub fn remember_url(location: Option<&str>) {
    let Some(next) = location
        .filter(|url| url.len() <= MAX_URL_LEN && is_verification_location(url))
        .map(str::to_string)
    else {
        return;
    };
    if let Ok(mut slot) = VERIFY_URL.lock() {
        *slot = Some(next);
    }
}

/// 窗口关闭时清理内存中的验证地址与重试状态（不保留任何持久化数据）。
pub fn reset() {
    if let Ok(mut slot) = VERIFY_URL.lock() {
        *slot = None;
    }
    RETRY_PENDING.store(false, Ordering::Release);
    LAST_RETRY_FAILED.store(false, Ordering::Release);
}

/// 当前可打开的验证地址：优先 Google 返回的地址，其次固定 `/sorry` 入口。
pub fn verification_url() -> String {
    current_url()
        .filter(|url| is_verification_location(url))
        .unwrap_or_else(|| FALLBACK_URL.to_string())
}

fn current_url() -> Option<String> {
    VERIFY_URL.lock().ok().and_then(|slot| slot.clone())
}

/// 脱敏诊断日志：只记录状态码与识别结果，不含 URL、原文、译文或密钥。
pub fn log_status(status: u16, detected: bool) {
    diag(&format!("status={status}"));
    if detected {
        diag("error=VerificationRequired");
    }
}

pub fn log_browser_opened(opened: bool) {
    diag(&format!("browser_opened={opened}"));
}

/// 用户点击「重新尝试」：只记录一次意图，不自动重试。
pub fn mark_retry() {
    RETRY_PENDING.store(true, Ordering::Release);
    LAST_RETRY_FAILED.store(false, Ordering::Release);
    diag("retry=user_initiated");
}

/// 本次重试根本没发出去（源文本缺失等）：清掉待记录标记，不伪造失败结果。
pub fn abort_retry() {
    RETRY_PENDING.store(false, Ordering::Release);
}

/// 最近一次用户重试是否仍然失败（用于把提示从「去验证」换成「验证未恢复」）。
pub fn last_retry_failed() -> bool {
    LAST_RETRY_FAILED.load(Ordering::Acquire)
}

/// 请求完成时记录本次用户重试的结果（没有待记录的重试则什么也不做）。
pub fn log_retry_result(success: bool) {
    if RETRY_PENDING.swap(false, Ordering::AcqRel) {
        LAST_RETRY_FAILED.store(!success, Ordering::Release);
        let result = if success { "success" } else { "failure" };
        diag(&format!("retry_result={result}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_sorry_redirects_are_verification() {
        assert!(is_verification_location(
            "https://www.google.com/sorry/index?continue=x"
        ));
        assert!(is_verification_location("https://google.com/sorry/"));
        assert!(is_verification_location("https://consent.google.com/sorry?x=1"));
    }

    #[test]
    fn other_redirects_are_not_verification() {
        assert!(!is_verification_location("http://www.google.com/sorry/index"));
        assert!(!is_verification_location("https://evil.example/sorry/index"));
        assert!(!is_verification_location("https://evilgoogle.com/sorry/index"));
        assert!(!is_verification_location("https://www.google.com/translate_a/t"));
        assert!(!is_verification_location("https://www.google.com/sorryful"));
        assert!(!is_verification_location("not a url"));
    }

    #[test]
    fn html_markers_are_detected_without_breaking_json() {
        assert!(looks_like_verification_html(
            b"<!doctype html><title>https://www.google.com/sorry/index</title>"
        ));
        assert!(looks_like_verification_html(
            b"<html><body>Our systems have detected unusual traffic from your network. Google</body></html>"
        ));
        assert!(!looks_like_verification_html(br#"[[["hello","hi"]]]"#));
        assert!(!looks_like_verification_html(b""));
    }

    #[test]
    fn only_google_sorry_urls_are_remembered() {
        reset();
        remember_url(Some("https://www.google.com/sorry/index?q=1"));
        assert_eq!(verification_url(), "https://www.google.com/sorry/index?q=1");
        remember_url(Some("https://evil.example/sorry"));
        assert_eq!(verification_url(), "https://www.google.com/sorry/index?q=1");
        reset();
        remember_url(Some("https://evil.example/sorry"));
        assert_eq!(verification_url(), FALLBACK_URL);
    }
}
