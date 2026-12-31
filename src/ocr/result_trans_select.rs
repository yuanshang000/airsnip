// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口译文只读选区：鼠标拖选、Ctrl+A 全选、Ctrl+C 复制选中文本。
//! 译文不允许编辑，选区与原文共用同一 `Selection`（`selection_target` 区分归属）。

use crate::ocr::result_layout::body_of;
use crate::ocr::result_unified_model::{TransPanelBody, UnifiedPaintModel};
use crate::ocr::window_ui::WindowCtx;
use crate::render::text::{self as dwrite, FontSpec};

pub(super) fn current_text(model: &UnifiedPaintModel) -> Option<&str> {
    match &model.trans_body {
        TransPanelBody::Done(text) => Some(text.as_str()),
        _ => None,
    }
}

/// 译文正文命中测试（译文区域只读，不支持编辑与光标输入）。
pub(super) fn hit(ctx: &WindowCtx, text: &str, x: i32, y: i32, require_inside: bool) -> Option<usize> {
    let area = body_of(ctx.trans_card, ctx.scale);
    if area.w <= 0 || area.h <= 0 {
        return None;
    }
    if require_inside && !(x >= area.x && x < area.x + area.w && y >= area.y && y < area.y + area.h) {
        return None;
    }
    let pad = 4.0 * ctx.scale;
    let wrap = (area.w as f32 - pad * 2.0).max(1.0);
    let size = crate::ocr::result_window_font_sizes().body * ctx.scale;
    Some(dwrite::hit_test_char(
        text,
        &FontSpec::new(size),
        Some(wrap),
        x as f32 - (area.x as f32 + pad),
        y as f32 - (area.y as f32 + pad - ctx.trans_scroll),
    ))
}

/// 译文当前选中的文本（仅当选区归属译文时）；用于复制按钮优先复制选区。
pub(super) fn copy_selection(ctx: &WindowCtx, model: &UnifiedPaintModel) -> Option<String> {
    let text = current_text(model)?;
    ctx.selection.selected_text(text)
}

/// 译文区键盘：仅处理 Ctrl+A 全选与 Ctrl+C 复制已选内容。
pub(super) fn key_down(ctx: &mut WindowCtx, model: &UnifiedPaintModel, vk: u32, ctrl: bool) -> bool {
    if !ctrl {
        return false;
    }
    match vk {
        0x41 => {
            if let Some(text) = current_text(model) {
                ctx.selection.select_all(text.chars().count());
                true
            } else {
                false
            }
        }
        0x43 => {
            let Some(text) = current_text(model) else {
                return false;
            };
            // 有选区时只复制选中内容；没有选区时复制整段译文。
            let copied = copy_selection(ctx, model).unwrap_or_else(|| text.to_string());
            let _ = crate::output::copy_text_to_clipboard(&copied);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr::result_state::shared;
    use crate::ocr::result_unified_model::OcrBody;
    use crate::ocr::window_ui::SelectTarget;

    fn model() -> UnifiedPaintModel {
        UnifiedPaintModel {
            ocr_body: OcrBody::Text("Source".into()),
            edited: false,
            topmost: false,
            ocr_retry: true,
            ocr_settings: false,
            source_present: true,
            translation_enabled: true,
            translate_reason: None,
            trans_body: TransPanelBody::Done("Hello translation".into()),
            cancel_translation: false,
            target_language: "简体中文".into(),
            target_language_code: "zh-CN".into(),
            provider: "Google GTX".into(),
            provider_kind: crate::settings::ProviderKind::GoogleGtx,
            edit_epoch: 0,
        }
    }

    #[test]
    fn translation_hit_and_ctrl_a_select_all() {
        let mut ctx = WindowCtx::new();
        let layout = crate::ocr::result_layout::cards(760, 620, 1.0);
        ctx.trans_card = layout.trans;
        ctx.selection_target = SelectTarget::Trans;
        let body = body_of(ctx.trans_card, ctx.scale);
        let m = model();
        assert!(hit(&ctx, "Hello translation", body.x + 8, body.y + 8, true).is_some());
        assert!(key_down(&mut ctx, &m, 0x41, true));
        assert_eq!(ctx.selection.range(), Some((0, 17)));
        assert_eq!(copy_selection(&ctx, &m).as_deref(), Some("Hello translation"));
        let _ = shared();
    }
}
