// SPDX-License-Identifier: GPL-3.0-only
//! 翻译后台任务（ADR 0069）：请求在线程中执行，结果通过通道回传。
//! 超时/取消会置位令牌并中断底层 WinHTTP 请求（见 `winhttp` 的取消钩子）。

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;

use super::{TranslateError, TranslationRequest, TranslationResult};

/// 带类型化错误与取消令牌的翻译后端（同步实现，由 `run_with_timeout` 在后台线程调用）。
pub trait TranslationBackend: Send + Sync {
    fn translate(
        &self,
        request: &TranslationRequest,
        api_key: &str,
        token: &TranslationToken,
    ) -> Result<TranslationResult, TranslateError>;
}

/// 在后台线程执行一次带总超时与取消的翻译。超时或取消后底层令牌被置位，迟到结果不返回。
pub fn run_with_timeout(
    backend: Arc<dyn TranslationBackend>,
    request: TranslationRequest,
    api_key: String,
    token: TranslationToken,
    timeout: std::time::Duration,
) -> Result<TranslationResult, TranslateError> {
    if token.is_cancelled() {
        return Err(TranslateError::Cancelled);
    }
    let worker_token = token.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("airsnip-translation-request".into())
        .spawn(move || {
            let result = if worker_token.is_cancelled() {
                Err(TranslateError::Cancelled)
            } else {
                backend.translate(&request, &api_key, &worker_token)
            };
            let _ = tx.send(result);
        })
        .map_err(|_| TranslateError::Network)?;
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            token.cancel();
            Err(TranslateError::Timeout)
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(TranslateError::Network),
    }
}

#[derive(Clone, Default)]
pub struct TranslationToken(Arc<AtomicBool>);

impl TranslationToken {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}
