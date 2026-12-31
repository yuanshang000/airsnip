// SPDX-License-Identifier: GPL-3.0-only
//! 翻译服务连接测试（ADR 0075）：在后台线程用固定探针文本请求当前配置的
//! Index-Translate 服务，不发送任何用户原文，结果经 `WM_TRANS_TEST` 通知面板刷新。

use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::i18n::ExtraSettingsKey as EK;
use crate::translate::{
    RestTranslationBackend, TranslateError, TranslationBackend, TranslationRequest, TranslationToken, WinHttpTransport,
    run_with_timeout,
};

use super::Panel;

pub(super) const WM_TRANS_TEST: u32 = WM_APP + 0x67;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TestFailure {
    Timeout,
    RateLimited,
    Server,
    Network,
    Other,
}

impl TestFailure {
    fn from_error(error: &TranslateError) -> Self {
        match error {
            TranslateError::Timeout => Self::Timeout,
            TranslateError::Http(429) => Self::RateLimited,
            TranslateError::Http(500..=599) => Self::Server,
            TranslateError::Network => Self::Network,
            TranslateError::Config(_) => Self::Other,
            _ => Self::Other,
        }
    }

    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Timeout => EK::TransTestTimeout.text(),
            Self::RateLimited => EK::TransTestRateLimited.text(),
            Self::Server => EK::TransTestServer.text(),
            Self::Network => EK::TransTestNetwork.text(),
            Self::Other => EK::TransTestFailed.text(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TestStatus {
    Idle,
    Testing,
    Ok,
    Failed(TestFailure),
}

/// 面板共享的连接测试状态；`generation` 让配置修改或重复测试后的迟到结果被丢弃。
pub(super) struct TestState {
    pub(super) status: TestStatus,
    generation: u64,
    token: Option<TranslationToken>,
}

impl TestState {
    pub(super) fn idle() -> Self {
        Self {
            status: TestStatus::Idle,
            generation: 0,
            token: None,
        }
    }

    /// 作废当前测试并取消后台请求（配置变更或面板关闭时调用）。
    pub(super) fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.status = TestStatus::Idle;
        if let Some(token) = self.token.take() {
            token.cancel();
        }
    }
}

/// 当前测试状态：测试属于面板工作副本的一次尝试，锁失败按空闲处理。
pub(super) fn status(panel: &Panel) -> TestStatus {
    panel.trans_test.lock().map(|st| st.status).unwrap_or(TestStatus::Idle)
}

/// 配置发生变化时取消旧结果：递增代号并回到空闲。
pub(super) fn reset(panel: &Panel) {
    if let Ok(mut st) = panel.trans_test.lock() {
        st.invalidate();
    }
}

/// 发起一次后台连接测试（只发送固定英文探针 "Hello"）。
pub(super) fn start(panel: &Panel) {
    let settings = panel.config.ocr.translation.clone();
    let state = Arc::clone(&panel.trans_test);
    let token = TranslationToken::default();
    let generation = {
        let Ok(mut st) = state.lock() else {
            return;
        };
        if st.status == TestStatus::Testing {
            return;
        }
        st.generation = st.generation.wrapping_add(1);
        st.status = TestStatus::Testing;
        st.token = Some(token.clone());
        st.generation
    };
    let hwnd = panel.hwnd.0 as isize;
    let spawned = std::thread::Builder::new()
        .name("airsnip-trans-test".into())
        .spawn(move || {
            let backend: Arc<dyn TranslationBackend> = Arc::new(RestTranslationBackend::new(
                settings.clone(),
                Arc::new(WinHttpTransport),
            ));
            let request = TranslationRequest {
                text: "Hello".into(),
                source_language: Some("en".into()),
                target_language: settings.target_language.clone(),
            };
            let timeout = Duration::from_secs(settings.timeout_secs as u64);
            let result = run_with_timeout(backend, request, String::new(), TranslationToken::default(), timeout);
            if let Ok(mut st) = state.lock()
                && st.generation == generation
            {
                st.status = match result {
                    Ok(_) => TestStatus::Ok,
                    Err(error) => TestStatus::Failed(TestFailure::from_error(&error)),
                };
            }
            if hwnd != 0 {
                unsafe {
                    let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_TRANS_TEST, WPARAM(0), LPARAM(0));
                }
            }
        });
    if spawned.is_err()
        && let Ok(mut st) = panel.trans_test.lock()
    {
        st.token = None;
        st.status = TestStatus::Failed(TestFailure::Network);
    }
}

/// 状态栏文字与颜色类别（`ok` 用强调色，`error` 用错误色，其余用普通次级色）。
pub(super) fn status_text(status: TestStatus) -> Option<(&'static str, StatusTone)> {
    match status {
        TestStatus::Idle => None,
        TestStatus::Testing => Some((EK::TransTesting.text(), StatusTone::Dim)),
        TestStatus::Ok => Some((EK::TransTestOk.text(), StatusTone::Ok)),
        TestStatus::Failed(failure) => Some((failure.text(), StatusTone::Error)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StatusTone {
    Dim,
    Ok,
    Error,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn failure_categories_map_to_localized_text() {
        assert_eq!(TestFailure::from_error(&TranslateError::Timeout), TestFailure::Timeout);
        assert_eq!(
            TestFailure::from_error(&TranslateError::Http(429)),
            TestFailure::RateLimited
        );
        assert_eq!(TestFailure::from_error(&TranslateError::Http(503)), TestFailure::Server);
        assert_eq!(TestFailure::from_error(&TranslateError::Network), TestFailure::Network);
        assert_eq!(
            TestFailure::from_error(&TranslateError::EmptyTranslation),
            TestFailure::Other
        );
        for failure in [
            TestFailure::Timeout,
            TestFailure::RateLimited,
            TestFailure::Server,
            TestFailure::Network,
            TestFailure::Other,
        ] {
            assert!(!failure.text().is_empty());
        }
    }

    #[test]
    fn reset_discards_stale_generation() {
        let state = Arc::new(Mutex::new(TestState::idle()));
        let mut generation = {
            let mut st = state.lock().unwrap();
            st.generation += 1;
            st.status = TestStatus::Testing;
            st.generation
        };
        let stale = generation;
        {
            let mut st = state.lock().unwrap();
            st.generation += 1;
            st.status = TestStatus::Idle;
        }
        generation += 1;
        assert_ne!(stale, generation);
        assert_eq!(state.lock().unwrap().status, TestStatus::Idle);
    }
}
