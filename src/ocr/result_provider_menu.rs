// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口翻译服务类型下拉（与目标语言下拉同一套视觉与交互）：
//! 圆角胶囊触发器 + 自绘浮层；选项顺序与 `ProviderKind::ALL` 一致，选中后写回配置并触发重译。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::HWND;

use crate::i18n::{Key, OverlayKey, t_with};
use crate::ocr::result_style::draw_label;
use crate::ocr::result_unified_model::provider_label;
use crate::ocr::window_ui::WindowCtx;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;
use crate::settings::ProviderKind;
use crate::theme::Palette;

const ITEM_H: f32 = 30.0;
const PAD: f32 = 5.0;
const MARGIN: f32 = 24.0;
const FONT: f32 = 15.0;
const H_PAD: f32 = 14.0;

/// 结果窗口内的服务类型下拉状态（挂在 `WindowCtx` 上）。
#[derive(Default)]
pub(super) struct ProviderMenuState {
    pub(super) open: bool,
    pub(super) hover: Option<usize>,
    pub(super) geom: Option<ProviderMenuGeom>,
    /// 菜单展开时按下鼠标后吞掉随后的抬起，避免穿透触发下层按钮。
    pub(super) suppress_click_up: bool,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct ProviderMenuGeom {
    pub(super) list: SelRect,
    item_h: i32,
    pad: i32,
    pub(super) visible: usize,
}

impl ProviderMenuGeom {
    fn item_rect(&self, local: usize) -> SelRect {
        SelRect {
            x: self.list.x + self.pad,
            y: self.list.y + self.pad + local as i32 * self.item_h,
            w: self.list.w - self.pad * 2,
            h: self.item_h,
        }
    }

