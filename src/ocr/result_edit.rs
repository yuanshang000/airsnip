// SPDX-License-Identifier: GPL-3.0-only
//! 原文选区与编辑原语（RES-01）：选区模型、插入/删除/移动光标与提交到共享状态。

use crate::ocr::result_state::shared;
use crate::ocr::window_ui::WindowCtx;

/// 原文选区（字符下标，锚点 + 焦点；折叠时即光标位置）。
#[derive(Default)]
pub(super) struct Selection {
    anchor: Option<usize>,
    focus: Option<usize>,
    dragging: bool,
    text: String,
}

impl Selection {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// 规范化选区 `(start, end)`；折叠选区或无选区返回 `None`。
    pub(super) fn range(&self) -> Option<(usize, usize)> {
        let (anchor, focus) = (self.anchor?, self.focus?);
        (anchor != focus).then(|| (anchor.min(focus), anchor.max(focus)))
    }

    pub(super) fn caret(&self) -> Option<usize> {
        self.focus.or(self.anchor)
    }

    pub(super) fn selected_text(&self, text: &str) -> Option<String> {
        let (start, end) = self.range()?;
        let chars: Vec<char> = text.chars().collect();
        let (start, end) = (start.min(chars.len()), end.min(chars.len()));
        (start < end).then(|| chars[start..end].iter().collect())
    }

    pub(super) fn begin(&mut self, index: usize) {
        self.anchor = Some(index);
        self.focus = Some(index);
        self.dragging = true;
    }

    pub(super) fn drag_to(&mut self, index: usize) {
        if self.dragging {
            self.focus = Some(index);
        }
    }

    pub(super) fn finish(&mut self) {
        self.dragging = false;
    }

    pub(super) fn select_all(&mut self, len: usize) {
        self.anchor = Some(0);
        self.focus = Some(len);
        self.dragging = false;
    }

    pub(super) fn set_caret(&mut self, index: usize) {
        self.anchor = Some(index);
        self.focus = Some(index);
        self.dragging = false;
    }

    pub(super) fn reset(&mut self) {
        self.text.clear();
        self.anchor = None;
        self.focus = None;
        self.dragging = false;
    }

    /// 文本变化时保留光标位置并钳制到新长度（供输入/删除后同步）。
    pub(super) fn sync_text(&mut self, text: &str) {
        if self.text != text {
            let len = text.chars().count();
            self.text.clear();
            self.text.push_str(text);
            for slot in [&mut self.anchor, &mut self.focus] {
                if let Some(v) = slot.as_mut() {
                    *v = (*v).min(len);
                }
            }
        }
    }

    fn after_edit(&mut self, text: &str, caret: usize) {
        self.text.clear();
        self.text.push_str(text);
        self.anchor = Some(caret);
        self.focus = Some(caret);
        self.dragging = false;
    }
}

pub(super) fn commit(ctx: &mut WindowCtx, text: &str, caret: usize) {
    if let Ok(mut state) = shared().lock() {
        state.set_edited(text.to_string());
    }
    ctx.selection.after_edit(text, caret);
    ctx.editing = true;
}

pub(super) fn replace_range(ctx: &mut WindowCtx, text: &str, start: usize, end: usize, insert: &str) -> bool {
    let mut chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let (start, end) = (start.min(len), end.min(len).max(start.min(len)));
    let inserted: Vec<char> = insert.chars().collect();
    let caret = start + inserted.len();
    chars.splice(start..end, inserted);
    let next: String = chars.into_iter().collect();
    commit(ctx, &next, caret);
    true
}

pub(super) fn delete_backward(ctx: &mut WindowCtx, text: &str) -> bool {
    if let Some((start, end)) = ctx.selection.range() {
        return replace_range(ctx, text, start, end, "");
    }
    let Some(caret) = ctx.selection.caret() else {
        return false;
    };
    if caret == 0 {
        return false;
    }
    replace_range(ctx, text, caret - 1, caret, "")
}

pub(super) fn delete_forward(ctx: &mut WindowCtx, text: &str) -> bool {
    if let Some((start, end)) = ctx.selection.range() {
        return replace_range(ctx, text, start, end, "");
    }
    let Some(caret) = ctx.selection.caret() else {
        return false;
    };
    let len = text.chars().count();
    if caret >= len {
        return false;
    }
    replace_range(ctx, text, caret, caret + 1, "")
}

pub(super) fn move_caret(ctx: &mut WindowCtx, len: usize, target: usize, extend: bool) -> bool {
    let target = target.min(len);
    if extend {
        if ctx.selection.anchor.is_none() {
            ctx.selection.anchor = ctx.selection.caret().or(Some(0));
        }
        ctx.selection.focus = Some(target);
    } else {
        ctx.selection.set_caret(target);
    }
    ctx.editing = true;
    true
}
