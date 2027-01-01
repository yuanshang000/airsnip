// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口目标语言下拉（与设置面板下拉同一套视觉与交互）：圆角胶囊触发器 +
//! 自绘浮层，最多显示 8 项、滚轮滚动、悬停 / 点击项，点列表外只收起不穿透。
//! 语言列表与名称取自 `translate::languages`（Google 翻译支持的全部语言）。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::HWND;

use crate::i18n::{Key, OverlayKey, t_with};
use crate::ocr::result_style::draw_label;
use crate::ocr::window_ui::WindowCtx;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text as dwrite;
use crate::theme::Palette;
use crate::translate::languages;

pub(super) const MAX_VISIBLE: usize = 8;
const ITEM_H: f32 = 30.0;
const PAD: f32 = 5.0;
const MARGIN: f32 = 24.0;
const FONT: f32 = 15.0;
const H_PAD: f32 = 14.0;

/// 结果窗口内的下拉状态（挂在 `WindowCtx` 上）。
#[derive(Default)]
pub(super) struct LangMenuState {
    pub(super) provider: crate::settings::ProviderKind,
    pub(super) open: bool,
    pub(super) scroll: usize,
    pub(super) hover: Option<usize>,
    pub(super) geom: Option<LangMenuGeom>,
    /// 菜单展开时按下鼠标后吞掉随后的抬起，避免穿透触发下层按钮。
    pub(super) suppress_click_up: bool,
}

/// 展开列表的几何（绘制与命中共用同一份）。
#[derive(Debug, Clone, Copy)]
pub(super) struct LangMenuGeom {
    pub(super) list: SelRect,
    item_h: i32,
    pad: i32,
    pub(super) visible: usize,
    pub(super) offset: usize,
}

impl LangMenuGeom {
    fn item_rect(&self, local: usize) -> SelRect {
        SelRect {
            x: self.list.x + self.pad,
            y: self.list.y + self.pad + local as i32 * self.item_h,
            w: self.list.w - self.pad * 2,
            h: self.item_h,
        }
    }

    /// 鼠标位置命中的全局选项下标；不在列表内返回 `None`。
    pub(super) fn hit(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.list.x || x >= self.list.x + self.list.w || y < self.list.y || y >= self.list.y + self.list.h {
            return None;
        }
        if y < self.list.y + self.pad {
            return None;
        }
        let local = ((y - self.list.y - self.pad) / self.item_h.max(1)) as usize;
        (local < self.visible).then_some(self.offset + local)
    }
}

/// 传给绘制函数的下拉视图快照。
#[derive(Clone, Copy, Default)]
pub(super) struct LangMenuView {
    pub(super) provider: crate::settings::ProviderKind,
    pub(super) open: bool,
    pub(super) scroll: usize,
    pub(super) hover: Option<usize>,
}

/// 打开下拉：把当前选中项滚进可见区（与设置页一致）。
pub(super) fn open_menu(state: &mut LangMenuState, current_code: &str) {
    let total = languages::codes_for(state.provider).len();
    let visible = MAX_VISIBLE.min(total).max(1);
    state.open = true;
    state.hover = None;
    state.scroll = match languages::index_for(state.provider, current_code) {
        Some(index) if total > visible => index.min(total - visible),
        _ => 0,
    };
}

pub(super) fn close_menu(state: &mut LangMenuState) {
    state.open = false;
    state.hover = None;
    state.scroll = 0;
}

/// 触发器胶囊宽度（与设置页下拉同宽：文字 + 24px 内边距）。
pub(super) fn trigger_width(name: &str, scale: f32) -> i32 {
    let label = format!("{name}   \u{25be}");
    let (tw, _) = dwrite::measure(&label, &dwrite::FontSpec::new(FONT * scale));
    (tw + 24.0 * scale).round() as i32
}

