// SPDX-License-Identifier: GPL-3.0-only
//! 结果窗口共用自绘基础（ADR 0069 / OCR-06/07、RES-01/02、TR-01/13）。
//! 纯 CPU tiny-skia 绘制 + DirectWrite 栅格化；按钮/正文均按结果窗口最小字号绘制。

use tiny_skia::Pixmap;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{BitBlt, DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, ReleaseDC, SRCCOPY};
use windows::core::BOOL;

use crate::overlay::geometry::SelRect;
use crate::overlay::surface::{convert_rgba_to_bgra, create_dib_surface};
use crate::theme::Palette;

/// 统一结果窗口可点击动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WindowAction {
    Translate,
    Retranslate,
    RecognizeAgain,
    Settings,
    Copy,
    CopyTranslation,
    SelectAll,
    Pin,
    TargetLang,
    Provider,
    /// Google 人机验证：用系统浏览器打开验证页（ADR 0079）。
    GoogleVerifyOpen,
    /// Google 人机验证：用户确认完成验证后手动重试一次。
    GoogleVerifyRetry,
    TabOcr,
    TabTrans,
    Cancel,
    Minimize,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Button {
    pub action: WindowAction,
    pub rect: SelRect,
    pub enabled: bool,
}

/// 自绘上屏缓冲：按窗口客户区尺寸创建一次 DIB，之后每次重绘直接 BitBlt。
pub(super) struct Canvas {
    pub(super) dc: HDC,
    pub(super) bmp: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Self> {
        let (dc, bmp, bits) = create_dib_surface(w.max(1) as u32, h.max(1) as u32).ok()?;
        Some(Self {
            dc,
            bmp,
            bits,
            w: w.max(1),
            h: h.max(1),
        })
    }

    /// 以 `w×h` 为客户区绘制并 BitBlt 上屏；尺寸变化时重建 DIB。
    pub(super) fn present(&mut self, hwnd: HWND, w: i32, h: i32, draw: impl FnOnce(&mut Pixmap)) {
        let (w, h) = (w.max(1), h.max(1));
        if self.w != w || self.h != h {
            if let Some(fresh) = Canvas::new(w, h) {
                *self = fresh;
            }
        }
        let Some(mut pixmap) = Pixmap::new(w as u32, h as u32) else {
            return;
        };
        draw(&mut pixmap);
        convert_rgba_to_bgra(pixmap.data(), self.bits as usize, w, 0, 0, w, h, 1);
        unsafe {
            let hdc = GetDC(Some(hwnd));
            if hdc.0.is_null() {
                return;
            }
            let _ = BitBlt(hdc, 0, 0, w, h, Some(self.dc), 0, 0, SRCCOPY);
            let _ = ReleaseDC(Some(hwnd), hdc);
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.bmp.0.is_null() {
                let _ = DeleteObject(self.bmp.into());
            }
            if !self.dc.0.is_null() {
                let _ = DeleteDC(self.dc);
            }
        }
    }
}

/// 当前选区归属区域：原文可编辑，译文只读可选中复制。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum SelectTarget {
    #[default]
    Ocr,
    Trans,
}

/// 每个结果窗口线程私有的 UI 上下文（通过 `GWLP_USERDATA` 挂到窗口）。
pub(super) struct WindowCtx {
    pub(super) canvas: Option<Canvas>,
    pub(super) buttons: Vec<Button>,
    pub(super) hover: Option<WindowAction>,
    pub(super) ocr_scroll: f32,
    pub(super) max_ocr_scroll: f32,
    pub(super) trans_scroll: f32,
    pub(super) max_trans_scroll: f32,
    pub(super) scale: f32,
    pub(super) selection: super::result_select::Selection,
    /// 当前选区归属（原文 / 译文）；切换区域时清空旧选区。
    pub(super) selection_target: SelectTarget,
    /// 原文文本是否持有键盘焦点（显示光标、接收输入）。
    pub(super) editing: bool,
    /// 最近一次鼠标客户区坐标（滚轮按悬停卡片分流）。
    pub(super) cursor: (i32, i32),
    /// 上次绘制得到的卡片矩形（滚轮分区用）。
    pub(super) ocr_card: SelRect,
    pub(super) trans_card: SelRect,
    /// 当前选中的顶部标签：0 识别结果 / 1 翻译结果。
    pub(super) active_tab: u8,
    /// 与共享状态对齐的原文版本号（新识别时清空选区）。
    pub(super) edit_epoch: u64,
    /// 目标语言下拉状态（结果窗口自绘下拉，与设置页同款）。
    pub(super) lang_menu: super::result_lang_menu::LangMenuState,
    /// 翻译服务类型下拉状态（与目标语言下拉同款）。
    pub(super) provider_menu: super::result_provider_menu::ProviderMenuState,
    /// 最近一次按钮反馈提示（定时器到期清除）。
    pub(super) toast: Option<super::result_toast::Toast>,
    /// 结果窗口是否曾处于激活态（用于「非置顶的划词结果点外部关闭」）。
    pub(super) was_active: bool,
}

