// SPDX-License-Identifier: GPL-3.0-only
//! 朗读（TTS，ADR 0074）：使用 Windows 内置 SAPI（ISpVoice）异步朗读，不引入新依赖、
//! 不写临时文件、不外发文本；独立常驻线程串行处理朗读 / 停止命令。

use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use windows::Win32::Media::Speech::ISpVoice;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::{GUID, PCWSTR};

/// CLSID_SpVoice（SAPI 5）。
const CLSID_SP_VOICE: GUID = GUID::from_u128(0x96749377_3391_11d2_9ee3_00c04f797396);
/// SVSFlagsAsync | SVSFPurgeBeforeSpeak。
const SPEAK_ASYNC_PURGE: u32 = 0x1 | 0x2;
/// SVSFPurgeBeforeSpeak（空文本 + purge 用于停止当前朗读）。
const SPEAK_PURGE: u32 = 0x2;

enum Cmd {
    Speak(String),
    Stop,
}

static TX: OnceLock<Option<Sender<Cmd>>> = OnceLock::new();

fn sender() -> Option<&'static Sender<Cmd>> {
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Cmd>();
        std::thread::Builder::new()
            .name("airsnip-selection-tts".into())
            .spawn(move || worker(rx))
            .ok()
            .map(|_| tx)
    })
    .as_ref()
}

fn worker(rx: std::sync::mpsc::Receiver<Cmd>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let voice: Option<ISpVoice> = unsafe { CoCreateInstance(&CLSID_SP_VOICE, None, CLSCTX_ALL) }.ok();
    while let Ok(cmd) = rx.recv() {
        let Some(v) = voice.as_ref() else {
            continue;
        };
        match cmd {
            Cmd::Speak(text) => {
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                if wide.len() > 1 {
                    unsafe {
                        let _ = v.Speak(PCWSTR(wide.as_ptr()), SPEAK_ASYNC_PURGE, None);
                    }
                }
            }
            Cmd::Stop => unsafe {
                let _ = v.Speak(PCWSTR::null(), SPEAK_PURGE, None);
            },
        }
    }
    drop(voice);
    unsafe {
        windows::Win32::System::Com::CoUninitialize();
    }
}

/// 朗读给定文本（会先停止上一段）。
pub(super) fn speak(text: &str) {
    if text.trim().is_empty() {
        return;
    }
    if let Some(tx) = sender() {
        let _ = tx.send(Cmd::Speak(text.to_string()));
    }
}

/// 停止当前朗读。
pub(super) fn stop() {
    if let Some(Some(tx)) = TX.get() {
        let _ = tx.send(Cmd::Stop);
    }
}
