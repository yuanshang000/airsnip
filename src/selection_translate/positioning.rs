// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮小圆点几何与多屏 / DPI / 负坐标定位（纯计算，便于单测）。
//! 视觉直径 8–12 DIP（默认 10），命中区放大到约 2.2 倍且最小 24 DIP，悬停轻微放大。

/// 物理像素矩形 `(left, top, width, height)`。
pub type RectPx = (i32, i32, i32, i32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// 分层窗口左上角（含透明命中边距）。
    pub window_x: i32,
    pub window_y: i32,
    /// 窗口边长（透明命中区）。
    pub window_size: i32,
    /// 视觉圆到窗口边缘的透明边距。
    pub pad: i32,
    /// 视觉圆直径（物理像素）。
    pub diameter: i32,
    /// 放大后的命中区直径（物理像素）。
    pub hit_diameter: i32,
}

/// 小圆点与选区之间的间距（DIP）。
pub const GAP_DIP: f32 = 4.0;
/// 命中区最小直径（DIP）。
pub const MIN_HIT_DIP: f32 = 24.0;

/// 计算悬浮球位置：优先贴选区右下角外侧（不遮挡选中的文字）；无选区矩形时退回鼠标松开点。
/// 结果始终完整落在当前显示器工作区内，支持负坐标副屏。
pub fn place(
    selection: Option<RectPx>,
    fallback: (i32, i32),
    button_size_dip: u32,
    dpi: u32,
    work: RectPx,
) -> Placement {
    let scale = dpi.max(48) as f32 / 96.0;
    let diameter = ((button_size_dip as f32 * scale).round() as i32).clamp(6, 64);
    let hit_diameter = ((diameter as f32 * 2.2).round() as i32).max((MIN_HIT_DIP * scale).round() as i32);
    let pad = ((hit_diameter - diameter) / 2).max(0);
    let window_size = hit_diameter;
    let gap = ((GAP_DIP * scale).round() as i32).max(2);
    let (wx0, wy0, ww, wh) = work;
    let (mut cx, mut cy) = match selection {
        Some((x, y, w, h)) => {
            // 视觉圆外接正方形放在选区右下角外侧，保证不压住选区文字。
            let right_end = x.saturating_add(w);
            let bottom_end = y.saturating_add(h);
            let mut cx = right_end.saturating_add(gap);
            let mut cy = bottom_end.saturating_add(gap);
            if cx + diameter > wx0 + ww {
                cx = x.saturating_sub(gap + diameter);
            }
            if cy + diameter > wy0 + wh {
                cy = y.saturating_sub(gap + diameter);
            }
            (cx, cy)
        }
        None => (fallback.0.saturating_add(gap), fallback.1.saturating_add(gap)),
    };
    // 夹取窗口（含透明边距）完整进入工作区。
    let max_wx = wx0 + ww - window_size;
    let max_wy = wy0 + wh - window_size;
    let win_x = (cx - pad).clamp(wx0, max_wx.max(wx0));
    let win_y = (cy - pad).clamp(wy0, max_wy.max(wy0));
    let _ = (&mut cx, &mut cy);
    Placement {
        window_x: win_x,
        window_y: win_y,
        window_size,
        pad,
        diameter,
        hit_diameter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_dot_is_small_and_hit_area_is_enlarged() {
        let p = place(Some((100, 100, 120, 20)), (110, 115), 10, 96, (0, 0, 1920, 1080));
        assert_eq!(p.diameter, 10);
        assert!(p.hit_diameter >= 24, "命中区应放大到至少 24 DIP");
        assert_eq!(p.window_size, p.hit_diameter);
        // 视觉圆左上角在选区右下角外侧 4 DIP，不遮挡选区
        let vis_x = p.window_x + p.pad;
        let vis_y = p.window_y + p.pad;
        assert_eq!(vis_x, 100 + 120 + 4);
        assert_eq!(vis_y, 100 + 20 + 4);
    }

    #[test]
    fn avoids_covering_selection_at_screen_edge() {
        let work = (0, 0, 1920, 1080);
        let p = place(Some((1800, 1040, 100, 20)), (0, 0), 10, 96, work);
        let vis_x = p.window_x + p.pad;
        let vis_y = p.window_y + p.pad;
        // 放不下右下角时翻到选区左上方（或至少不落在选区内）
        let inside = vis_x < 1900 && vis_x + p.diameter > 1800 && vis_y < 1060 && vis_y + p.diameter > 1040;
        assert!(!inside, "小圆点不应盖住选区: {p:?}");
    }

    #[test]
    fn falls_back_to_mouse_point() {
        let p = place(None, (500, 600), 10, 96, (0, 0, 1920, 1080));
        assert_eq!((p.window_x + p.pad, p.window_y + p.pad), (504, 604));
    }

    #[test]
    fn clamps_inside_work_area_at_all_edges_and_negative_screens() {
        let work = (-1920, -200, 1920, 1080);
        let right_bottom = place(Some((1800, 980, 200, 100)), (0, 0), 10, 96, work);
        assert!(right_bottom.window_x >= work.0);
        assert!(right_bottom.window_y >= work.1);
        assert!(right_bottom.window_x + right_bottom.window_size <= work.0 + work.2);
        assert!(right_bottom.window_y + right_bottom.window_size <= work.1 + work.3);
        let negative = place(None, (-1900, -180), 10, 96, work);
        assert!(negative.window_x >= -1920 && negative.window_y >= -200);
    }

    #[test]
    fn scales_with_dpi() {
        let p = place(None, (100, 100), 10, 144, (0, 0, 2000, 2000));
        assert_eq!(p.diameter, 15);
        assert!(p.hit_diameter >= 36);
    }
}
