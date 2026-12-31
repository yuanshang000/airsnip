// SPDX-License-Identifier: GPL-3.0-only
//! OCR 页与组件管理界面（ADR 0069 / OCR-04、CMP-01..09）：只读展示本地组件状态与许可证，
//! 网络 / 下载只在用户点击后后台执行；卸载需二次确认；OCR 识别中禁止组件变更。

use std::sync::{Arc, Mutex, OnceLock};

use tiny_skia::Pixmap;

use crate::component::ComponentStatus;
use crate::i18n::{ExtraSettingsKey as EK, fill};
use crate::render::text as dwrite;

use super::Panel;
use super::compop::{self, CompNotice, OcrUiState, Op};
use super::controls::{OcrTab, Row, RowId};
use super::draw::draw_text;
use super::savepage::fit_tail;

/// 生产环境全局状态：面板关闭再打开仍能看到进行中的组件操作与结果。
pub(super) fn global_state() -> Arc<Mutex<OcrUiState>> {
    static STATE: OnceLock<Arc<Mutex<OcrUiState>>> = OnceLock::new();
    Arc::clone(STATE.get_or_init(|| Arc::new(Mutex::new(OcrUiState::local()))))
}

/// 仅读本地磁盘刷新组件状态与许可证信息（不联网、不加载 DLL）。
pub(super) fn refresh_local(panel: &mut Panel) {
    let manager = crate::component::production();
    let status = manager.status();
    let license = manager.license_info();
    if let Ok(mut st) = panel.comp.lock() {
        st.status = status;
        st.license = license;
    }
}

pub(super) fn on_tab(panel: &mut Panel, tab: OcrTab) {
    if let Ok(mut st) = panel.comp.lock() {
        st.uninstall_armed = false;
    }
    if tab == OcrTab::Component {
        refresh_local(panel);
    }
}

fn disarm(panel: &Panel) {
    if let Ok(mut st) = panel.comp.lock() {
        st.uninstall_armed = false;
    }
}

/// OCR 页点击：返回 `true` 表示已处理。
pub(super) fn on_click(panel: &mut Panel, id: RowId) -> bool {
    match id {
        RowId::Ocr => {
            panel.end_capture();
            panel.config.ocr.enabled = !panel.config.ocr.enabled;
            panel.config_dirty = true;
            true
        }
        RowId::OcrToolbar => {
            panel.end_capture();
            let next = !panel.config.toolbar.ocr_button_visible();
            panel.config.toolbar.set_ocr_button_visible(next);
            panel.config_dirty = true;
            true
        }
        RowId::CompCheckUpdate => {
            disarm(panel);
            spawn(panel, Op::Check);
            true
        }
        RowId::CompInstall => {
            if cancel_download(panel) {
                return true;
            }
            disarm(panel);
            let pending = panel.comp.lock().ok().and_then(|st| st.pending.clone());
            spawn(panel, Op::Install(pending));
            true
        }
        RowId::CompRollback => {
            disarm(panel);
            spawn(panel, Op::Rollback);
            true
        }
        RowId::CompUninstall => {
            uninstall_click(panel);
            true
        }
        _ => false,
    }
}

/// 取消进行中的组件下载 / 安装（CMP-04）：触发后台下载令牌，后台线程尽快停止并清理不完整文件。
pub(super) fn cancel_download(panel: &Panel) -> bool {
    let Ok(st) = panel.comp.lock() else {
        return false;
    };
    let Some(token) = st.token.as_ref().filter(|_| st.busy) else {
        return false;
    };
    token.cancel();
    true
}

/// 关闭设置窗口时取消仍在进行的下载，避免后台继续占用网络与磁盘。
pub(super) fn cancel_on_close(panel: &Panel) {
    if let Ok(st) = panel.comp.lock()
        && let Some(token) = st.token.as_ref()
    {
        token.cancel();
    }
}

fn spawn(panel: &Panel, op: Op) {
    let manager = crate::component::production();
    let url = panel.config.ocr.manifest_url();
    compop::spawn_op(manager, &panel.comp, panel.hwnd.0 as isize, url, op);
}

