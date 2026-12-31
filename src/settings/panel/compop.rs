// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板的组件后台操作（ADR 0069 / CMP-01..09）：检查更新、下载安装、回滚、卸载都在后台线程执行，
//! 完成后经 `WM_COMPONENT_STATE` 通知主线程；错误只保留本地化类别，不回显绝对路径。

use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::component::{
    ComponentError, ComponentLicenseInfo, ComponentManager, ComponentManifest, ComponentStatus, DownloadToken,
    OCR_COMPONENT_PUBKEY_HEX,
};
use crate::i18n::{ExtraSettingsKey as EK, fill};

pub(super) const WM_COMPONENT_STATE: u32 = WM_APP + 0x66;

#[derive(Clone, Debug)]
pub(super) enum CompNotice {
    None,
    Checking,
    Downloading(u8),
    Installing,
    UpToDate,
    UpdateFound(String),
    Installed(String),
    RolledBack(String),
    Uninstalled,
    ConfirmHint,
    Err(CompErrKind),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum CompErrKind {
    Manifest,
    Signature,
    Hash,
    Download,
    Cancelled,
    Archive,
    Io,
    Busy,
}

impl CompErrKind {
    fn of(error: &ComponentError) -> Self {
        match error {
            ComponentError::InvalidManifest(_) => Self::Manifest,
            ComponentError::Signature(_) => Self::Signature,
            ComponentError::HashMismatch => Self::Hash,
            ComponentError::Download(_) => Self::Download,
            ComponentError::Cancelled => Self::Cancelled,
            ComponentError::UnsafeArchive(_) | ComponentError::Zip(_) => Self::Archive,
            ComponentError::Io(_) => Self::Io,
            ComponentError::Busy => Self::Busy,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Manifest => EK::CompErrManifest.text(),
            Self::Signature => EK::CompErrSignature.text(),
            Self::Hash => EK::CompErrHash.text(),
            Self::Download => EK::CompErrDownload.text(),
            Self::Cancelled => EK::CompErrCancelled.text(),
            Self::Archive => EK::CompErrArchive.text(),
            Self::Io => EK::CompErrIo.text(),
            Self::Busy => EK::CompBusy.text(),
        }
    }
}

/// 面板共享的组件 UI 状态（后台线程更新后经 `WM_COMPONENT_STATE` 通知主线程刷新）。
pub(super) struct OcrUiState {
    pub status: ComponentStatus,
    pub license: Option<ComponentLicenseInfo>,
    pub notice: CompNotice,
    pub busy: bool,
    pub pending: Option<ComponentManifest>,
    pub uninstall_armed: bool,
    pub token: Option<DownloadToken>,
}

impl OcrUiState {
    pub(super) fn empty() -> Self {
        Self {
            status: ComponentStatus::NotInstalled,
            license: None,
            notice: CompNotice::None,
            busy: false,
            pending: None,
            uninstall_armed: false,
            token: None,
        }
    }

    pub(super) fn local() -> Self {
        let manager = crate::component::production();
        Self {
            status: manager.status(),
            license: manager.license_info(),
            ..Self::empty()
        }
    }
}

pub(super) enum Op {
    Check,
    Install(Option<ComponentManifest>),
    Rollback,
    Uninstall,
}

/// 后台任务结果：成功时返回展示状态与可选的待安装清单更新。
type Outcome = Result<(CompNotice, Option<Option<ComponentManifest>>), ComponentError>;

fn post_state(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_COMPONENT_STATE, WPARAM(0), LPARAM(0));
    }
}

/// 在后台线程执行一个组件操作；`busy`、共享忙标志由调用方与这里统一维护。
pub(super) fn spawn_op(
    manager: &'static ComponentManager,
    state: &Arc<Mutex<OcrUiState>>,
    hwnd: isize,
    manifest_url: String,
    op: Op,
) {
    let token = match &op {
        Op::Install(_) => Some(DownloadToken::default()),
        _ => None,
    };
    {
        let Ok(mut st) = state.lock() else {
            return;
        };
        if st.busy {
            return;
        }
        if manager.is_busy() {
            st.notice = CompNotice::Err(CompErrKind::Busy);
            return;
        }
        st.busy = true;
        st.uninstall_armed = false;
        st.token = token.clone();
        st.notice = match &op {
            Op::Check => CompNotice::Checking,
            Op::Install(_) => CompNotice::Installing,
            Op::Rollback | Op::Uninstall => CompNotice::None,
        };
    }
    let state_bg = Arc::clone(state);
    let spawned = std::thread::Builder::new()
        .name("airsnip-component-op".into())
        .spawn(move || {
            let outcome = run_op(manager, &manifest_url, op, token, &state_bg, hwnd);
            if let Ok(mut st) = state_bg.lock() {
                st.busy = false;
                st.token = None;
                st.uninstall_armed = false;
                match outcome {
                    Ok((notice, pending)) => {
                        if let Some(pending) = pending {
                            st.pending = pending;
                        }
                        st.notice = notice;
                    }
                    Err(error) => st.notice = CompNotice::Err(CompErrKind::of(&error)),
                }
            }
            post_state(hwnd);
        });
    if spawned.is_err()
        && let Ok(mut st) = state.lock()
    {
        st.busy = false;
        st.token = None;
        st.notice = CompNotice::Err(CompErrKind::Io);
    }
}

