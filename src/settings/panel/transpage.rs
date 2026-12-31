// SPDX-License-Identifier: GPL-3.0-only
//! 翻译设置页（ADR 0069 / TR-02、TR-13、SET-01）：启用校验、字段错误展示、API Key 密文保存/清除。
//! 文本字段编辑复用 `textbox`，Provider 下拉复用 `savepage::select`；本模块只做页级动作与绘制。

use tiny_skia::Pixmap;

use crate::i18n::ExtraSettingsKey as EK;
use crate::render::text as dwrite;
use crate::settings::{Config, HeaderEntry, ProviderKind};
use crate::translate::{FieldError, SecretStore, normalize_translation_for_save, validate_translation_settings};

use super::Panel;
use super::controls::{Row, RowId, Section};
use super::draw::draw_text;
use super::savepage::fit_tail;

/// 校验错误文字颜色（深浅主题下都清楚）。
pub(super) const ERROR_INK: [u8; 4] = [225, 82, 82, 255];

/// 设置面板打开时读取一次 API Key 是否已保存（DPAPI 解密一次，不随重绘重复）。
pub(super) fn key_present() -> bool {
    SecretStore::load_api_key(&Config::config_dir()).is_some()
}

/// 翻译页点击：返回 `true` 表示已处理。
pub(super) fn on_click(panel: &mut Panel, id: RowId) -> bool {
    match id {
        RowId::Translation => {
            toggle_enabled(panel);
            true
        }
        RowId::TransGoogleVerifyHint => {
            let flag = &mut panel.config.ocr.translation.google_verify_hint;
            *flag = !*flag;
            panel.config_dirty = true;
            true
        }
        RowId::TransGoogleVerifyRecovery => {
            let flag = &mut panel.config.ocr.translation.google_verify_recovery;
            *flag = !*flag;
            panel.config_dirty = true;
            true
        }
        RowId::TransClearKey => {
            if panel.has_api_key {
                match SecretStore::clear_api_key(&Config::config_dir()) {
                    Ok(()) => {
                        panel.has_api_key = false;
                        let errors = normalize_translation_for_save(&mut panel.config.ocr.translation, false);
                        if !errors.is_empty() {
                            panel.trans_show_errors = true;
                        }
                        panel.config_dirty = true;
                    }
                    Err(_) => secret_error(panel),
                }
            }
            true
        }
        RowId::TransTest => {
            test_connection(panel);
            true
        }
        RowId::TransBaseUrl
        | RowId::TransModel
        | RowId::TransSourceLang
        | RowId::TransTimeout
        | RowId::TransApiKey
        | RowId::TransTemplate
        | RowId::TransPointer
        | RowId::TransHeaders => {
            super::textbox::begin(panel, id);
            true
        }
        _ => false,
    }
}

fn secret_error(panel: &Panel) {
    crate::app::message_box(
        Some(panel.hwnd),
        EK::TransKeyError.text(),
        windows::Win32::UI::WindowsAndMessaging::MB_OK | windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
    );
}

/// 切换翻译开关：开启前强制校验，非法配置保持关闭并显示字段错误（TR-13 / SET-01）。
pub(super) fn toggle_enabled(panel: &mut Panel) {
    if panel.config.ocr.translation.enabled {
        panel.config.ocr.translation.enabled = false;
        panel.trans_show_errors = false;
        panel.config_dirty = true;
        return;
    }
    panel.config.ocr.translation.enabled = true;
    let errors = normalize_translation_for_save(&mut panel.config.ocr.translation, panel.has_api_key);
    if errors.is_empty() {
        panel.trans_show_errors = false;
        panel.config_dirty = true;
    } else {
        panel.trans_show_errors = true;
        if panel.section != Section::Translation {
            panel.section = Section::Translation;
            panel.trans_tab = super::controls::TransTab::General;
            panel.hover = None;
        }
    }
}

/// 当前应展示的字段错误：仅在启用中或用户刚尝试开启且失败时显示。
pub(super) fn active_errors(panel: &Panel) -> Vec<FieldError> {
    let settings = &panel.config.ocr.translation;
    if !settings.enabled && !panel.trans_show_errors {
        return Vec::new();
    }
    validate_translation_settings(settings, panel.has_api_key)
}

/// 某字段当前是否有显示中的校验错误（输入框红框提示用）。
pub(super) fn field_invalid(panel: &Panel, field: &str) -> bool {
    active_errors(panel).iter().any(|error| error.field() == field)
}

