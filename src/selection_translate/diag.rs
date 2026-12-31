// SPDX-License-Identifier: GPL-3.0-only
//! 划词诊断日志（仅排障用，设置环境变量 `AIRSNIP_SEL_DEBUG` 才写）。
//!
//! 只记录事件流、布尔值与耗时；**绝不**记录选中文本、译文、剪贴板内容或密码。

use std::io::Write;

pub(super) fn log(msg: &str) {
    if !enabled() {
        return;
    }
    let dir = std::env::temp_dir().join("airsnip");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("selection-debug.log"))
    {
        let _ = writeln!(f, "{msg}");
    }
}

pub(super) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("AIRSNIP_SEL_DEBUG").is_some())
}
