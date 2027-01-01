// SPDX-License-Identifier: GPL-3.0-only
//! 常驻式语音输入模块（ADR 0080）：独立 STA 宿主线程只负责热键、状态窗/结果窗与超时兜底；
//! 每次识别在会话工作线程内完成原生 WASAPI 采集与 vivo 在线 ASR WebSocket 通信，不常驻浏览器、
//! 不常驻音频设备；仅在用户按一下快捷键开始识别期间采集麦克风，再按一下停止。

pub mod asr;
pub mod audio;
pub mod config;
mod diag;
mod host;
mod input;
mod layered;
mod result;
pub mod session;
mod state;
mod status;

pub use config::{SpeechLanguage, SpeechMode, SpeechSettings};

use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, PostThreadMessageW, WM_APP};

/// 宿主 → 主窗口：语音服务致命错误（初始化/恢复失败），主线程弹明确提示。
pub const WM_SPEECH_FATAL: u32 = WM_APP + 12;

static FATAL: Mutex<Option<String>> = Mutex::new(None);

/// 宿主线程报告致命错误并通知主窗口。
pub(crate) fn report_fatal(main_hwnd: HWND, text: &str) {
    if let Ok(mut g) = FATAL.lock() {
        *g = Some(text.to_string());
    }
    unsafe {
        let _ = PostMessageW(Some(main_hwnd), WM_SPEECH_FATAL, WPARAM(0), LPARAM(0));
    }
}

/// 主窗口取出待显示的致命错误文本。
pub fn take_fatal() -> Option<String> {
    FATAL.lock().ok().and_then(|mut g| g.take())
}

/// 主线程 → 宿主线程命令。
pub(super) enum Cmd {
    /// 语音输入 / 语音翻译热键按下（`true` = 翻译模式）。
    HotkeyDown(bool),
    /// 更新运行期配置与两个语音热键（虚拟键 + 修饰位）。
    Config(SpeechSettings, u32, u32, u32, u32),
    /// 系统休眠唤醒：放弃当前轮并停麦克风。
    PowerResume,
    Shutdown,
}

/// 宿主线程启动后回报的信息。
pub(super) struct StartupInfo {
    pub thread_id: u32,
}

/// 语音服务句柄（主线程持有）。`Drop` 会等待宿主线程停止当前识别、释放麦克风与网络连接后再返回。
pub struct Speech {
    tx: Sender<Cmd>,
    tid: u32,
    handle: Option<JoinHandle<()>>,
}

impl Speech {
    /// 启动唯一宿主线程（常驻空壳，不创建任何浏览器或音频设备）。
    pub fn start(
        main_hwnd: HWND,
        hinstance: windows::Win32::Foundation::HINSTANCE,
        cfg: SpeechSettings,
        key: u32,
        mods: u32,
        translate_key: u32,
        translate_mods: u32,
    ) -> Option<Self> {
        let (tx, rx) = channel();
        let (stx, srx) = channel();
        let main_raw = main_hwnd.0 as isize;
        let hinst_raw = hinstance.0 as isize;
        let handle = std::thread::Builder::new()
            .name("airsnip-speech".into())
            .spawn(move || {
                let main_hwnd = windows::Win32::Foundation::HWND(main_raw as *mut core::ffi::c_void);
                let hinstance = windows::Win32::Foundation::HINSTANCE(hinst_raw as *mut core::ffi::c_void);
                host::Host::run(
                    rx,
                    main_hwnd,
                    hinstance,
                    cfg,
                    key,
                    mods,
                    translate_key,
                    translate_mods,
                    stx,
                )
            })
            .ok()?;
        let info = srx.recv_timeout(Duration::from_secs(3)).ok()?;
        diag::log("manager", &format!("started tid={}", info.thread_id));
        Some(Self {
            tx,
            tid: info.thread_id,
            handle: Some(handle),
        })
    }

    fn post(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.tid, host::WM_SPEECH_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn hotkey_down(&self) {
        self.post(Cmd::HotkeyDown(false));
    }

    /// 语音翻译热键：与语音输入相同的切换式语义，识别结束后翻译并显示结果。
    pub fn hotkey_translate_down(&self) {
        self.post(Cmd::HotkeyDown(true));
    }

    pub fn update(&self, cfg: SpeechSettings, key: u32, mods: u32, translate_key: u32, translate_mods: u32) {
        self.post(Cmd::Config(cfg, key, mods, translate_key, translate_mods));
    }

    pub fn power_resume(&self) {
        self.post(Cmd::PowerResume);
    }

    /// 显式关闭：通知宿主取消/结束当前会话并等待线程结束（退出路径）。
    pub fn shutdown(mut self) {
        self.post(Cmd::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            self.post(Cmd::Shutdown);
            let _ = h.join();
        }
    }
}