/// 行 → 配置字段标识（与 `FieldError::field()` 对应）。
pub(super) fn field_of(id: RowId) -> Option<&'static str> {
    Some(match id {
        RowId::TransBaseUrl => "base_url",
        RowId::TransModel => "model",
        RowId::TransTargetLang => "target_language",
        RowId::TransTimeout => "timeout_secs",
        RowId::TransApiKey | RowId::TransClearKey => "api_key",
        RowId::TransTemplate => "request_template",
        RowId::TransPointer => "response_pointer",
        RowId::TransHeaders => "headers",
        _ => return None,
    })
}

fn error_key(error: &FieldError) -> EK {
    match error {
        FieldError::BaseUrlNotHttps => EK::TransErrBaseUrl,
        FieldError::TargetLanguageEmpty => EK::TransErrTargetLang,
        FieldError::ModelEmpty | FieldError::ModelPlaceholderWithoutModel => EK::TransErrModel,
        FieldError::ApiKeyMissing | FieldError::ApiKeyPlaceholderWithoutKey => EK::TransErrApiKey,
        FieldError::TimeoutOutOfRange => EK::TransErrTimeout,
        FieldError::TemplateEmpty
        | FieldError::TemplateInvalidJson
        | FieldError::TemplateNotObject
        | FieldError::UnknownPlaceholder(_) => EK::TransErrTemplate,
        FieldError::PointerEmpty => EK::TransErrPointer,
        FieldError::HeaderNameInvalid | FieldError::HeaderValueInvalid | FieldError::HeaderDuplicate(_) => {
            EK::TransErrHeaders
        }
    }
}

/// 头部/自定义页的只读行绘制：请求提示与字段级校验结果。
pub(super) fn draw_readonly(pixmap: &mut Pixmap, panel: &Panel, row: &Row) -> bool {
    let s = panel.scale;
    let size = 15.0 * s;
    let spec = dwrite::FontSpec::new(size);
    let (text, color) = match row.id {
        RowId::TransTemplateHint => (EK::TransTemplateHint.text().to_string(), panel.palette.text_dim),
        RowId::TransHeadersHint => (EK::TransHeadersHint.text().to_string(), panel.palette.text_dim),
        RowId::TransPointerHint => (EK::TransPointerHint.text().to_string(), panel.palette.text_dim),
        RowId::TransBuiltinHint => (EK::TransBuiltinHint.text().to_string(), panel.palette.text_dim),
        RowId::TransErrors => {
            // 两个子页签都展示完整错误集合（去重），避免某一页显示「配置有效」而实际无法启用。
            let errors = active_errors(panel);
            let shown: Vec<String> = errors.iter().map(|e| error_key(e).text().to_string()).collect();
            let mut dedup: Vec<String> = Vec::new();
            for msg in shown {
                if !dedup.contains(&msg) {
                    dedup.push(msg);
                }
            }
            if !dedup.is_empty() {
                (dedup.join(" · "), ERROR_INK)
            } else if let Some((text, tone)) = super::trans_test::status_text(super::trans_test::status(panel)) {
                let color = match tone {
                    super::trans_test::StatusTone::Dim => panel.palette.text_dim,
                    super::trans_test::StatusTone::Ok => panel.palette.accent,
                    super::trans_test::StatusTone::Error => ERROR_INK,
                };
                (text.to_string(), color)
            } else if panel.config.ocr.translation.provider == ProviderKind::IndexTranslate {
                let hint = if panel.config.ocr.translation.uses_native_image() {
                    EK::TransIndexImageHint.text()
                } else {
                    EK::TransIndexTextHint.text()
                };
                (hint.to_string(), panel.palette.text_dim)
            } else if panel.config.ocr.translation.enabled {
                (EK::TransValid.text().to_string(), panel.palette.accent)
            } else {
                (String::new(), panel.palette.text_dim)
            }
        }
        _ => return false,
    };
    let text = fit_tail(&text, row.control.w as f32 - 8.0 * s, &spec);
    let (w, _) = dwrite::measure(&text, &spec);
    let x = row.control.x + row.control.w - w as i32;
    let y = row.rect.y as f32 + (row.rect.h as f32 - size * 1.2) / 2.0;
    draw_text(pixmap, x as f32, y, &text, size, color);
    true
}