fn run_op(
    manager: &ComponentManager,
    manifest_url: &str,
    op: Op,
    token: Option<DownloadToken>,
    state: &Arc<Mutex<OcrUiState>>,
    hwnd: isize,
) -> Outcome {
    match op {
        Op::Check => {
            let Some(manifest) = manager.check_updates(manifest_url, OCR_COMPONENT_PUBKEY_HEX)? else {
                return Ok((CompNotice::UpToDate, None));
            };
            let current = matches!(
                manager.status(),
                ComponentStatus::Installed { version } if version == manifest.version
            );
            if current {
                Ok((CompNotice::UpToDate, Some(Some(manifest))))
            } else {
                let notice = CompNotice::UpdateFound(manifest.version.clone());
                Ok((notice, Some(Some(manifest))))
            }
        }
        Op::Install(pending) => {
            if token.as_ref().is_some_and(DownloadToken::is_cancelled) {
                return Err(ComponentError::Cancelled);
            }
            let manifest = match pending {
                Some(m) => m,
                None => match manager.check_updates(manifest_url, OCR_COMPONENT_PUBKEY_HEX)? {
                    Some(m) => m,
                    None => return Ok((CompNotice::UpToDate, None)),
                },
            };
            if matches!(
                manager.status(),
                ComponentStatus::Installed { version } if version == manifest.version
            ) {
                return Ok((CompNotice::UpToDate, Some(Some(manifest))));
            }
            if token.as_ref().is_some_and(DownloadToken::is_cancelled) {
                return Err(ComponentError::Cancelled);
            }
            let token = token.unwrap_or_default();
            let mut last_percent = 255u8;
            let mut progress = |received: usize, total: Option<usize>| {
                let percent = total
                    .filter(|total| *total > 0)
                    .map(|total| ((received as u64 * 100) / total as u64).min(100) as u8)
                    .unwrap_or(0);
                if percent == last_percent {
                    return;
                }
                last_percent = percent;
                if let Ok(mut st) = state.lock() {
                    st.notice = CompNotice::Downloading(percent);
                }
                post_state(hwnd);
            };
            manager.download_and_install(&manifest, OCR_COMPONENT_PUBKEY_HEX, &token, &mut progress)?;
            Ok((CompNotice::Installed(manifest.version.clone()), Some(None)))
        }
        Op::Rollback => {
            manager.rollback()?;
            let version = match manager.status() {
                ComponentStatus::Installed { version } => version,
                _ => String::new(),
            };
            Ok((CompNotice::RolledBack(version), None))
        }
        Op::Uninstall => {
            manager.uninstall_with_confirm(true)?;
            Ok((CompNotice::Uninstalled, Some(None)))
        }
    }
}

/// 组件操作提示行文案与颜色类别（`ok == true` 成功态用强调色）。
pub(super) fn notice_text(notice: &CompNotice, manager_busy: bool, busy: bool) -> (String, bool) {
    match notice {
        CompNotice::None => {
            if manager_busy {
                (EK::CompBusy.text().to_string(), false)
            } else if busy {
                (EK::CompChecking.text().to_string(), false)
            } else {
                (EK::CompIdle.text().to_string(), false)
            }
        }
        CompNotice::Checking => (EK::CompChecking.text().to_string(), false),
        CompNotice::Downloading(percent) => (
            fill(EK::CompDownloading.text(), &[("percent", &percent.to_string())]),
            false,
        ),
        CompNotice::Installing => (EK::CompInstalling.text().to_string(), false),
        CompNotice::UpToDate => (EK::CompUpToDate.text().to_string(), true),
        CompNotice::UpdateFound(version) => (fill(EK::CompUpdateFound.text(), &[("version", version)]), true),
        CompNotice::Installed(version) => (fill(EK::CompInstalled.text(), &[("version", version)]), true),
        CompNotice::RolledBack(version) => (fill(EK::CompRolledBack.text(), &[("version", version)]), true),
        CompNotice::Uninstalled => (EK::CompUninstalled.text().to_string(), true),
        CompNotice::ConfirmHint => (EK::CompConfirmHint.text().to_string(), true),
        CompNotice::Err(kind) => (kind.text().to_string(), false),
    }
}
