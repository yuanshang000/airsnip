// SPDX-License-Identifier: GPL-3.0-only
//! DBT-004/005：Unicode 分片与原始空白分隔符；拼接不引入额外字符。

use super::Budget;
use crate::translate::TranslateError;

pub const MAX_CHARS: usize = 3000;

pub enum Piece<'a> {
    Local(&'a str),
    Text(&'a str),
}

pub fn split<'a>(text: &'a str, budget: &Budget<'_>) -> Result<Vec<Piece<'a>>, TranslateError> {
    let mut pieces = Vec::new();
    for line in text.split_inclusive('\n') {
        let mut remaining = line;
        while !remaining.is_empty() {
            budget.check()?;
            let mut boundary = remaining.len();
            let mut sentence = None;
            for (count, (offset, character)) in remaining.char_indices().enumerate() {
                if count == MAX_CHARS {
                    boundary = sentence.unwrap_or(offset);
                    break;
                }
                if matches!(character, '。' | '！' | '？' | '.' | '!' | '?' | '；' | ';') {
                    sentence = Some(offset + character.len_utf8());
                }
            }
            let (chunk, tail) = remaining.split_at(boundary);
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                pieces.push(Piece::Local(chunk));
            } else {
                let leading = chunk.len() - chunk.trim_start().len();
                let end = leading + trimmed.len();
                if leading > 0 {
                    pieces.push(Piece::Local(&chunk[..leading]));
                }
                pieces.push(Piece::Text(trimmed));
                if end < chunk.len() {
                    pieces.push(Piece::Local(&chunk[end..]));
                }
            }
            remaining = tail;
        }
    }
    Ok(pieces)
}