    /// 鼠标位置命中的选项下标；不在列表内返回 `None`。
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.list.x || x >= self.list.x + self.list.w || y < self.list.y || y >= self.list.y + self.list.h {
            return None;
        }
        if y < self.list.y + self.pad {
            return None;
        }
        let local = ((y - self.list.y - self.pad) / self.item_h.max(1)) as usize;
        (local < self.visible).then_some(local)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct ProviderMenuView {
    pub(super) open: bool,
    pub(super) hover: Option<usize>,
}

pub(super) fn open_menu(state: &mut ProviderMenuState) {
    state.open = true;
    state.hover = None;
}

pub(super) fn close_menu(state: &mut ProviderMenuState) {
    state.open = false;
    state.hover = None;
}

fn layout(anchor: SelRect, win_w: i32, win_h: i32, scale: f32) -> ProviderMenuGeom {
    let s = scale;
    let n = ProviderKind::ALL.len();
    let item_h = (ITEM_H * s).max(1.0) as i32;
    let pad = (PAD * s) as i32;
    let margin = (MARGIN * s) as i32;
    let room = (win_h - 2 * margin - pad * 2).max(item_h);
    let cap = (room / item_h.max(1)).max(1) as usize;
    let visible = n.min(cap).max(1);
    let spec = dwrite::FontSpec::new(FONT * s);
    let mut w = anchor.w;
    for provider in ProviderKind::ALL.iter().take(visible) {
        let tw = dwrite::measure(provider_label(*provider), &spec).0 as i32 + 2 * (H_PAD * s) as i32;
        w = w.max(tw);
    }
    let x = (anchor.x + anchor.w - w).clamp(margin, (win_w - margin - w).max(margin));
    let h = item_h * visible as i32 + pad * 2;
    let below = anchor.y + anchor.h + (2.0 * s) as i32;
    let above = anchor.y - h - (2.0 * s) as i32;
    let y = if below + h <= win_h - margin {
        below
    } else if above >= margin {
        above
    } else {
        (win_h - margin - h).max(margin)
    };
    ProviderMenuGeom {
        list: SelRect { x, y, w, h },
        item_h,
        pad,
        visible,
    }
}

/// 绘制展开列表（画在窗口所有内容之上），返回本次几何供命中测试。
pub(super) fn paint_list(
    pixmap: &mut Pixmap,
    anchor: SelRect,
    current: ProviderKind,
    view: ProviderMenuView,
    scale: f32,
    p: &Palette,
) -> ProviderMenuGeom {
    let win_w = pixmap.width() as i32;
    let win_h = pixmap.height() as i32;
    let geom = layout(anchor, win_w, win_h, scale);
    let s = scale;
    rounded_rect(
        pixmap,
        geom.list,
        (8.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(p.border),
    );
    for (local, provider) in ProviderKind::ALL.iter().take(geom.visible).enumerate() {
        let r = geom.item_rect(local);
        let selected = *provider == current;
        if selected {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.accent_soft, None);
        } else if view.hover == Some(local) {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.row_hover, None);
        }
        let ink = if selected { p.accent } else { p.text };
        let size = FONT * s;
        let y = r.y as f32 + (r.h as f32 - size * 1.2) / 2.0;
        draw_label(
            pixmap,
            r.x as f32 + H_PAD * s,
            y,
            provider_label(*provider),
            size,
            false,
            ink,
        );
    }
    geom
}

/// 更新悬停选项；返回悬停项是否变化（需要重绘）。
pub(super) fn update_hover(ctx: &mut WindowCtx, x: i32, y: i32) -> bool {
    let hover = ctx.provider_menu.geom.and_then(|geom| geom.hit(x, y));
    let changed = ctx.provider_menu.hover != hover;
    ctx.provider_menu.hover = hover;
    changed
}

/// 展开态下的鼠标按下：命中选项则切换服务并提示，否则只收起；总是消费这次点击。
pub(super) fn on_mouse_down(hwnd: HWND, ctx: &mut WindowCtx, x: i32, y: i32) -> bool {
    if !ctx.provider_menu.open {
        return false;
    }
    if let Some(index) = ctx.provider_menu.geom.and_then(|geom| geom.hit(x, y))
        && let Some(provider) = ProviderKind::ALL.get(index).copied()
    {
        crate::ocr::result_translate::set_provider(provider);
        let name = provider_label(provider);
        let text = t_with(Key::Overlay(OverlayKey::OcrToastProvider), &[("name", name)]);
        crate::ocr::result_toast::show(hwnd, ctx, text);
    }
    ctx.provider_menu.open = false;
    ctx.provider_menu.hover = None;
    ctx.provider_menu.suppress_click_up = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor() -> SelRect {
        SelRect {
            x: 400,
            y: 120,
            w: 170,
            h: 30,
        }
    }

    #[test]
    fn provider_menu_lists_all_services_and_fits_window() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (w, h) = ((760.0 * scale) as i32, (620.0 * scale) as i32);
            let a = SelRect {
                x: (380.0 * scale) as i32,
                y: (120.0 * scale) as i32,
                w: (170.0 * scale) as i32,
                h: (30.0 * scale) as i32,
            };
            let geom = layout(a, w, h, scale);
            assert_eq!(geom.visible, ProviderKind::ALL.len(), "@{scale}x 应显示全部服务");
            assert!(
                geom.list.x >= 0 && geom.list.x + geom.list.w <= w,
                "@{scale}x 列表越界：{geom:?}"
            );
            assert!(
                geom.list.y >= 0 && geom.list.y + geom.list.h <= h,
                "@{scale}x 列表越界：{geom:?}"
            );
        }
    }

    #[test]
    fn provider_menu_opens_above_footer_and_stays_inside_window() {
        let (w, h) = (760, 620);
        let mut pixmap = Pixmap::new(w as u32, h as u32).unwrap();
        let footer_anchor = SelRect {
            x: 520,
            y: 560,
            w: 208,
            h: 30,
        };
        let view = ProviderMenuView {
            open: true,
            hover: Some(1),
        };
        let geom = paint_list(
            &mut pixmap,
            footer_anchor,
            ProviderKind::GoogleGtx,
            view,
            1.0,
            &crate::theme::LIGHT,
        );
        assert!(
            geom.list.y + geom.list.h <= footer_anchor.y,
            "页脚下方空间不足时应向上展开"
        );
        assert!(geom.list.y >= 0 && geom.list.x >= 0);
        assert!(geom.list.x + geom.list.w <= w);
    }

    #[test]
    fn provider_menu_hit_and_close_state() {
        let geom = layout(anchor(), 760, 620, 1.0);
        let r = geom.item_rect(2);
        assert_eq!(geom.hit(r.x + 4, r.y + 4), Some(2));
        assert_eq!(geom.hit(geom.list.x - 2, geom.list.y + 4), None);
        let mut ctx = WindowCtx::new();
        ctx.provider_menu.open = true;
        ctx.provider_menu.geom = Some(geom);
        // 选择项写回配置由 `on_mouse_down` 走配置路径，这里验证未命中时只收起并吞掉抬起
        let hwnd = HWND(core::ptr::null_mut());
        assert!(on_mouse_down(hwnd, &mut ctx, 0, 0));
        assert!(!ctx.provider_menu.open && ctx.provider_menu.suppress_click_up);
        let mut state = ProviderMenuState::default();
        open_menu(&mut state);
        assert!(state.open);
        close_menu(&mut state);
        assert!(!state.open && state.hover.is_none());
    }
}
