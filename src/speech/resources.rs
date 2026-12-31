// SPDX-License-Identifier: GPL-3.0-only
//! 内嵌语音页面资源（ADR 0072）：编译期嵌入，启动时仅在内容变化时写到配置目录
//! `speech/`，供 WebView2 虚拟主机映射读取（页面只加载本地受信任资源）。

use std::path::PathBuf;

use crate::settings::Config;

/// `(文件名, 内容)`：与 `src/resources/speech/` 一一对应。
const FILES: [(&str, &str); 3] = [
    ("index.html", include_str!("../resources/speech/index.html")),
    ("speech.css", include_str!("../resources/speech/speech.css")),
    ("speech.js", include_str!("../resources/speech/speech.js")),
];

/// WebView2 用户数据目录（便携配置目录下，独立于其它 WebView2 应用）。
pub fn profile_dir() -> PathBuf {
    Config::config_dir().join("speech-webview2")
}

/// 确保本地页面目录存在且内容最新，返回目录路径。
pub fn ensure_web_dir() -> Result<PathBuf, String> {
    let dir = Config::config_dir().join("speech");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create speech resource dir: {e}"))?;
    for (name, body) in FILES {
        let path = dir.join(name);
        let same = std::fs::read_to_string(&path).map(|cur| cur == body).unwrap_or(false);
        if !same {
            std::fs::write(&path, body).map_err(|e| format!("write {name}: {e}"))?;
        }
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_page_is_self_contained_and_trusted() {
        let html = FILES[0].1;
        assert!(html.contains("speech.js"));
        let js = FILES[2].1;
        assert!(js.contains("webkitSpeechRecognition"));
        assert!(js.contains("READY"));
        assert!(js.contains("maxAlternatives = 1"));
        assert!(js.contains("zh-CN"));
        assert!(!js.contains("http://"), "页面不得引用明文外部资源");
        assert!(!js.contains("https://"), "页面不得引用外部网络资源");
        assert!(!js.contains("keydown"), "页面不得监听全局键盘事件");
        assert!(!js.contains("SendInput"), "页面不得模拟键盘");
    }

    #[test]
    fn resources_are_non_empty() {
        for (name, body) in FILES {
            assert!(!body.trim().is_empty(), "{name} 不得为空");
            assert!(
                body.contains("SPDX-License-Identifier: GPL-3.0-only"),
                "{name} 缺协议头"
            );
        }
    }
}
