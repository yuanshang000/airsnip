// SPDX-License-Identifier: GPL-3.0-only
//! RFC 6901 JSON Pointer 解析（ADR 0069 / TR-05）。

use serde_json::Value;

/// JSON Pointer 解析失败类别。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PointerError {
    Empty,
    NotAbsolute,
    InvalidEscape,
    NotFound,
    NotString,
}

/// 解析 JSON Pointer 并取出目标字符串（不 trim；调用方负责 trim 与空校验）。
pub fn resolve_json_pointer<'a>(value: &'a Value, pointer: &str) -> Result<&'a str, PointerError> {
    if pointer.is_empty() {
        return Err(PointerError::Empty);
    }
    if !pointer.starts_with('/') {
        return Err(PointerError::NotAbsolute);
    }
    let mut cur = value;
    for raw in pointer[1..].split('/') {
        let mut token = String::new();
        let mut chars = raw.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                let Some(escaped) = chars.next() else {
                    return Err(PointerError::InvalidEscape);
                };
                match escaped {
                    '0' => token.push('~'),
                    '1' => token.push('/'),
                    _ => return Err(PointerError::InvalidEscape),
                }
            } else {
                token.push(ch);
            }
        }
        cur = match cur {
            Value::Object(m) => m.get(&token).ok_or(PointerError::NotFound)?,
            Value::Array(a) => parse_array_index(&token)
                .and_then(|n| a.get(n))
                .ok_or(PointerError::NotFound)?,
            _ => return Err(PointerError::NotFound),
        };
    }
    cur.as_str().ok_or(PointerError::NotString)
}

/// RFC 6901 数组下标只能是 `0` 或不带前导零的十进制数字；`+1`、`01`、`-1` 一律非法。
fn parse_array_index(token: &str) -> Option<usize> {
    let bytes = token.as_bytes();
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    token.parse::<usize>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn array_index_requires_rfc6901_form() {
        let value = json!({"a": ["zero", "one", "ten"]});
        assert_eq!(resolve_json_pointer(&value, "/a/0"), Ok("zero"));
        assert_eq!(resolve_json_pointer(&value, "/a/1"), Ok("one"));
        for invalid in ["/a/+1", "/a/01", "/a/-1", "/a/00", "/a/ 1", "/a/3"] {
            assert_eq!(
                resolve_json_pointer(&value, invalid),
                Err(PointerError::NotFound),
                "{invalid}"
            );
        }
        assert_eq!(parse_array_index("10"), Some(10));
        assert_eq!(parse_array_index(""), None);
    }
}
