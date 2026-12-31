// SPDX-License-Identifier: GPL-3.0-only
//! 只读文本选择所需的命中测试与选区矩形（RES-01）：复用 `render::text` 的
//! DirectWrite 布局，保证选区高亮、鼠标命中与栅格化字形对齐。

use windows::Win32::Graphics::DirectWrite::DWRITE_HIT_TEST_METRICS;
use windows::core::BOOL;

use super::{FontSpec, approx_caret, create_layout, factory};

/// 一个选区矩形（相对文字左上角）：`(x, y, w, h)`。
pub(crate) type SelectRect = (f32, f32, f32, f32);

fn char_to_utf16(text: &str, char_index: usize) -> usize {
    text.chars().take(char_index).map(char::len_utf16).sum()
}

fn utf16_to_char(text: &str, units: usize) -> usize {
    let mut acc = 0usize;
    for (index, ch) in text.chars().enumerate() {
        let len = ch.len_utf16();
        if acc + len > units {
            return index;
        }
        acc += len;
    }
    text.chars().count()
}

/// 按布局坐标 `(x, y)` 找到最近的 `char` 下标（0..=字符数）。
pub(crate) fn hit_test_char(text: &str, spec: &FontSpec, wrap: Option<f32>, x: f32, y: f32) -> usize {
    let Some(f) = factory() else {
        return approx_hit(text, spec, x);
    };
    let Some(layout) = create_layout(f, text, spec, wrap) else {
        return approx_hit(text, spec, x);
    };
    let (mut trailing, mut inside) = (BOOL(0), BOOL(0));
    let mut metrics = DWRITE_HIT_TEST_METRICS::default();
    if unsafe { layout.HitTestPoint(x, y, &mut trailing, &mut inside, &mut metrics) }.is_err() {
        return approx_hit(text, spec, x);
    }
    let total = text.encode_utf16().count();
    let mut units = metrics.textPosition as usize;
    if trailing.as_bool() {
        units += metrics.length as usize;
    }
    utf16_to_char(text, units.min(total))
}

/// 选中 `[start_char, end_char)` 的视觉矩形（自动处理软换行与每行行高）。
pub(crate) fn selection_rects(
    text: &str,
    spec: &FontSpec,
    wrap: Option<f32>,
    start_char: usize,
    end_char: usize,
) -> Vec<SelectRect> {
    let count = text.chars().count();
    let start = start_char.min(count);
    let end = end_char.min(count);
    if start >= end {
        return Vec::new();
    }
    let start_u = char_to_utf16(text, start);
    let end_u = char_to_utf16(text, end);
    let Some(f) = factory() else {
        return approx_rects(text, spec, start, end);
    };
    let Some(layout) = create_layout(f, text, spec, wrap) else {
        return approx_rects(text, spec, start, end);
    };
    let length = (end_u - start_u) as u32;
    // DirectWrite 的 HitTestTextRange 需要有效缓冲区（传空指针会失败）：按行数逐步扩容。
    let mut cap = 8usize;
    loop {
        let mut metrics = vec![DWRITE_HIT_TEST_METRICS::default(); cap];
        let mut actual = 0u32;
        let result =
            unsafe { layout.HitTestTextRange(start_u as u32, length, 0.0, 0.0, Some(&mut metrics), &mut actual) };
        if result.is_ok() && actual as usize <= cap {
            metrics.truncate(actual as usize);
            return metrics
                .into_iter()
                .filter(|m| m.width > 0.0 && m.height > 0.0)
                .map(|m| (m.left, m.top, m.width, m.height))
                .collect();
        }
        if cap >= 4096 {
            return approx_rects(text, spec, start, end);
        }
        cap *= 4;
    }
}

fn approx_hit(text: &str, spec: &FontSpec, x: f32) -> usize {
    let count = text.chars().count();
    let mut best = 0usize;
    for index in 0..=count {
        let (cx, _) = approx_caret(text, spec, index);
        if cx <= x {
            best = index;
        }
    }
    best
}

fn approx_rects(text: &str, spec: &FontSpec, start: usize, end: usize) -> Vec<SelectRect> {
    let (x0, y0) = approx_caret(text, spec, start);
    let (x1, y1) = approx_caret(text, spec, end);
    let line_h = spec.size * 1.4;
    if (y0 - y1).abs() < 0.5 {
        return vec![(x0.min(x1), y0, (x1 - x0).abs(), line_h)];
    }
    vec![(x0, y0.min(y1), (x1 - x0).abs().max(spec.size), (y1 - y0).abs() + line_h)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> FontSpec {
        FontSpec::new(20.0)
    }

    #[test]
    fn hit_test_clamps_and_handles_surrogate_pairs() {
        let text = "Hello\nWorld";
        assert_eq!(hit_test_char(text, &spec(), Some(300.0), -50.0, -50.0), 0);
        assert_eq!(hit_test_char(text, &spec(), Some(300.0), 10_000.0, 10_000.0), 11);
        assert_eq!(utf16_to_char("😀a", 0), 0);
        assert_eq!(utf16_to_char("😀a", 1), 0);
        assert_eq!(utf16_to_char("😀a", 2), 1);
        assert_eq!(utf16_to_char("😀a", 3), 2);
        assert_eq!(char_to_utf16("😀a", 1), 2);
    }

    #[test]
    fn selection_rects_cover_first_line_and_wrap_to_second() {
        let text = "Hello World";
        let rects = selection_rects("Hello\nWorld", &spec(), Some(300.0), 0, 11);
        assert!(rects.len() >= 2, "跨硬换行选区应产生多行矩形：{rects:?}");
        assert!(rects.iter().all(|(_, _, w, h)| *w > 0.0 && *h > 0.0));
        assert!(
            rects[1..].iter().any(|(_, top, _, _)| *top > rects[0].1),
            "第二行矩形应在第一行下方：{rects:?}"
        );
        let wrapped = selection_rects("Hello World", &spec(), Some(80.0), 0, 11);
        assert!(wrapped.len() >= 2, "窄宽度软换行后选区应跨多行：{wrapped:?}");
        let first = selection_rects("Hello World", &spec(), Some(300.0), 0, 5);
        assert!(!first.is_empty());
        let line = super::super::measure("Hello", &spec()).0;
        assert!(
            (first[0].2 - line).abs() < 3.0,
            "单词选区宽度应贴合文字：{first:?} vs {line}"
        );
        assert!(selection_rects(text, &spec(), Some(80.0), 4, 4).is_empty());
    }
}