/// 翻译页按钮：清除密钥无已保存密钥时置灰；测试连接在测试中禁用并显示进行中文案。
pub(super) fn button_state(panel: &Panel, id: RowId) -> Option<(String, bool, bool)> {
    match id {
        RowId::TransClearKey => Some((EK::TransClearKey.text().to_string(), panel.has_api_key, false)),
        RowId::TransTest => {
            let testing = super::trans_test::status(panel) == super::trans_test::TestStatus::Testing;
            let text = if testing {
                EK::TransTesting.text()
            } else {
                EK::TransTestBtn.text()
            };
            Some((text.to_string(), !testing, false))
        }
        _ => None,
    }
}

/// 点击「测试连接」：先按当前工作副本做配置校验，合法才在后台发起固定探针请求。
pub(super) fn test_connection(panel: &mut Panel) {
    let errors = validate_translation_settings(&panel.config.ocr.translation, panel.has_api_key);
    if !errors.is_empty() {
        panel.trans_show_errors = true;
        return;
    }
    super::trans_test::start(panel);
}

/// Provider 下拉选项（顺序与 `ProviderKind::ALL` 一致）。
pub(super) fn provider_options() -> Vec<&'static str> {
    ProviderKind::ALL
        .iter()
        .map(|provider| match provider {
            ProviderKind::GoogleGtx => EK::TransProviderGoogle.text(),
            ProviderKind::OpenAiCompatible => EK::TransProviderOpenAi.text(),
            ProviderKind::CustomRest => EK::TransProviderCustom.text(),
            ProviderKind::BingWeb => EK::TransProviderBing.text(),
            ProviderKind::IndexTranslate => EK::TransProviderIndex.text(),
        })
        .collect()
}

/// 下拉选项写回 ProviderKind。
pub(super) fn provider_from_index(index: usize) -> Option<ProviderKind> {
    ProviderKind::ALL.get(index).copied()
}

pub(super) fn provider_index(provider: ProviderKind) -> usize {
    ProviderKind::ALL.iter().position(|item| *item == provider).unwrap_or(0)
}

/// 请求头配置 ↔ 单行输入文本（`Name: value; Name2: value2`）。
pub(super) fn headers_text(headers: &[HeaderEntry]) -> String {
    headers
        .iter()
        .map(|h| format!("{}: {}", h.name, h.value))
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn parse_headers(text: &str) -> Vec<HeaderEntry> {
    text.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once(':') {
            Some((name, value)) => HeaderEntry {
                name: name.trim().to_string(),
                value: value.trim().to_string(),
            },
            None => HeaderEntry {
                name: part.trim().to_string(),
                value: String::new(),
            },
        })
        .collect()
}

