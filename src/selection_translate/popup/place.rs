// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗定位（ADR 0074）：优先选区下方，不足则上方，再试左右；水平方向向左调整，
//! 并完整夹进当前显示器工作区（支持多屏负坐标与不同 DPI）。

use crate::selection_translate::positioning::RectPx;

use super::layout::{GAP_SELECTION_DIP, SHADOW_DIP};

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

/// 把卡片（含阴影）放到选区附近。返回外层窗口左上角（含阴影）。
/// 优先下方，其次上方，再试右侧 / 左侧；水平方向不足时向左调整，最终完整夹进工作区。
pub(super) fn place(
    selection: Option<RectPx>,
    fallback: (i32, i32),
    win_w: i32,
    win_h: i32,
    scale: f32,
    work: RectPx,
) -> (i32, i32) {
    let shadow = px(SHADOW_DIP, scale);
    let card_w = (win_w - 2 * shadow).max(1);
    let card_h = (win_h - 2 * shadow).max(1);
    let gap = px(GAP_SELECTION_DIP, scale);
    let (wx, wy, ww, wh) = work;
    let x_min = wx;
    let x_max = (wx + ww - card_w).max(wx);
    let y_min = wy;
    let y_max = (wy + wh - card_h).max(wy);
    let fits_x = |x: i32| x >= x_min && x <= wx + ww - card_w;
    let fits_y = |y: i32| y >= y_min && y <= wy + wh - card_h;
    let (card_x, card_y) = match selection {
        Some((sx, sy, sw, sh)) => {
            let below = sy.saturating_add(sh).saturating_add(gap);
            let above = sy.saturating_sub(gap).saturating_sub(card_h);
            let right = sx.saturating_add(sw).saturating_add(gap);
            let left = sx.saturating_sub(gap).saturating_sub(card_w);
            let aligned_x = if fits_x(sx) {
                sx
            } else {
                (sx + sw - card_w).clamp(x_min, x_max)
            };
            if fits_y(below) {
                (aligned_x, below)
            } else if fits_y(above) {
                (aligned_x, above)
            } else if fits_x(right) {
                // 左右侧放置只要求水平方向不压住选区；纵向夹进工作区即可。
                (right, sy.clamp(y_min, y_max))
            } else if fits_x(left) {
                (left, sy.clamp(y_min, y_max))
            } else {
                (aligned_x.clamp(x_min, x_max), below.clamp(y_min, y_max))
            }
        }
        None => {
            let x = fallback.0.saturating_add(gap).clamp(x_min, x_max);
            let y = fallback.1.saturating_add(gap).clamp(y_min, y_max);
            (x, y)
        }
    };
    (card_x - shadow, card_y - shadow)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work() -> RectPx {
        (0, 0, 1920, 1080)
    }

    #[test]
    fn prefers_below_selection_and_clamps_horizontally() {
        let (x, y) = place(Some((300, 200, 200, 24)), (0, 0), 392, 220, 1.0, work());
        // 卡片 y = 200+24+8 = 232；外层含阴影偏移 6
        assert_eq!(x, 300 - 6);
        assert_eq!(y, 232 - 6);
    }

    #[test]
    fn flips_above_when_not_enough_below() {
        let (_, y) = place(Some((300, 1000, 200, 24)), (0, 0), 392, 220, 1.0, work());
        let card_y = y + 6;
        assert!(card_y + 208 <= 1080, "应完整落在工作区内");
        assert!(card_y < 1000, "下方放不下时显示在选区上方");
    }

    #[test]
    fn shifts_left_when_selection_near_right_edge_and_stays_in_work() {
        let (x, _) = place(Some((1800, 200, 100, 20)), (0, 0), 392, 220, 1.0, work());
        assert!(x >= 0);
        assert!(x + 392 <= 1920, "右侧不足时向左调整");
    }

    #[test]
    fn handles_negative_coordinate_monitor_and_high_dpi() {
        let work = (-1920, -200, 1920, 1080);
        let (x, y) = place(Some((-1500, -150, 200, 24)), (-1500, -150), 784, 440, 2.0, work);
        assert!(x >= -1920 && y >= -200);
        assert!(x + 784 <= 0 && y + 440 <= 880);
    }

    #[test]
    fn side_placement_keeps_selection_uncovered_when_vertical_space_is_tight() {
        // 选区接近底部且弹窗较高：下方 / 上方都放不下，但左侧够宽，应放左侧且不压住选区。
        let (x, y) = place(Some((1400, 600, 500, 400)), (0, 0), 392, 660, 1.0, work());
        let card_x = x + 6;
        let card_y = y + 6;
        assert!(card_x + 380 <= 1400, "左侧放置不能与选区水平重叠");
        assert!(card_x >= 0 && card_y >= 0 && card_y + 648 <= 1080);
    }

    #[test]
    fn falls_back_near_pointer_without_selection_rect() {
        let (x, y) = place(None, (500, 600), 392, 220, 1.0, work());
        assert_eq!(x + 6, 508);
        assert_eq!(y + 6, 608);
    }
}
