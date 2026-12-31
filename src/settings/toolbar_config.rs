// SPDX-License-Identifier: GPL-3.0-only
//! 工具栏可见性配置（EDT-16，ADR 0069 / OCR-04）：隐藏集合 + OCR 显式开启项。

use serde::{Deserialize, Serialize};

use crate::editor::SWATCH_COUNT;

use super::toolbar::{ToolbarGroup, ToolbarSlot};

/// 一组元素的整体可见状态（组头的三态勾选框）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GroupState {
    /// 全可见。
    All,
    /// 部分可见（半选）。
    Partial,
    /// 全隐藏。
    None,
}

/// 工具栏可见性配置：只存隐藏集合，默认全可见（EDT-16）。
/// 识图 / 翻译入口默认显示（新 UI：框选后可直接点「识图」「翻译」）；旧配置缺字段也按新默认显示。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarConfig {
    /// 隐藏的元素键（`ToolbarSlot::key`）；空数组 = 全部可见。
    pub hidden: Vec<String>,
    /// OCR 工具栏按钮显式状态（默认 true；旧配置缺字段按新默认显示）。
    pub ocr_visible: bool,
    /// 翻译工具栏按钮显式状态（默认 true）。
    pub translate_visible: bool,
}

impl Default for ToolbarConfig {
    fn default() -> Self {
        Self {
            hidden: Vec::new(),
            ocr_visible: true,
            translate_visible: true,
        }
    }
}

impl ToolbarConfig {
    /// 单个元素是否绘制。
    pub fn visible(&self, slot: ToolbarSlot) -> bool {
        match slot {
            ToolbarSlot::Ocr => self.ocr_visible,
            ToolbarSlot::Translate => self.translate_visible,
            _ => !self.hidden.iter().any(|k| k == slot.key()),
        }
    }

    /// 迁移（EDT-19）：颜色组从 5 格缩到 2 纯色 + 1 渐变，第 3 格语义变了（颜色3 → 渐变），
    /// 旧隐藏键不能把新功能藏掉；第 4 / 5 格已不存在。
    pub fn migrate_swatch_keys(&mut self) {
        self.hidden
            .retain(|k| !matches!(k.as_str(), "color.3" | "color.4" | "color.5"));
    }

    /// 改单个元素显隐（幂等；重复键不会堆积）。
    pub fn set_visible(&mut self, slot: ToolbarSlot, on: bool) {
        match slot {
            ToolbarSlot::Ocr => {
                self.ocr_visible = on;
                return;
            }
            ToolbarSlot::Translate => {
                self.translate_visible = on;
                return;
            }
            _ => {}
        }
        let key = slot.key();
        if on {
            self.hidden.retain(|k| k != key);
        } else if self.visible(slot) {
            self.hidden.push(key.to_string());
        }
    }

    /// 组内可见元素数。
    pub fn visible_count(&self, group: ToolbarGroup) -> usize {
        group.slots().iter().filter(|s| self.visible(**s)).count()
    }

    /// 组的整体状态（组头勾选框）。
    pub fn group_state(&self, group: ToolbarGroup) -> GroupState {
        match self.visible_count(group) {
            0 => GroupState::None,
            n if n == group.slots().len() => GroupState::All,
            _ => GroupState::Partial,
        }
    }

    /// 整组全显 / 全隐。
    pub fn set_group_visible(&mut self, group: ToolbarGroup, on: bool) {
        for slot in group.slots() {
            self.set_visible(*slot, on);
        }
    }

    /// 第一个可见色块（开局回落用）；全隐藏时为 `None`。
    pub fn first_visible_color(&self) -> Option<usize> {
        (0..SWATCH_COUNT).find(|i| self.visible(ToolbarSlot::Color(*i)))
    }

    /// 开局回落（R5）：当前色块被隐藏时落到第一个可见色块；
    /// 一个色块都不可见时保留原颜色（标注照常上色）。
    pub fn settle_color(&self, want: usize) -> usize {
        if self.visible(ToolbarSlot::Color(want)) {
            return want;
        }
        self.first_visible_color().unwrap_or(want)
    }
}

impl ToolbarConfig {
    /// OCR 工具栏入口（新 UI 默认可见，ADR 0069 / OCR-04）。
    pub fn ocr_button_visible(&self) -> bool {
        self.visible(super::ToolbarSlot::Ocr)
    }

    /// 设置工具栏 OCR 按钮显隐。
    pub fn set_ocr_button_visible(&mut self, on: bool) {
        self.set_visible(super::ToolbarSlot::Ocr, on);
    }

    /// 翻译工具栏入口（默认显示）。
    pub fn translate_button_visible(&self) -> bool {
        self.visible(super::ToolbarSlot::Translate)
    }

    pub fn set_translate_button_visible(&mut self, on: bool) {
        self.set_visible(super::ToolbarSlot::Translate, on);
    }
}