impl WindowCtx {
    pub(super) fn new() -> Self {
        Self {
            canvas: None,
            buttons: Vec::new(),
            hover: None,
            ocr_scroll: 0.0,
            max_ocr_scroll: 0.0,
            trans_scroll: 0.0,
            max_trans_scroll: 0.0,
            scale: 1.0,
            selection: super::result_select::Selection::new(),
            selection_target: SelectTarget::Ocr,
            editing: false,
            cursor: (0, 0),
            ocr_card: SelRect { x: 0, y: 0, w: 0, h: 0 },
            trans_card: SelRect { x: 0, y: 0, w: 0, h: 0 },
            active_tab: 0,
            edit_epoch: 0,
            lang_menu: super::result_lang_menu::LangMenuState::default(),
            provider_menu: super::result_provider_menu::ProviderMenuState::default(),
            toast: None,
            was_active: false,
        }
    }
}

/// 一次绘制的输出：可点击按钮、两张卡片的滚动范围与矩形。
pub(super) struct PaintOut {
    pub(super) buttons: Vec<Button>,
    pub(super) max_ocr_scroll: f32,
    pub(super) max_trans_scroll: f32,
    pub(super) ocr_card: SelRect,
    pub(super) trans_card: SelRect,
    /// 目标语言下拉展开时的列表几何（收起为 `None`）。
    pub(super) lang_menu: Option<super::result_lang_menu::LangMenuGeom>,
    /// 服务类型下拉展开时的列表几何（收起为 `None`）。
    pub(super) provider_menu: Option<super::result_provider_menu::ProviderMenuGeom>,
}

/// 绘制并刷新窗口上下文（按钮命中区、滚动范围与滚动位置钳制）。
pub(super) fn present_window(
    hwnd: HWND,
    ctx: &mut WindowCtx,
    w: i32,
    h: i32,
    draw: impl FnOnce(&mut Pixmap, Option<WindowAction>, f32, f32) -> PaintOut,
) {
    if ctx.canvas.is_none() {
        ctx.canvas = Canvas::new(w, h);
    }
    let hover = ctx.hover;
    let (ocr_scroll, trans_scroll) = (ctx.ocr_scroll, ctx.trans_scroll);
    let mut out = None;
    if let Some(canvas) = ctx.canvas.as_mut() {
        canvas.present(hwnd, w, h, |pixmap| {
            out = Some(draw(pixmap, hover, ocr_scroll, trans_scroll));
        });
    }
    if let Some(out) = out {
        ctx.buttons = out.buttons;
        ctx.max_ocr_scroll = out.max_ocr_scroll;
        ctx.max_trans_scroll = out.max_trans_scroll;
        ctx.ocr_scroll = ctx.ocr_scroll.clamp(0.0, out.max_ocr_scroll);
        ctx.trans_scroll = ctx.trans_scroll.clamp(0.0, out.max_trans_scroll);
        ctx.ocr_card = out.ocr_card;
        ctx.trans_card = out.trans_card;
        if let Some(geom) = out.lang_menu {
            ctx.lang_menu.scroll = geom.offset;
            ctx.lang_menu.geom = Some(geom);
        } else {
            ctx.lang_menu.geom = None;
        }
        ctx.provider_menu.geom = out.provider_menu;
    }
}

pub(super) fn palette() -> &'static Palette {
    let theme = crate::settings::Config::load().theme;
    crate::theme::palette(crate::theme::resolve(theme))
}

pub(super) fn hit_button(buttons: &[Button], x: i32, y: i32) -> Option<WindowAction> {
    buttons
        .iter()
        .find(|b| b.enabled && x >= b.rect.x && x < b.rect.x + b.rect.w && y >= b.rect.y && y < b.rect.y + b.rect.h)
        .map(|b| b.action)
}

/// 鼠标滚轮处理：按光标所在卡片分流滚动，返回是否变化（需要重绘）。
pub(super) fn on_wheel(ctx: &mut WindowCtx, wheel_delta: i32, scale: f32) -> bool {
    let in_trans = ctx.cursor.1 >= ctx.trans_card.y
        && ctx.cursor.1 < ctx.trans_card.y + ctx.trans_card.h
        && ctx.cursor.0 >= ctx.trans_card.x
        && ctx.cursor.0 < ctx.trans_card.x + ctx.trans_card.w;
    let (scroll, max) = if in_trans {
        (&mut ctx.trans_scroll, ctx.max_trans_scroll)
    } else {
        (&mut ctx.ocr_scroll, ctx.max_ocr_scroll)
    };
    if max <= 0.0 {
        return false;
    }
    let step = (wheel_delta as f32 / 120.0) * 48.0 * scale;
    let next = (*scroll - step).clamp(0.0, max);
    let changed = (next - *scroll).abs() > 0.01;
    *scroll = next;
    changed
}

/// 窗口是否可见（用于避免对已销毁句柄 PostMessage 报错）。
pub(super) fn post_message(hwnd: isize, message: u32) {
    if hwnd != 0 {
        let _ = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(HWND(hwnd as *mut _)),
                message,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            )
        };
    }
}

pub(super) fn enable_dark_titlebar(hwnd: HWND, dark: bool) {
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    let value: BOOL = dark.into();
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}
