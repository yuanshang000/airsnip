// SPDX-License-Identifier: GPL-3.0-only
//! 原生语音识别子系统（ADR 0080）：vivo 在线 ASR 协议、签名、WebSocket 连接与错误模型。

pub mod connection;
pub mod doubao;
pub mod error;
pub mod protocol;
pub mod signing;
pub mod vivo;

pub use error::AsrError;
