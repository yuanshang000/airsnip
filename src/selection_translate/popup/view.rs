// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗绘制所需的只读视图快照（从状态与设置折算，绘制 / 布局共用）。

use crate::i18n::ExtraSettingsKey as EK;
use crate::i18n::OverlayKey;
use crate::theme::{Palette, palette};
use crate::translate::TranslateViewState;

use super::layout::{BODY_FONT_DIP, DETAIL_FONT_DIP};
use super::state::{Action, PopupState};

/// 译文区域当前展示内容。
#[derive(Debug, Clone)]
pub(super) enum TransKind {
    Loading,
    Done(String),
    Error { title: String, detail: Option<String> },
    Notice { title: String, detail: Option<String> },
    Cancelled,
}

pub(super) struct PopupView {
    pub source: String,
    pub trans: TransKind,
    pub target_name: String,
    pub provider: String,
    pub pinned: bool,
    pub hover: Option<Action>,
    pub pressed: Option<Action>,
    pub scroll: f32,
    pub selection: Option<(usize, usize)>,
    pub copied: Option<Action>,
    pub scale: f32,
    pub palette: &'static Palette,
    pub dot_rgb: [u8; 3],
    pub card_w: i32,
    pub work_h: i32,
}

impl PopupView {
    pub(super) fn build(st: &PopupState) -> Self {
        let mut trans = if let Some(title) = &st.notice {
            TransKind::Notice {
                title: title.clone(),
                detail: st.notice_detail.clone(),
            }
        } else {
            match st.translation.state() {
                TranslateViewState::Hidden | TranslateViewState::Loading { .. } => TransKind::Loading,
                TranslateViewState::Done { text, .. } => TransKind::Done(text.clone()),
                TranslateViewState::Cancelled { .. } => TransKind::Cancelled,
                TranslateViewState::Error { error, .. } => {
                    let (title, detail) = PopupState::error_text(error);
                    TransKind::Error { title, detail }
                }
            }
        };
        if st.provider == crate::settings::ProviderKind::DoubaoIme {
            match &mut trans {
                TransKind::Error { title, .. } | TransKind::Notice { title, .. } => {
                    let name = EK::TransProviderDoubao.text();
                    if !title.contains(name) {
                        *title = format!("{name}: {title}");
                    }
                }
                _ => {}
            }
        }
        let target_name = crate::translate::languages::display_for(st.provider, &st.target_code);
        let s = st.scale.max(0.5);
        let (ww, wh) = (st.work.2, st.work.3);
        let desired = (super::layout::WIDTH_DIP * s)
            .clamp(super::layout::MIN_WIDTH_DIP * s, super::layout::MAX_WIDTH_DIP * s)
            .round() as i32;
        let max_w = (ww - (16.0 * s).round() as i32).max(120);
        let card_w = desired.min(max_w);
        let copied = st
            .copied
            .filter(|(_, at)| at.elapsed() < std::time::Duration::from_millis(super::COPIED_HINT_MS as u64))
            .map(|(a, _)| a);
        Self {
            source: st.source.clone(),
            trans,
            target_name,
            provider: provider_label(st.provider),
            pinned: st.pinned,
            hover: st.hover,
            pressed: st.pressed,
            scroll: st.scroll,
            selection: st.selection.range(),
            copied,
            scale: s,
            palette: palette(st.theme),
            dot_rgb: st.dot_rgb,
            card_w,
            work_h: wh,
        }
    }
}

fn provider_label(provider: crate::settings::ProviderKind) -> String {
    use crate::settings::ProviderKind as P;
    match provider {
        P::OpenAiCompatible => EK::TransProviderOpenAi.text(),
        P::CustomRest => EK::TransProviderCustom.text(),
        P::GoogleGtx => EK::TransProviderGoogle.text(),
        P::BingWeb => EK::TransProviderBing.text(),
        P::IndexTranslate => EK::TransProviderIndex.text(),
        P::DoubaoIme => EK::TransProviderDoubao.text(),
    }
    .to_string()
}

fn build_notice(title: &str, detail: &Option<String>, body: f32, detail_size: f32) -> Vec<(String, f32, bool, bool)> {
    let mut out = vec![(title.to_string(), body, false, false)];
    if let Some(d) = detail
        && !d.is_empty()
    {
        out.push((d.clone(), detail_size, true, false));
    }
    out
}

pub(super) fn build_trans_lines(view: &PopupView) -> Vec<(String, f32, bool, bool)> {
    let s = view.scale;
    let body = BODY_FONT_DIP * s;
    let detail_size = DETAIL_FONT_DIP * s;
    match &view.trans {
        TransKind::Loading => vec![(OverlayKey::OcrTranslating.text().to_string(), body, true, false)],
        TransKind::Cancelled => vec![(OverlayKey::OcrCancelled.text().to_string(), body, true, false)],
        TransKind::Done(text) => vec![(text.clone(), body, false, false)],
        TransKind::Error { title, detail } => build_notice(title, detail, body, detail_size),
        TransKind::Notice { title, detail } => build_notice(title, detail, body, detail_size),
    }
}
