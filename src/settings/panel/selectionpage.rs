// SPDX-License-Identifier: GPL-3.0-only
//! 「划词翻译」设置页交互（ADR 0074）：开关与输入框；下拉列表复用 `savepage` 的通用下拉。

use super::Panel;
use super::controls::RowId;

pub(super) fn on_click(panel: &mut Panel, id: RowId) -> bool {
    let toggle = |v: &mut bool, dirty: &mut bool| {
        *v = !*v;
        *dirty = true;
    };
    match id {
        RowId::SelEnable => toggle(&mut panel.config.selection_translate.enabled, &mut panel.config_dirty),
        RowId::SelClipboard => toggle(
            &mut panel.config.selection_translate.clipboard_fallback,
            &mut panel.config_dirty,
        ),
        RowId::SelAlwaysTop => toggle(
            &mut panel.config.selection_translate.result_always_on_top,
            &mut panel.config_dirty,
        ),
        RowId::SelAutoCopy => toggle(
            &mut panel.config.selection_translate.auto_copy_result,
            &mut panel.config_dirty,
        ),
        RowId::SelMinLen | RowId::SelMaxLen | RowId::SelExcluded | RowId::SelDotColor => {
            super::textbox::begin(panel, id);
        }
        _ => return false,
    }
    true
}