/// 应用配置 / 关闭面板前规范化翻译工作副本（非法配置强制关闭翻译开关并显示字段错误）。
pub(super) fn normalize_before_save(panel: &mut Panel) {
    let was_enabled = panel.config.ocr.translation.enabled;
    let errors = normalize_translation_for_save(&mut panel.config.ocr.translation, panel.has_api_key);
    if was_enabled && !errors.is_empty() {
        panel.trans_show_errors = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::panel::controls::{Item, Section, TransTab};
    use crate::theme::Theme;

    fn panel() -> Panel {
        Panel::for_test(Section::Translation, Theme::Dark)
    }

    fn openai_panel() -> Panel {
        let mut p = panel();
        p.config.ocr.translation.provider = ProviderKind::OpenAiCompatible;
        p.config.ocr.translation.base_url = "https://api.example.com/v1/".into();
        p.config.ocr.translation.model = "gpt-4o-mini".into();
        p.config.ocr.translation.target_language = "zh-Hans".into();
        p.config.ocr.translation.timeout_secs = 30;
        p.has_api_key = true;
        p
    }

    #[test]
    fn toggle_rejects_invalid_config_and_shows_field_errors() {
        let mut p = openai_panel();
        p.config.ocr.translation.base_url = "http://insecure.example.com".into();
        toggle_enabled(&mut p);
        assert!(!p.config.ocr.translation.enabled, "非法配置必须保持关闭");
        assert!(p.trans_show_errors, "应保持展示字段错误");
        assert!(
            active_errors(&p)
                .iter()
                .any(|e| matches!(e, FieldError::BaseUrlNotHttps))
        );
        assert!(field_invalid(&p, "base_url"));
        assert!(!field_invalid(&p, "model"));
        assert_eq!(field_of(RowId::TransBaseUrl), Some("base_url"));
        assert_eq!(field_of(RowId::TransApiKey), Some("api_key"));
        assert_eq!(field_of(RowId::TransClearKey), Some("api_key"));
    }

    #[test]
    fn toggle_valid_enables_and_turn_off_clears_errors() {
        let mut p = openai_panel();
        toggle_enabled(&mut p);
        assert!(p.config.ocr.translation.enabled, "合法配置应可开启");
        assert!(!p.trans_show_errors);
        assert!(active_errors(&p).is_empty());
        assert!(p.config_dirty);
        p.config_dirty = false;
        toggle_enabled(&mut p);
        assert!(!p.config.ocr.translation.enabled);
        assert!(!p.trans_show_errors);
        assert!(p.config_dirty);
    }

    #[test]
    fn errors_hidden_while_disabled_until_attempt() {
        let mut p = panel();
        p.config.ocr.translation.base_url = "http://bad.example.com".into();
        assert!(active_errors(&p).is_empty());
        assert!(!field_invalid(&p, "base_url"));
    }

    #[test]
    fn normalize_before_save_disables_invalid_and_marks_errors() {
        let mut p = openai_panel();
        p.config.ocr.translation.enabled = true;
        p.config.ocr.translation.base_url = "http://bad.example.com".into();
        normalize_before_save(&mut p);
        assert!(!p.config.ocr.translation.enabled);
        assert!(p.trans_show_errors);
    }

    #[test]
    fn headers_round_trip_and_malformed_header_fails_validation() {
        let headers = vec![
            HeaderEntry {
                name: "X-Api-Key".into(),
                value: "{{api_key}}".into(),
            },
            HeaderEntry {
                name: "Content-Type".into(),
                value: "application/json".into(),
            },
        ];
        let text = headers_text(&headers);
        assert_eq!(text, "X-Api-Key: {{api_key}}; Content-Type: application/json");
        assert_eq!(parse_headers(&text), headers);
        assert!(parse_headers("   ").is_empty());

        let mut p = panel();
        p.config.ocr.translation.provider = ProviderKind::CustomRest;
        p.config.ocr.translation.base_url = "https://api.example.com/translate".into();
        p.config.ocr.translation.model = "m".into();
        p.config.ocr.translation.target_language = "zh-Hans".into();
        p.config.ocr.translation.timeout_secs = 30;
        p.config.ocr.translation.request_template = "{\"q\":\"{{text}}\"}".into();
        p.config.ocr.translation.response_pointer = "/translation".into();
        p.config.ocr.translation.headers = parse_headers("Bad Header: v");
        p.has_api_key = true;
        let errors = validate_translation_settings(&p.config.ocr.translation, true);
        assert!(
            errors.iter().any(|e| matches!(e, FieldError::HeaderNameInvalid)),
            "非法请求头名应报字段错误：{errors:?}"
        );
        assert!(field_invalid(&p, "headers") == false, "未启用且未尝试开启时不标红");
    }

    #[test]
    fn builtin_provider_hides_credentials_and_enables_without_key() {
        let mut p = panel();
        p.config.ocr.translation.provider = ProviderKind::GoogleGtx;
        p.config.ocr.translation.target_language = "zh-Hans".into();
        p.config.ocr.translation.timeout_secs = 30;
        toggle_enabled(&mut p);
        assert!(p.config.ocr.translation.enabled, "内置服务无需密钥即可开启");
        assert!(!p.trans_show_errors);
        assert!(active_errors(&p).is_empty());
        let layout = p.layout();
        let ids: Vec<RowId> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Row(row) => Some(row.id),
                _ => None,
            })
            .collect();
        assert!(!ids.contains(&RowId::TransBaseUrl));
        assert!(!ids.contains(&RowId::TransModel));
        assert!(!ids.contains(&RowId::TransApiKey));
        assert!(!ids.contains(&RowId::TransClearKey));
        assert!(ids.contains(&RowId::TransBuiltinHint));
        let mut pixmap = tiny_skia::Pixmap::new(840, 552).unwrap();
        let mut drew = false;
        for item in &layout.items {
            if let Item::Row(row) = item {
                drew |= draw_readonly(&mut pixmap, &p, row);
            }
        }
        assert!(drew, "内置提示应可绘制");
    }

    #[test]
    fn index_provider_hides_api_key_and_offers_image_mode_and_connection_test() {
        let mut p = panel();
        p.config.ocr.translation.provider = ProviderKind::IndexTranslate;
        p.config.ocr.translation.target_language = "zh-Hans".into();
        p.has_api_key = false;
        toggle_enabled(&mut p);
        assert!(p.config.ocr.translation.enabled, "Index-Translate 无需密钥即可开启");
        assert!(active_errors(&p).is_empty());
        let layout = p.layout();
        let ids: Vec<RowId> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Row(row) => Some(row.id),
                _ => None,
            })
            .collect();
        for expected in [
            RowId::TransBaseUrl,
            RowId::TransModel,
            RowId::TransImageMode,
            RowId::TransTest,
            RowId::TransErrors,
        ] {
            assert!(ids.contains(&expected), "Index 页缺少 {expected:?}");
        }
        assert!(!ids.contains(&RowId::TransApiKey), "Index 不显示 API Key 输入");
        assert!(!ids.contains(&RowId::TransClearKey), "Index 不显示清除密钥按钮");

        assert_eq!(s_text(transpage_button(&p, RowId::TransTest)), EK::TransTestBtn.text());
        assert!(transpage_button(&p, RowId::TransTest).1);
        p.trans_test.lock().unwrap().status = super::super::trans_test::TestStatus::Testing;
        let (text, enabled, _) = transpage_button(&p, RowId::TransTest);
        assert_eq!(text, EK::TransTesting.text());
        assert!(!enabled, "测试进行中应禁用按钮");
        p.trans_test.lock().unwrap().status = super::super::trans_test::TestStatus::Ok;

        let mut pixmap = tiny_skia::Pixmap::new(840, 552).unwrap();
        let mut drew = false;
        for item in &layout.items {
            if let Item::Row(row) = item {
                drew |= draw_readonly(&mut pixmap, &p, row);
            }
        }
        assert!(drew, "Index 提示与测试状态应可绘制");
        assert_eq!(
            super::super::textbox::text_of(&p, RowId::TransBaseUrl),
            crate::settings::INDEX_TRANSLATE_DEFAULT_BASE_URL
        );
        assert_eq!(
            super::super::textbox::text_of(&p, RowId::TransModel),
            crate::settings::INDEX_TRANSLATE_DEFAULT_MODEL
        );
    }

    fn transpage_button(panel: &Panel, id: RowId) -> (String, bool, bool) {
        button_state(panel, id).unwrap()
    }

    fn s_text(value: (String, bool, bool)) -> String {
        value.0
    }

    #[test]
    fn google_verify_toggles_flip_flags_and_only_show_for_google() {
        let mut p = panel();
        let ids: Vec<RowId> = p
            .layout()
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Row(row) => Some(row.id),
                _ => None,
            })
            .collect();
        assert!(ids.contains(&RowId::TransGoogleVerifyHint));
        assert!(ids.contains(&RowId::TransGoogleVerifyRecovery));
        assert!(p.config.ocr.translation.google_verify_hint);
        assert!(p.config.ocr.translation.google_verify_recovery);
        assert!(on_click(&mut p, RowId::TransGoogleVerifyHint));
        assert!(!p.config.ocr.translation.google_verify_hint);
        assert!(p.config_dirty);
        p.config_dirty = false;
        assert!(on_click(&mut p, RowId::TransGoogleVerifyRecovery));
        assert!(!p.config.ocr.translation.google_verify_recovery);
        assert!(p.config_dirty);

        let q = openai_panel();
        let ids: Vec<RowId> = q
            .layout()
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Row(row) => Some(row.id),
                _ => None,
            })
            .collect();
        assert!(
            !ids.contains(&RowId::TransGoogleVerifyHint),
            "非 Google 服务不显示验证开关"
        );
        assert!(!ids.contains(&RowId::TransGoogleVerifyRecovery));
    }

    #[test]
    fn provider_options_round_trip() {
        let opts = provider_options();
        assert_eq!(opts.len(), ProviderKind::ALL.len());
        for (index, provider) in ProviderKind::ALL.iter().enumerate() {
            assert_eq!(provider_from_index(index), Some(*provider));
            assert_eq!(provider_index(*provider), index);
        }
        assert_eq!(provider_from_index(ProviderKind::ALL.len()), None);
    }

    #[test]
    fn readonly_rows_draw_for_general_and_custom_tabs() {
        for tab in [TransTab::General, TransTab::Custom] {
            let mut p = openai_panel();
            p.trans_tab = tab;
            p.config.ocr.translation.enabled = true;
            let layout = p.layout();
            let mut pixmap = tiny_skia::Pixmap::new(840, 552).unwrap();
            let mut drew = 0;
            for item in &layout.items {
                let Item::Row(r) = item else { continue };
                if draw_readonly(&mut pixmap, &p, r) {
                    drew += 1;
                }
            }
            assert!(drew >= 1, "{tab:?} 应有只读行绘制");
        }
    }
}
