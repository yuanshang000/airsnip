// SPDX-License-Identifier: GPL-3.0-only
//! DBT-003：豆包内部语言枚举；目标不接受繁体中文或自动检测。

use crate::translate::FieldError;

pub const CODES: [&str; 31] = [
    "zh", "en", "ja", "ko", "fr", "de", "es", "th", "ru", "vi", "pt", "it", "id", "ms", "hr", "ar", "hi", "nl", "tr",
    "pl", "tl", "sv", "cs", "he", "da", "fi", "no", "hu", "ro", "el", "uk",
];
const VALUES: [u16; 31] = [
    185, 38, 75, 85, 48, 33, 40, 161, 137, 177, 132, 73, 66, 109, 60, 8, 58, 117, 167, 130, 164, 156, 28, 57, 32, 45,
    113, 62, 136, 37, 173,
];

pub fn code(value: &str, source: bool) -> Result<u16, FieldError> {
    let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
    let normalized = match normalized.as_str() {
        "auto" if source => return Ok(0),
        "zh-cn" | "zh-hans" => "zh",
        "zh-tw" | "zh-hant" | "zh-hk" | "zh-mo" if source => "zh",
        "en-us" | "en-gb" | "en-au" | "en-ca" | "en-nz" | "en-ie" => "en",
        "iw" => "he",
        "fil" => "tl",
        other => other,
    };
    CODES
        .iter()
        .position(|item| *item == normalized)
        .map(|index| VALUES[index])
        .ok_or(if source {
            FieldError::UnsupportedSourceLanguage
        } else {
            FieldError::UnsupportedTargetLanguage
        })
}

pub fn index(value: &str) -> Option<usize> {
    let number = code(value, false).ok()?;
    VALUES.iter().position(|item| *item == number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_codes_aliases_and_target_restrictions_are_explicit() {
        assert_eq!(CODES.len(), 31);
        for (name, expected) in CODES.iter().zip(VALUES) {
            assert_eq!(code(name, false), Ok(expected));
            assert_eq!(code(name, true), Ok(expected));
        }
        for alias in ["zh-CN", "zh-Hans", "zh"] {
            assert_eq!(code(alias, false), Ok(185));
        }
        for alias in ["he", "iw"] {
            assert_eq!(code(alias, false), Ok(57));
        }
        for alias in ["tl", "fil"] {
            assert_eq!(code(alias, false), Ok(164));
        }
        assert_eq!(code("en-US", false), Ok(38));
        assert_eq!(code("auto", true), Ok(0));
        for invalid in ["auto", "zh-TW", "zh-Hant", "zh-HK", "xx", "en-imaginary", ""] {
            assert!(code(invalid, false).is_err(), "{invalid}");
        }
        assert_eq!(code("zh-Hant", true), Ok(185));
        assert!(code("xx", true).is_err());
    }
}
