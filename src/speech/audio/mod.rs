// SPDX-License-Identifier: GPL-3.0-only
//! 原生麦克风采集（ADR 0080）：WASAPI（经 cpal）→ 单声道 16kHz s16le PCM → 有界队列。
//! 仅在识别会话期间打开设备，会话结束立即释放。

pub mod capture;
pub mod format;
pub mod resample;

pub use capture::{AudioCapture, AudioSink, AudioSource, bounded_queue};
