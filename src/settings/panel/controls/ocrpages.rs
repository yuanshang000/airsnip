// SPDX-License-Identifier: GPL-3.0-only
//! OCR / 翻译设置页的行布局（ADR 0069 / SET-01）：各子页签的字段行与固定高约束。

use crate::i18n::ExtraSettingsKey as EK;
use crate::overlay::geometry::SelRect;
use crate::render::text::{self, FontSpec};
use crate::settings::ProviderKind;

use super::{
    Item, OcrTab, ROW_H, RowId, RowKind, TransTab, mk_row, mk_row_wide, ocr_tab_specs, tab_bar, trans_tab_specs,
};

fn push(items: &mut Vec<Item>, id: RowId, kind: RowKind, label: &'static str, y: &mut i32, s: f32) {
    items.push(Item::Row(mk_row(id, kind, label, *y, s)));
    *y += (ROW_H as f32 * s) as i32;
}

fn push_wide(items: &mut Vec<Item>, id: RowId, kind: RowKind, label: &'static str, y: &mut i32, s: f32) {
    let (lw, _) = text::measure(label, &FontSpec::new(16.0 * s));
    items.push(Item::Row(mk_row_wide(id, kind, label, lw, *y, s)));
    *y += (ROW_H as f32 * s) as i32;
}

pub(super) fn ocr_rows(y0: i32, s: f32, tab: OcrTab, bar: &mut Option<SelRect>, items: &mut Vec<Item>) {
    let mut y = tab_bar(y0, s, &ocr_tab_specs(), bar, items);
    match tab {
        OcrTab::General => {
            push(items, RowId::Ocr, RowKind::Toggle, EK::OcrEnable.text(), &mut y, s);
            push(
                items,
                RowId::OcrToolbar,
                RowKind::Toggle,
                EK::OcrToolbarButton.text(),
                &mut y,
                s,
            );
            push_wide(items, RowId::OcrHint, RowKind::Readonly, EK::OcrHint.text(), &mut y, s);
        }
        OcrTab::Component => {
            push(
                items,
                RowId::CompStatus,
                RowKind::Readonly,
                EK::CompStatus.text(),
                &mut y,
                s,
            );
            push(
                items,
                RowId::CompVersion,
                RowKind::Readonly,
                EK::CompVersion.text(),
                &mut y,
                s,
            );
            push(
                items,
                RowId::CompSignature,
                RowKind::Readonly,
                EK::CompSignature.text(),
                &mut y,
                s,
            );
            push(
                items,
                RowId::CompLicense,
                RowKind::Readonly,
                EK::CompLicense.text(),
                &mut y,
                s,
            );
            push_wide(
                items,
                RowId::CompModels,
                RowKind::Readonly,
                EK::CompModels.text(),
                &mut y,
                s,
            );
            push(items, RowId::CompCheckUpdate, RowKind::Button, "", &mut y, s);
            push(items, RowId::CompInstall, RowKind::Button, "", &mut y, s);
            push(items, RowId::CompRollback, RowKind::Button, "", &mut y, s);
            push(items, RowId::CompUninstall, RowKind::Button, "", &mut y, s);
            push_wide(
                items,
                RowId::CompMessage,
                RowKind::Readonly,
                EK::CompMessage.text(),
                &mut y,
                s,
            );
        }
    }
}

