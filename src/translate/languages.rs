// SPDX-License-Identifier: GPL-3.0-only
//! Google 翻译支持的目标语言目录（设置页下拉与结果窗口菜单共用）：
//! 顺序固定为简体中文、英语、俄语、韩语、日语，其后为 Google 返回的其余语言顺序。
//! 语言代码表在 `codes`，显示名按当前界面语言查 `i18n` 的四语名称表。

mod codes;
use crate::settings::ProviderKind;

pub fn codes_for(provider: ProviderKind) -> &'static [&'static str] {
    if provider == ProviderKind::DoubaoIme {
        &super::doubao::languages::CODES
    } else {
        &LANGUAGES
    }
}

pub fn names_for(provider: ProviderKind) -> Vec<&'static str> {
    codes_for(provider)
        .iter()
        .map(|code| {
            if provider == ProviderKind::DoubaoIme && *code == "zh" {
                crate::i18n::ExtraSettingsKey::TransDoubaoChinese.text()
            } else {
                names()[index_of(code).expect("provider language must be localized")]
            }
        })
        .collect()
}

pub fn index_for(provider: ProviderKind, code: &str) -> Option<usize> {
    if provider == ProviderKind::DoubaoIme {
        super::doubao::languages::index(code)
    } else {
        index_of(code)
    }
}

pub fn display_for(provider: ProviderKind, code: &str) -> String {
    index_for(provider, code)
        .map(|index| names_for(provider)[index].to_owned())
        .unwrap_or_else(|| display_name(code))
}

pub use codes::LANGUAGES;

/// 默认目标语言（简体中文）。
pub const DEFAULT_TARGET: &str = "zh-CN";

/// 当前界面语言下、与 `LANGUAGES` 同下标的显示名。
pub fn names() -> &'static [&'static str] {
    crate::i18n::target_language_names(crate::i18n::current())
}

/// 配置值在语言表中的下标；兼容旧写法（`zh-Hans` / `zh-Hant` / `en-US` 等）。
pub fn index_of(code: &str) -> Option<usize> {
    let normalized = normalize(code);
    if normalized.is_empty() {
        return None;
    }
    if let Some(index) = LANGUAGES.iter().position(|c| c.eq_ignore_ascii_case(&normalized)) {
        return Some(index);
    }
    // 未知区域变体按主语言回落（如 `en-US` → `en`）。
    let primary = normalized.split('-').next().unwrap_or("");
    if primary == normalized || primary.is_empty() {
        return None;
    }
    LANGUAGES.iter().position(|c| c.eq_ignore_ascii_case(primary))
}

/// 显示名：已知代码按当前界面语言取本地化名称，未知代码原样返回。
pub fn display_name(code: &str) -> String {
    match index_of(code) {
        Some(index) => names()[index].to_string(),
        None => code.trim().to_string(),
    }
}

fn normalize(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase().replace('_', "-");
    match lower.as_str() {
        "zh" | "zh-hans" | "zh-cn" | "zh-sg" => "zh-CN".into(),
        "zh-hant" | "zh-tw" | "zh-hk" | "zh-mo" => "zh-TW".into(),
        // Google 语言表沿用旧代码
        "he" => "iw".into(),
        "jv" => "jw".into(),
        _ => lower,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_starts_with_requested_languages() {
        assert_eq!(LANGUAGES.len(), 249, "应为 Google 翻译支持的全部目标语言");
        assert_eq!(&LANGUAGES[..5], ["zh-CN", "en", "ru", "ko", "ja"]);
        assert_eq!(DEFAULT_TARGET, LANGUAGES[0], "默认必须是简体中文");
        let mut unique = LANGUAGES.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), LANGUAGES.len(), "语言代码不得重复");
    }

    #[test]
    fn legacy_codes_map_to_catalog_entries() {
        assert_eq!(index_of("zh-Hans"), Some(0));
        assert_eq!(index_of("zh-Hans"), index_of("zh-CN"));
        assert_eq!(index_of("zh-Hant"), index_of("zh-TW"));
        assert_eq!(index_of("en-US"), Some(1));
        assert_eq!(index_of("ru-RU"), Some(2));
        assert_eq!(index_of("iw"), index_of("he"));
        assert_eq!(index_of("  "), None);
        assert_eq!(index_of("not-a-language"), None);
    }

    #[test]
    fn every_language_has_localized_name() {
        for lang in crate::i18n::Lang::ALL {
            let names = crate::i18n::target_language_names(lang);
            assert_eq!(names.len(), LANGUAGES.len(), "{lang:?} 名称表数量不符");
            for (name, code) in names.iter().zip(LANGUAGES.iter()) {
                assert!(!name.trim().is_empty(), "{lang:?} 缺名称：{code}");
            }
        }
    }
}