fn uninstall_click(panel: &mut Panel) {
    let manager = crate::component::production();
    let Ok(mut st) = panel.comp.lock() else {
        return;
    };
    if st.busy || manager.is_busy() {
        return;
    }
    if !st.uninstall_armed {
        st.uninstall_armed = true;
        st.notice = CompNotice::ConfirmHint;
        return;
    }
    st.uninstall_armed = false;
    drop(st);
    spawn(panel, Op::Uninstall);
}

/// OCR 页按钮文案与可用状态（忙 / OCR 识别中 / 无上一版本时置灰）。
pub(super) fn button_state(panel: &Panel, id: RowId) -> Option<(String, bool, bool)> {
    let st = panel.comp.lock().ok()?;
    let manager = crate::component::production();
    let busy = st.busy || manager.is_busy();
    match id {
        RowId::CompCheckUpdate => Some((EK::CompCheckUpdateBtn.text().to_string(), !busy, false)),
        RowId::CompInstall => {
            if st.busy && st.token.is_some() {
                return Some((EK::CompCancelDownload.text().to_string(), true, true));
            }
            let text = match (&st.pending, &st.status) {
                (Some(manifest), ComponentStatus::Installed { version }) if *version != manifest.version => {
                    fill(EK::CompInstallNewVersion.text(), &[("version", &manifest.version)])
                }
                _ => EK::CompInstallBtn.text().to_string(),
            };
            Some((text, !busy, false))
        }
        RowId::CompRollback => Some((
            EK::CompRollbackBtn.text().to_string(),
            !busy && manager.rollback_available(),
            false,
        )),
        RowId::CompUninstall => {
            let available = st.status != ComponentStatus::NotInstalled;
            let text = if st.uninstall_armed {
                EK::CompConfirmUninstallBtn.text().to_string()
            } else {
                EK::CompUninstallBtn.text().to_string()
            };
            Some((text, !busy && available, st.uninstall_armed))
        }
        _ => None,
    }
}