pub(super) fn translation_rows(
    y0: i32,
    s: f32,
    tab: TransTab,
    provider: ProviderKind,
    bar: &mut Option<SelRect>,
    items: &mut Vec<Item>,
) {
    let mut y = tab_bar(y0, s, &trans_tab_specs(), bar, items);
    match tab {
        TransTab::General => {
            push(
                items,
                RowId::Translation,
                RowKind::Toggle,
                EK::TransEnabled.text(),
                &mut y,
                s,
            );
            push(
                items,
                RowId::TransProvider,
                RowKind::Select,
                EK::TransProvider.text(),
                &mut y,
                s,
            );
            if provider.is_builtin() {
                push_wide(items, RowId::TransBuiltinHint, RowKind::Readonly, "", &mut y, s);
            } else {
                push_wide(
                    items,
                    RowId::TransBaseUrl,
                    RowKind::TextInput,
                    EK::TransBaseUrl.text(),
                    &mut y,
                    s,
                );
                push_wide(
                    items,
                    RowId::TransModel,
                    RowKind::TextInput,
                    EK::TransModel.text(),
                    &mut y,
                    s,
                );
            }
            push(
                items,
                RowId::TransSourceLang,
                RowKind::TextInput,
                EK::TransSourceLang.text(),
                &mut y,
                s,
            );
            // 目标语言（Google 支持的全部语言，下拉选择，不手输；默认简体中文）
            push_wide(
                items,
                RowId::TransTargetLang,
                RowKind::Select,
                EK::TransTargetLang.text(),
                &mut y,
                s,
            );
            push(
                items,
                RowId::TransTimeout,
                RowKind::TextInput,
                EK::TransTimeout.text(),
                &mut y,
                s,
            );
            if provider == ProviderKind::GoogleGtx {
                // Google 人工验证恢复（ADR 0079）：两个开关独立生效，关闭即恢复原错误流程
                push(
                    items,
                    RowId::TransGoogleVerifyHint,
                    RowKind::Toggle,
                    EK::TransGoogleVerifyHint.text(),
                    &mut y,
                    s,
                );
                push(
                    items,
                    RowId::TransGoogleVerifyRecovery,
                    RowKind::Toggle,
                    EK::TransGoogleVerifyRecovery.text(),
                    &mut y,
                    s,
                );
            }
            if provider == ProviderKind::IndexTranslate {
                push(
                    items,
                    RowId::TransImageMode,
                    RowKind::Select,
                    EK::TransImageMode.text(),
                    &mut y,
                    s,
                );
                push(items, RowId::TransTest, RowKind::Button, "", &mut y, s);
            } else if !provider.is_builtin() {
                push(
                    items,
                    RowId::TransApiKey,
                    RowKind::TextInput,
                    EK::TransApiKey.text(),
                    &mut y,
                    s,
                );
                push(items, RowId::TransClearKey, RowKind::Button, "", &mut y, s);
            }
            push_wide(
                items,
                RowId::TransErrors,
                RowKind::Readonly,
                EK::TransValidateLabel.text(),
                &mut y,
                s,
            );
        }
        TransTab::Custom => {
            push_wide(
                items,
                RowId::TransTemplate,
                RowKind::TextInput,
                EK::TransTemplate.text(),
                &mut y,
                s,
            );
            push_wide(items, RowId::TransTemplateHint, RowKind::Readonly, "", &mut y, s);
            push_wide(
                items,
                RowId::TransPointer,
                RowKind::TextInput,
                EK::TransPointer.text(),
                &mut y,
                s,
            );
            push_wide(items, RowId::TransPointerHint, RowKind::Readonly, "", &mut y, s);
            push_wide(
                items,
                RowId::TransHeaders,
                RowKind::TextInput,
                EK::TransHeaders.text(),
                &mut y,
                s,
            );
            push_wide(items, RowId::TransHeadersHint, RowKind::Readonly, "", &mut y, s);
            push_wide(
                items,
                RowId::TransErrors,
                RowKind::Readonly,
                EK::TransValidateLabel.text(),
                &mut y,
                s,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        H, Item, KeyGroup, OcrTab, PAD, RowKind, SaveTab, Section, Tabs, TransTab, W, layout_with_tabs,
    };
    use crate::i18n::Lang;
    use crate::render::text::{self, FontSpec};

    /// 四语 × 四档缩放：OCR / 翻译各子页签都落在固定高内，标签不压控件，宽行输入框仍有可用宽度。
    /// 用线程局部语言覆盖，避免并行测试时改全局语言干扰其它用例。
    #[test]
    fn all_ocr_and_translation_tabs_fit_and_labels_do_not_overlap() {
        for lang in Lang::ALL {
            crate::i18n::with_current(lang, || {
                for s in [1.0f32, 1.25, 1.5, 2.0] {
                    let spec = FontSpec::new(16.0 * s);
                    for (sec, ocr, trans) in [
                        (Section::Ocr, OcrTab::General, TransTab::General),
                        (Section::Ocr, OcrTab::Component, TransTab::General),
                        (Section::Translation, OcrTab::General, TransTab::General),
                        (Section::Translation, OcrTab::General, TransTab::Custom),
                    ] {
                        for provider in [
                            crate::settings::ProviderKind::GoogleGtx,
                            crate::settings::ProviderKind::IndexTranslate,
                            crate::settings::ProviderKind::OpenAiCompatible,
                            crate::settings::ProviderKind::CustomRest,
                            crate::settings::ProviderKind::BingWeb,
                        ] {
                            let tabs = Tabs {
                                group: KeyGroup::Capture,
                                save: SaveTab::Save,
                                ocr,
                                trans,
                                provider,
                            };
                            let l = layout_with_tabs(sec, s, tabs);
                            assert!(
                                l.height <= (H as f32 * s) as i32,
                                "{lang:?} @{s}x {sec:?}/{ocr:?}/{trans:?} 超出固定高：{}",
                                l.height
                            );
                            let right = (W as f32 * s) as i32;
                            let pad_x = (PAD as f32 * s) as i32;
                            for item in &l.items {
                                let Item::Row(r) = item else { continue };
                                assert!(r.rect.y + r.rect.h <= l.height, "{lang:?} @{s}x {:?} 超出底边", r.id);
                                assert!(
                                    r.control.x >= r.rect.x && r.control.x + r.control.w <= right,
                                    "{lang:?} @{s}x {:?} 控件越界",
                                    r.id
                                );
                                if !r.label.is_empty() && r.control.x > r.rect.x + pad_x {
                                    let (lw, _) = text::measure(r.label, &spec);
                                    let label_end = r.rect.x as f32 + r.label_pad as f32 + lw;
                                    assert!(
                                        label_end <= r.control.x as f32 + 1.0,
                                        "{lang:?} @{s}x {:?} 标签「{}」压到控件：{label_end} > {}",
                                        r.id,
                                        r.label,
                                        r.control.x
                                    );
                                }
                                if r.kind == RowKind::TextInput {
                                    assert!(
                                        r.control.w >= (60.0 * s) as i32,
                                        "{lang:?} @{s}x {:?} 输入框过窄：{}",
                                        r.id,
                                        r.control.w
                                    );
                                }
                            }
                        }
                    }
                }
            });
        }
    }
}
