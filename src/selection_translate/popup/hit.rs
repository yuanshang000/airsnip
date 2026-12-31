// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗按钮与译文文本的鼠标命中（ADR 0074）：与绘制共用同一份布局几何，
//! 内容按钮命中自动扣除滚动偏移。

use crate::overlay::geometry::SelRect;
use crate::render::text::{self as dwrite, FontSpec};

use super::layout::BODY_FONT_DIP;
use super::state::{Action, Geom};

fn contains(r: &SelRect, x: i32, y: i32) -> bool {
    x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
}

/// 命中固定按钮或（滚动后的）内容按钮；坐标是窗口客户区物理像素。
pub(super) fn hit_button(geom: &Geom, x: i32, y: i32, scroll: f32) -> Option<Action> {
    if let Some((a, _)) = geom.fixed_buttons.iter().find(|(_, r)| contains(r, x, y)) {
        return Some(*a);
    }
    if !contains(&geom.viewport, x, y) {
        return None;
    }
    let cx = x - geom.viewport.x;
    let cy = y - geom.viewport.y + scroll.round() as i32;
    geom.content_buttons
        .iter()
        .find(|(_, r)| contains(r, cx, cy))
        .map(|(a, _)| *a)
}

/// 译文文本命中（字符下标）；不在译文完成态或不在译文文本区域返回 None。
pub(super) fn hit_translation_index(geom: &Geom, text: &str, scale: f32, x: i32, y: i32, scroll: f32) -> Option<usize> {
    if !geom.trans_done || text.is_empty() || !contains(&geom.viewport, x, y) {
        return None;
    }
    let cx = x - geom.viewport.x;
    let cy = y - geom.viewport.y + scroll.round() as i32;
    if !contains(&geom.trans_box, cx, cy) {
        return None;
    }
    let dx = (cx - geom.trans_text_x) as f32;
    let dy = (cy - geom.trans_text_y) as f32;
    let spec = FontSpec::new(BODY_FONT_DIP * scale);
    Some(dwrite::hit_test_char(text, &spec, Some(geom.trans_wrap), dx, dy))
}