/// 触发器胶囊：与设置页下拉胶囊同款（窗口底色 + 描边，展开时强调色）。
pub(super) fn draw_trigger(pixmap: &mut Pixmap, rect: SelRect, name: &str, open: bool, p: &Palette, scale: f32) {
    let label = format!("{name}   \u{25be}");
    let s = scale;
    rounded_rect(
        pixmap,
        rect,
        (6.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(if open { p.accent } else { p.border }),
    );
    let size = FONT * s;
    let (tw, th) = dwrite::measure(&label, &dwrite::FontSpec::new(size));
    let ink = if open { p.accent } else { p.text };
    draw_label(
        pixmap,
        rect.x as f32 + (rect.w as f32 - tw) / 2.0,
        rect.y as f32 + (rect.h as f32 - th) / 2.0,
        &label,
        size,
        false,
        ink,
    );
}

fn layout_for(
    anchor: SelRect,
    win_w: i32,
    win_h: i32,
    scale: f32,
    scroll: usize,
    provider: crate::settings::ProviderKind,
) -> LangMenuGeom {
    let s = scale;
    let names = languages::names_for(provider);
    let n = names.len();
    let item_h = (ITEM_H * s) as i32;
    let pad = (PAD * s) as i32;
    let margin = (MARGIN * s) as i32;
    let room = (win_h - 2 * margin - pad * 2).max(item_h);
    let cap = (room / item_h.max(1)).max(1) as usize;
    let visible = n.min(cap.min(MAX_VISIBLE)).max(1);
    let offset = scroll.min(n.saturating_sub(visible));
    let spec = dwrite::FontSpec::new(FONT * s);
    let mut w = anchor.w;
    for name in names.iter().skip(offset).take(visible) {
        w = w.max(dwrite::measure(name, &spec).0 as i32 + 2 * (H_PAD * s) as i32);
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
    LangMenuGeom {
        list: SelRect { x, y, w, h },
        item_h,
        pad,
        visible,
        offset,
    }
}

/// 绘制展开列表（画在窗口所有内容之上），返回本次几何供命中测试。
pub(super) fn paint_list(
    pixmap: &mut Pixmap,
    anchor: SelRect,
    current_code: &str,
    view: LangMenuView,
    scale: f32,
    p: &Palette,
) -> LangMenuGeom {
    let win_w = pixmap.width() as i32;
    let win_h = pixmap.height() as i32;
    let geom = layout_for(anchor, win_w, win_h, scale, view.scroll, view.provider);
    let s = scale;
    let p_rect = geom.list;
    rounded_rect(
        pixmap,
        p_rect,
        (8.0 * s) as f32,
        [p.bg[0], p.bg[1], p.bg[2], 255],
        Some(p.border),
    );
    let current = languages::index_for(view.provider, current_code);
    let names = languages::names_for(view.provider);
    let size = FONT * s;
    for local in 0..geom.visible {
        let index = geom.offset + local;
        let Some(name) = names.get(index) else { break };
        let r = geom.item_rect(local);
        if Some(index) == current {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.accent_soft, None);
        } else if view.hover == Some(index) {
            rounded_rect(pixmap, r, (5.0 * s) as f32, p.row_hover, None);
        }
        let ink = if Some(index) == current { p.accent } else { p.text };
        let y = r.y as f32 + (r.h as f32 - size * 1.2) / 2.0;
        draw_label(pixmap, r.x as f32 + H_PAD * s, y, name, size, false, ink);
    }
    geom
}

/// 展开态下的鼠标按下：命中选项则选择并重译，否则只收起；总是消费这次点击。
pub(super) fn on_mouse_down(hwnd: HWND, ctx: &mut WindowCtx, x: i32, y: i32) -> bool {
    if !ctx.lang_menu.open {
        return false;
    }
    if let Some(index) = ctx.lang_menu.geom.and_then(|geom| geom.hit(x, y))
        && let Some(code) = languages::codes_for(ctx.lang_menu.provider).get(index)
    {
        crate::ocr::result_translate::set_target_language(code);
        let name = languages::display_for(ctx.lang_menu.provider, code);
        let text = t_with(Key::Overlay(OverlayKey::OcrToastTargetLanguage), &[("lang", &name)]);
        crate::ocr::result_toast::show(hwnd, ctx, text);
    }
    ctx.lang_menu.open = false;
    ctx.lang_menu.hover = None;
    ctx.lang_menu.scroll = 0;
    ctx.lang_menu.suppress_click_up = true;
    true
}

/// 展开态下的滚轮：每次滚动一项。
pub(super) fn on_wheel(ctx: &mut WindowCtx, delta: i32) -> bool {
    if !ctx.lang_menu.open {
        return false;
    }
    let Some(geom) = ctx.lang_menu.geom else {
        return false;
    };
    let max_scroll = languages::codes_for(ctx.lang_menu.provider)
        .len()
        .saturating_sub(geom.visible);
    let cur = ctx.lang_menu.scroll.min(max_scroll);
    let next = if delta > 0 {
        cur.saturating_sub(1)
    } else {
        (cur + 1).min(max_scroll)
    };
    if next != cur {
        ctx.lang_menu.scroll = next;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    fn layout(
        anchor: crate::overlay::geometry::SelRect,
        width: i32,
        height: i32,
        scale: f32,
        scroll: usize,
    ) -> super::LangMenuGeom {
        super::layout_for(
            anchor,
            width,
            height,
            scale,
            scroll,
            crate::settings::ProviderKind::GoogleGtx,
        )
    }
    use super::*;

    fn anchor() -> SelRect {
        SelRect {
            x: 160,
            y: 90,
            w: 140,
            h: 26,
        }
    }

    #[test]
    fn menu_shows_at_most_eight_items_and_fits_window() {
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let (w, h) = ((760.0 * scale) as i32, (620.0 * scale) as i32);
            let a = SelRect {
                x: (160.0 * scale) as i32,
                y: (90.0 * scale) as i32,
                w: (140.0 * scale) as i32,
                h: (26.0 * scale) as i32,
            };
            let geom = layout(a, w, h, scale, 0);
            assert_eq!(geom.visible, MAX_VISIBLE, "@{scale}x 一次最多显示 8 项");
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
    fn opens_scrolled_to_current_language() {
        let mut state = LangMenuState::default();
        open_menu(&mut state, "zh-Hans");
        assert!(state.open && state.scroll == 0, "默认简体中文在第一项");
        open_menu(&mut state, "zu");
        let last = languages::LANGUAGES.len() - 1;
        assert_eq!(languages::LANGUAGES[last], "zu");
        assert_eq!(state.scroll, last - (MAX_VISIBLE - 1), "末项打开时应滚到可见区");
        close_menu(&mut state);
        assert!(!state.open && state.scroll == 0 && state.hover.is_none());
    }

    #[test]
    fn hit_and_wheel_update_selection_state() {
        let geom = layout(anchor(), 760, 620, 1.0, 0);
        // 第二项（英语）
        let r = geom.item_rect(1);
        assert_eq!(geom.hit(r.x + 4, r.y + 4), Some(1));
        assert_eq!(geom.hit(geom.list.x - 2, geom.list.y + 4), None, "列表外不命中");
        let mut ctx = WindowCtx::new();
        ctx.lang_menu.open = true;
        let geom = layout(anchor(), 760, 620, 1.0, 10);
        ctx.lang_menu.geom = Some(geom);
        ctx.lang_menu.scroll = geom.offset;
        assert!(on_wheel(&mut ctx, -120), "应向下滚动");
        assert_eq!(ctx.lang_menu.scroll, 11);
        assert!(on_wheel(&mut ctx, 120), "应可滚回");
        assert_eq!(ctx.lang_menu.scroll, 10);
        // 选择项写回由 `on_mouse_down` 走配置路径，这里验证未命中时只收起并吞掉抬起
        assert!(on_mouse_down(HWND(core::ptr::null_mut()), &mut ctx, 0, 0));
        assert!(!ctx.lang_menu.open && ctx.lang_menu.suppress_click_up);
    }

    #[test]
    fn layout_uses_largest_visible_name_width() {
        let index = languages::index_of("nhe").expect("应有长名称语言");
        let geom = layout(anchor(), 760, 620, 1.0, index);
        let names = languages::names();
        let spec = dwrite::FontSpec::new(FONT);
        let widest = names
            .iter()
            .skip(geom.offset)
            .take(geom.visible)
            .map(|n| dwrite::measure(n, &spec).0 as i32 + 2 * H_PAD as i32)
            .max()
            .unwrap_or(0)
            .max(anchor().w);
        assert_eq!(geom.list.w, widest);
    }
}
