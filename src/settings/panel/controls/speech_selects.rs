// SPDX-License-Identifier: GPL-3.0-only
//! ASR-CH-001 / NFR-006：渠道与语音翻译下拉按标签量宽并排，不增加固定窗口高度。

use super::{CELL_GAP, CELL_PAD, GRID_GAP, Item, ROW_H, RowId, RowKind, content_span, hover_rect, mk_row};
use crate::i18n::SpeechKey as K;
use crate::render::text::{self, FontSpec};

pub(super) fn rows(items: &mut Vec<Item>, top: i32, scale: f32) {
    rows_for(items, top, scale, crate::i18n::current());
}

fn rows_for(items: &mut Vec<Item>, top: i32, scale: f32, lang: crate::i18n::Lang) {
    let label_for = |key| crate::i18n::text(lang, crate::i18n::Key::Speech(key));
    let entries = [
        (RowId::SpeechProvider, label_for(K::SettingsProvider)),
        (RowId::SpeechTranslateLang, label_for(K::SettingsTranslateLang)),
    ];
    let (left, width) = content_span(scale);
    let gap = (GRID_GAP as f32 * scale) as i32;
    let pad = (CELL_PAD as f32 * scale) as i32;
    let field_gap = (CELL_GAP as f32 * scale) as i32;
    let spec = FontSpec::from_parts(&std::sync::Arc::from(lang.ui_family()), 16.0 * scale, false, false);
    let labels = entries.map(|(_, label)| text::measure(label, &spec).0.ceil() as i32);
    let provider_value = [K::ProviderVivo, K::ProviderDoubao]
        .iter()
        .map(|key| text::measure(label_for(*key), &spec).0.ceil() as i32)
        .max()
        .unwrap_or(0);
    let controls = [
        (provider_value + (36.0 * scale) as i32).max((120.0 * scale) as i32),
        (140.0 * scale) as i32,
    ];
    let needs = [
        labels[0] + controls[0] + field_gap + pad * 2,
        labels[1] + controls[1] + field_gap + pad * 2,
    ];
    let extra = (width - gap - needs.iter().sum::<i32>()).max(0);
    let first_width = needs[0] + extra / 2;
    for (index, (id, label)) in entries.into_iter().enumerate() {
        let cell_left = left + if index == 0 { 0 } else { first_width + gap };
        let cell_width = if index == 0 {
            first_width
        } else {
            width - first_width - gap
        };
        let mut row = mk_row(id, RowKind::Select, label, top, scale);
        row.rect.x = cell_left;
        row.rect.w = cell_width;
        row.label_pad = pad;
        row.hover = hover_rect(
            cell_left + pad,
            cell_left + cell_width - pad,
            top,
            (ROW_H as f32 * scale) as i32,
            scale,
        );
        row.control.x = cell_left + pad + labels[index] + field_gap;
        row.control.w = cell_width - pad * 2 - labels[index] - field_gap;
        items.push(Item::Row(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readable_selects_fit_every_language_and_scale() {
        for lang in crate::i18n::Lang::ALL {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let mut items = Vec::new();
                rows_for(&mut items, 0, scale, lang);
                let mut last_right = 0;
                for item in items {
                    let Item::Row(row) = item else {
                        panic!("expected select")
                    };
                    assert!(row.rect.x >= last_right);
                    assert!(row.control.w >= (120.0 * scale) as i32, "{lang:?} {scale} {:?}", row.id);
                    assert!(row.control.x + row.control.w <= content_span(scale).0 + content_span(scale).1);
                    last_right = row.rect.x + row.rect.w;
                }
            }
        }
    }
}