/// 组件状态 / 许可证 / 操作提示只读行绘制。
pub(super) fn draw_readonly(pixmap: &mut Pixmap, panel: &Panel, row: &Row) -> bool {
    let Ok(st) = panel.comp.lock() else {
        return false;
    };
    let manager_busy = crate::component::production().is_busy();
    let (text, color) = match row.id {
        RowId::OcrHint => return true,
        RowId::CompStatus => match &st.status {
            ComponentStatus::NotInstalled => (EK::CompStateNotInstalled.text().to_string(), panel.palette.text),
            ComponentStatus::Installed { .. } => (EK::CompStateInstalled.text().to_string(), panel.palette.text),
            ComponentStatus::Damaged => (EK::CompStateDamaged.text().to_string(), panel.palette.text),
        },
        RowId::CompVersion => {
            let version = match &st.status {
                ComponentStatus::Installed { version } => version.clone(),
                _ => st.license.as_ref().map(|l| l.version.clone()).unwrap_or_default(),
            };
            let text = if version.is_empty() {
                EK::CompNoValue.text().to_string()
            } else {
                format!("v{version}")
            };
            (text, panel.palette.text)
        }
        RowId::CompSignature => {
            let text = match &st.license {
                Some(license) if license.signature_valid => EK::CompSignatureVerified.text(),
                Some(_) => EK::CompSignatureUnverified.text(),
                None => EK::CompSignatureNone.text(),
            };
            let color = if st.license.as_ref().is_some_and(|l| !l.signature_valid) {
                super::transpage::ERROR_INK
            } else {
                panel.palette.text
            };
            (text.to_string(), color)
        }
        RowId::CompLicense => {
            let text = match &st.license {
                Some(license) => {
                    let mut licenses: Vec<String> = Vec::new();
                    for model in &license.models {
                        if !licenses.contains(&model.license) {
                            licenses.push(model.license.clone());
                        }
                    }
                    if licenses.is_empty() {
                        license.engine.clone()
                    } else {
                        format!("{} · {}", license.engine, licenses.join(", "))
                    }
                }
                None => EK::CompNoValue.text().to_string(),
            };
            (text, panel.palette.text_dim)
        }
        RowId::CompModels => {
            let text = match &st.license {
                Some(license) if !license.models.is_empty() => license
                    .models
                    .iter()
                    .map(|m| format!("{} ({})", m.name, m.license))
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => EK::CompNoValue.text().to_string(),
            };
            (text, panel.palette.text_dim)
        }
        RowId::CompMessage => {
            let (text, ok) = compop::notice_text(&st.notice, manager_busy, st.busy);
            let color = match &st.notice {
                CompNotice::Err(_) => super::transpage::ERROR_INK,
                _ if ok => panel.palette.accent,
                _ => panel.palette.text_dim,
            };
            (text, color)
        }
        _ => return false,
    };
    drop(st);
    let s = panel.scale;
    let size = 15.0 * s;
    let spec = dwrite::FontSpec::new(size);
    let text = fit_tail(&text, row.control.w as f32 - 8.0 * s, &spec);
    let (w, _) = dwrite::measure(&text, &spec);
    let x = row.control.x + row.control.w - w as i32;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x as f32, y, &text, size, color);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::{ComponentManifest, ModelEntry};
    use crate::settings::panel::compop::OcrUiState;
    use crate::settings::panel::controls::{Item, Section};
    use crate::theme::Theme;

    fn panel_with_state(state: OcrUiState) -> Panel {
        let mut p = Panel::for_test(Section::Ocr, Theme::Dark);
        p.comp = Arc::new(Mutex::new(state));
        p
    }

    fn installed_state() -> OcrUiState {
        let mut st = OcrUiState::empty();
        st.status = ComponentStatus::Installed {
            version: "1.0.0".into(),
        };
        st.license = Some(crate::component::ComponentLicenseInfo {
            version: "1.0.0".into(),
            engine: "RapidOCRLite".into(),
            models: vec![ModelEntry {
                name: "det".into(),
                version: "1.0.0".into(),
                sha256: "0".repeat(64),
                license: "Apache-2.0".into(),
            }],
            signature_valid: true,
        });
        st
    }

    fn manifest(version: &str) -> ComponentManifest {
        ComponentManifest {
            format: 1,
            component: "ocr".into(),
            version: version.into(),
            engine: "RapidOCRLite".into(),
            models: vec![ModelEntry {
                name: "det".into(),
                version: "1.0.0".into(),
                sha256: "0".repeat(64),
                license: "Apache-2.0".into(),
            }],
            package_url: "https://example.com/pkg.zip".into(),
            package_sha256: "0".repeat(64),
            signature: "0".repeat(128),
        }
    }

    #[test]
    fn buttons_follow_component_state_and_busy() {
        let p = panel_with_state(OcrUiState::empty());
        let check = button_state(&p, RowId::CompCheckUpdate).unwrap();
        assert!(check.1 && !check.0.is_empty());
        let install = button_state(&p, RowId::CompInstall).unwrap();
        assert!(install.1 && !install.0.is_empty());
        let rollback = button_state(&p, RowId::CompRollback).unwrap();
        assert!(!rollback.1, "无上一版本时回滚应禁用");
        let uninstall = button_state(&p, RowId::CompUninstall).unwrap();
        assert!(!uninstall.1, "未安装时卸载应禁用");

        let mut st = installed_state();
        st.busy = true;
        let p = panel_with_state(st);
        for id in [
            RowId::CompCheckUpdate,
            RowId::CompInstall,
            RowId::CompRollback,
            RowId::CompUninstall,
        ] {
            assert!(!button_state(&p, id).unwrap().1, "{id:?} 忙时应禁用");
        }
    }

    #[test]
    fn busy_install_shows_cancel_and_cancels_token() {
        let token = crate::component::DownloadToken::default();
        let mut st = installed_state();
        st.busy = true;
        st.token = Some(token.clone());
        st.notice = CompNotice::Downloading(40);
        let mut p = panel_with_state(st);
        let (text, enabled, emphasis) = button_state(&p, RowId::CompInstall).unwrap();
        assert_eq!(text, EK::CompCancelDownload.text());
        assert!(enabled && emphasis);
        assert!(on_click(&mut p, RowId::CompInstall));
        assert!(token.is_cancelled(), "点击取消应触发下载令牌");
        assert!(p.comp.lock().unwrap().busy, "后台线程收敛前保持忙态");
    }

    #[test]
    fn closing_panel_cancels_inflight_download() {
        let token = crate::component::DownloadToken::default();
        let mut st = installed_state();
        st.busy = true;
        st.token = Some(token.clone());
        let p = panel_with_state(st);
        cancel_on_close(&p);
        assert!(token.is_cancelled());
    }

    #[test]
    fn install_label_uses_pending_version() {
        let mut st = installed_state();
        st.pending = Some(manifest("1.2.0"));
        let st = Arc::new(Mutex::new(st));
        let mut p = Panel::for_test(Section::Ocr, Theme::Dark);
        p.comp = st;
        // 测试面板的空状态不含 pending，直接构造已安装 + 待更新状态。
        let (text, enabled, _) = button_state(&p, RowId::CompInstall).unwrap();
        assert!(enabled);
        assert!(text.contains("1.2.0"), "更新按钮应显示待装版本：{text}");
        let (text, enabled, _) = button_state(&p, RowId::CompRollback).unwrap();
        assert!(!enabled);
        assert!(!text.is_empty());
    }

    #[test]
    fn uninstall_requires_two_clicks_and_confirm_label() {
        let mut p = panel_with_state(installed_state());
        assert!(on_click(&mut p, RowId::CompUninstall));
        {
            let st = p.comp.lock().unwrap();
            assert!(st.uninstall_armed, "首次点击只进入确认态");
            assert!(matches!(st.notice, CompNotice::ConfirmHint));
            assert!(!st.busy, "首次点击不得启动卸载");
        }
        let (text, enabled, emphasis) = button_state(&p, RowId::CompUninstall).unwrap();
        assert!(enabled && emphasis);
        assert_eq!(text, EK::CompConfirmUninstallBtn.text());
        on_tab(&mut p, OcrTab::General);
        assert!(!p.comp.lock().unwrap().uninstall_armed, "切页应解除确认态");
    }

    #[test]
    fn toggle_rows_update_config_and_hint_is_readonly() {
        let mut p = panel_with_state(OcrUiState::empty());
        let enabled_before = p.config.ocr.enabled;
        assert!(on_click(&mut p, RowId::Ocr));
        assert_ne!(p.config.ocr.enabled, enabled_before);
        assert!(p.config_dirty);
        let before = p.config.toolbar.ocr_button_visible();
        assert!(on_click(&mut p, RowId::OcrToolbar));
        assert_ne!(p.config.toolbar.ocr_button_visible(), before);
        assert!(!on_click(&mut p, RowId::CompStatus));
    }

    #[test]
    fn component_rows_render_without_network() {
        let before = crate::component::production().network_requests();
        let mut p = Panel::for_test(Section::Ocr, Theme::Dark);
        p.comp = crate::settings::panel::ocrpage::global_state();
        refresh_local(&mut p);
        assert_eq!(
            crate::component::production().network_requests(),
            before,
            "打开/刷新组件页不得自动联网"
        );
        p.ocr_tab = OcrTab::Component;
        {
            let mut st = p.comp.lock().unwrap();
            *st = installed_state();
        }
        let layout = p.layout();
        let mut pixmap = tiny_skia::Pixmap::new(840, 552).unwrap();
        for item in &layout.items {
            let Item::Row(r) = item else { continue };
            if matches!(
                r.id,
                RowId::CompStatus
                    | RowId::CompVersion
                    | RowId::CompSignature
                    | RowId::CompLicense
                    | RowId::CompModels
                    | RowId::CompMessage
            ) {
                assert!(draw_readonly(&mut pixmap, &p, r), "{:?} 应绘制", r.id);
            }
        }
    }
}
