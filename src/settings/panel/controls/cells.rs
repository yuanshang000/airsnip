// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板多列单元格几何（ADR 0068 / issue #325）：标签量宽缓存与单元格控件定位。

use crate::overlay::geometry::SelRect;

use super::{CELL_GAP, CELL_PAD, Row, RowId, RowKind, TOGGLE_W, hover_rect};

/// 单元格标签量宽（带缓存：鼠标悬停 / 重绘会反复构建布局，每格直接调 DWrite 太浪费）。
/// 键用字面量指针 + 长度 + 缩放 + 当前语言：界面文案都是 `&'static str` 字面量，同串地址稳定。
fn cell_label_w(label: &'static str, s: f32) -> i32 {
    type Key = (usize, usize, i32, crate::i18n::Lang);
    static CACHE: std::sync::Mutex<Vec<(Key, i32)>> = std::sync::Mutex::new(Vec::new());
    let key: Key = (
        label.as_ptr() as usize,
        label.len(),
        (s * 1000.0) as i32,
        crate::i18n::current(),
    );
    if let Ok(guard) = CACHE.lock()
        && let Some((_, w)) = guard.iter().find(|(k, _)| *k == key)
    {
        return *w;
    }
    let spec = crate::render::text::FontSpec::new(16.0 * s);
    let (lw, _) = crate::render::text::measure(label, &spec);
    let w = lw as i32;
    if let Ok(mut guard) = CACHE.lock() {
        if guard.len() >= 64 {
            guard.remove(0);
        }
        guard.push((key, w));
    }
    w
}

/// 多列单元格（工具栏页开关 / 通用页开关 / 外观页单选，issue #325）：标签在左、控件紧跟
/// 标签右侧（`CELL_GAP`），整格可点。控件不贴格子右缘：加宽后格子变宽，贴右缘会让开关
/// 离右邻标签更近、分不清归属（issue #325 反馈）。`kind` 决定控件画什么（`Toggle` / `Radio`），
/// 几何同一套。`alt` 是动态文案的另一态：定位取两态较长者，避免开态文字更长时压到控件。
pub(crate) fn mk_cell(
    kind: RowKind,
    id: RowId,
    label: &'static str,
    alt: Option<&'static str>,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    s: f32,
) -> Row {
    let cellpad = (CELL_PAD as f32 * s) as i32;
    let tw = (TOGGLE_W as f32 * s) as i32;
    let gap = (CELL_GAP as f32 * s) as i32;
    let (content_l, content_r) = (x + cellpad, x + w - cellpad);
    let label_w = cell_label_w(label, s).max(alt.map_or(0, |a| cell_label_w(a, s)));
    // 列数按需宽算（含 gap），clamp 只是兜底：不让控件越出内容区
    let cx = (content_l + label_w + gap).clamp(content_l, (content_r - tw).max(content_l));
    Row {
        id,
        kind,
        label,
        label_pad: cellpad,
        hover: hover_rect(content_l, content_r, y, h, s),
        rect: SelRect { x, y, w, h },
        control: SelRect { x: cx, y, w: tw, h },
        // 只有键帽行带清除按钮；这里给零尺寸，命中测试永不命中
        clear: SelRect { x: 0, y: 0, w: 0, h: 0 },
    }
}
