// SPDX-License-Identifier: GPL-3.0-only
//! 语音模块轻量日志（ADR 0072）：仅在关键事件（状态切换、错误、会话结束、内存采样）追加，
//! 不做定时写盘；文件位于 `%TEMP%\airsnip\speech.log`，超过 4 MB 轮转为 `.old`。

use std::io::Write;
use std::path::PathBuf;

const MAX_BYTES: u64 = 4 * 1024 * 1024;

fn log_path() -> PathBuf {
    std::env::temp_dir().join("airsnip").join("speech.log")
}

/// 追加一行日志（失败静默忽略，不影响主流程）。
pub fn log(event: &str, detail: &str) {
    if std::env::var_os("AIRSNIP_DEBUG").is_some() {
        eprintln!("[speech] {event} {detail}");
    }
    let path = log_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.len() > MAX_BYTES
    {
        let old = path.with_extension("log.old");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{ts} {event} {detail}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_path_is_under_temp_airsnip() {
        let p = log_path();
        assert!(p.ends_with("airsnip/speech.log") || p.ends_with("airsnip\\speech.log"));
    }
}
