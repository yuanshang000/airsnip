// SPDX-License-Identifier: GPL-3.0-only
//! 悬浮小圆点绘制与分层上屏（ADR 0074）：纯色圆形、无文字图标、无大阴影；
//! 悬停轻微放大并提亮，按下略暗，颜色可在设置中自定义（默认粉色）。

use tiny_skia::{Paint, PathBuilder, Pixmap, Transform};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::overlay::surface::{convert_rgba_to_bgra, create_dib_surface};

const HOVER_SCALE: f32 = 1.16;

/// 按当前状态上屏一个小圆点。`size` 为窗口边长（含透明命中区），`diameter` 为视觉直径。
#[allow(clippy::too_many_arguments)]
pub(super) fn present(
    hwnd: HWND,
    x: i32,
    y: i32,
    size: i32,
    diameter: i32,
    hover: bool,
    pressed: bool,
    scale: f32,
    rgb: [u8; 3],
) {
    if size <= 0 || diameter <= 0 {
        return;
    }
    let Some(mut pix) = Pixmap::new(size as u32, size as u32) else {
        return;
    };
    let cx = size as f32 / 2.0;
    let cy = size as f32 / 2.0;
    let r = diameter as f32 / 2.0 * if hover && !pressed { HOVER_SCALE } else { 1.0 };
    // 极轻阴影：仅一圈很淡的边，不做大范围投影。
    fill_circle(&mut pix, cx, cy + 0.8 * scale, r + 1.0 * scale, [0, 0, 0, 38]);
    let color = if pressed {
        shade(rgb, 0.86)
    } else if hover {
        shade(rgb, 1.10)
    } else {
        rgb
    };
    fill_circle(&mut pix, cx, cy, r, [color[0], color[1], color[2], 255]);
    unsafe {
        let Ok((mem_dc, bmp, bits)) = create_dib_surface(size as u32, size as u32) else {
            return;
        };
        convert_rgba_to_bgra(pix.data(), bits as usize, size, 0, 0, size, size, 1);
        let screen = GetDC(None);
        if !screen.0.is_null() {
            let pt_dst = POINT { x, y };
            let sz = SIZE { cx: size, cy: size };
            let pt_src = POINT::default();
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                Some(screen),
                Some(&pt_dst),
                Some(&sz),
                Some(mem_dc),
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(None, screen);
        }
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem_dc);
    }
}

fn shade(rgb: [u8; 3], factor: f32) -> [u8; 3] {
    let f = |c: u8| (c as f32 * factor).round().clamp(0.0, 255.0) as u8;
    [f(rgb[0]), f(rgb[1]), f(rgb[2])]
}

fn fill_circle(pix: &mut Pixmap, cx: f32, cy: f32, r: f32, color: [u8; 4]) {
    let Some(path) = PathBuilder::from_circle(cx, cy, r) else {
        return;
    };
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    pix.fill_path(&path, &paint, tiny_skia::FillRule::Winding, Transform::identity(), None);
}
