// SPDX-License-Identifier: GPL-3.0-only
//! 「划词翻译」设置页布局（ADR 0074）：开关 / 下拉 / 数值输入 / 排除进程输入。

use crate::i18n::ExtraSettingsKey as EK;
use crate::render::text::{self, FontSpec};

use super::{Item, ROW_H, RowId, RowKind, mk_row, mk_row_wide};

pub(super) fn selection_rows(items: &mut Vec<Item>, mut y: i32, s: f32) {
    let push = |id: RowId, kind: RowKind, label: &'static str, y: &mut i32, items: &mut Vec<Item>| {
        items.push(Item::Row(mk_row(id, kind, label, *y, s)));
        *y += (ROW_H as f32 * s) as i32;
    };
    push(RowId::SelEnable, RowKind::Toggle, EK::SelEnable.text(), &mut y, items);
    push(
        RowId::SelClipboard,
        RowKind::Toggle,
        EK::SelClipboard.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelAlwaysTop,
        RowKind::Toggle,
        EK::SelAlwaysTop.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelAutoCopy,
        RowKind::Toggle,
        EK::SelAutoCopy.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelTargetLang,
        RowKind::Select,
        EK::SelTargetLang.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelButtonSize,
        RowKind::Select,
        EK::SelButtonSize.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelDotColor,
        RowKind::TextInput,
        EK::SelDotColor.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelAutoHide,
        RowKind::Select,
        EK::SelAutoHide.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelMinLen,
        RowKind::TextInput,
        EK::SelMinLen.text(),
        &mut y,
        items,
    );
    push(
        RowId::SelMaxLen,
        RowKind::TextInput,
        EK::SelMaxLen.text(),
        &mut y,
        items,
    );
    let label = EK::SelExcluded.text();
    let (lw, _) = text::measure(label, &FontSpec::new(16.0 * s));
    items.push(Item::Row(mk_row_wide(
        RowId::SelExcluded,
        RowKind::TextInput,
        label,
        lw,
        y,
        s,
    )));
}
