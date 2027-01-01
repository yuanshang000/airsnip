// SPDX-License-Identifier: GPL-3.0-only
//! 菜单打开与条目构建（ADR 0074）：目标语言列表（249 种）与更多操作菜单；
//! 位置根据锚点、工作区与 DPI 计算，窗口复用。

use windows::Win32::UI::WindowsAndMessaging::*;

use crate::i18n::ExtraSettingsKey as EK;
use crate::overlay::geometry::SelRect;
use crate::selection_translate::positioning::RectPx;
use crate::settings::ProviderKind;
use crate::translate::languages;

use super::{Entry, Kind, MENU, MenuAction, MenuState, ensure_window, repaint};

const MAX_LANG_ROWS: usize = 8;
const ITEM_H_DIP: f32 = 30.0;
const PAD_DIP: f32 = 5.0;
const SHADOW_DIP: f32 = 4.0;
const MARGIN_DIP: f32 = 8.0;
const FONT_DIP: f32 = 14.0;

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

fn measure_width(entries: &[Entry], s: f32, work: RectPx) -> i32 {
    let spec = crate::render::text::FontSpec::new(FONT_DIP * s);
    let mut max_w = 0.0f32;
    for e in entries {
        max_w = max_w.max(crate::render::text::measure(&e.label, &spec).0);
    }
    let shadow = px(SHADOW_DIP, s);
    let max_card_w = (work.2 - px(MARGIN_DIP * 2.0, s) - shadow * 2).max(100);
    (max_w.ceil() as i32 + px(42.0, s))
        .clamp(px(170.0, s), px(300.0, s))
        .min(max_card_w)
}

fn place_menu(anchor: SelRect, win_w: i32, win_h: i32, work: RectPx, s: f32, align_right: bool) -> (i32, i32) {
    let shadow = px(SHADOW_DIP, s);
    let gap = px(2.0, s);
    let (wx, wy, ww, wh) = work;
    let max_x = (wx + ww - win_w).max(wx);
    let max_y = (wy + wh - win_h).max(wy);
    let raw_x = if align_right {
        anchor.x + anchor.w - (win_w - shadow)
    } else {
        anchor.x
    };
    let x = raw_x.clamp(wx, max_x);
    let below = anchor.y + anchor.h + gap;
    let above = anchor.y - gap - win_h;
    let y = if below <= wy + wh - win_h {
        below
    } else if above >= wy {
        above
    } else {
        below.clamp(wy, max_y)
    };
    (x, y)
}

#[allow(clippy::too_many_arguments)]
fn open(kind: Kind, instance: isize, anchor: SelRect, dpi: u32, work: RectPx, entries: Vec<Entry>, current: usize) {
    let s = dpi.max(48) as f32 / 96.0;
    let Some(hwnd) = ensure_window(instance) else {
        return;
    };
    let card_w = measure_width(&entries, s, work);
    let pad = px(PAD_DIP, s);
    let shadow = px(SHADOW_DIP, s);
    let item_h = px(ITEM_H_DIP, s);
    let max_rows = ((work.3 - px(MARGIN_DIP * 2.0, s) - shadow * 2 - pad * 2) / item_h.max(1)).max(1) as usize;
    let total = entries.len();
    let visible = if kind == Kind::Lang {
        total.min(MAX_LANG_ROWS).min(max_rows).max(1)
    } else {
        total.min(max_rows).max(1)
    };
    let scroll = if kind == Kind::Lang && total > visible {
        current.min(total - visible)
    } else {
        0
    };
    let win_w = card_w + shadow * 2;
    let win_h = item_h * visible as i32 + pad * 2 + shadow * 2;
    let (x, y) = place_menu(anchor, win_w, win_h, work, s, kind == Kind::More);
    let palette = crate::theme::palette(crate::theme::resolve(crate::settings::Config::load().theme));
    if let Ok(mut guard) = MENU.lock()
        && let Some(st) = guard.as_mut()
    {
        st.visible = true;
        st.rect = (x, y, win_w, win_h);
        st.state = Some(MenuState {
            kind,
            entries,
            visible,
            scroll,
            hover: None,
            pressed: None,
            scale: s,
            item_h,
            pad,
            shadow,
            win_w,
            win_h,
            palette,
        });
    }
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, win_w, win_h, SWP_NOACTIVATE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    repaint();
}

pub(crate) fn open_lang(instance: isize, anchor: SelRect, dpi: u32, work: RectPx, current_code: &str) {
    let provider = crate::settings::Config::load().ocr.translation.provider;
    let selected = languages::index_for(provider, current_code);
    let entries: Vec<Entry> = languages::names_for(provider)
        .iter()
        .enumerate()
        .map(|(i, name)| Entry {
            label: (*name).to_string(),
            action: Some(MenuAction::Lang(i)),
            selected: selected == Some(i),
        })
        .collect();
    let current = selected.unwrap_or(0);
    open(Kind::Lang, instance, anchor, dpi, work, entries, current);
}

pub(crate) fn open_more(instance: isize, anchor: SelRect, dpi: u32, work: RectPx, current: ProviderKind) {
    let mut entries = vec![Entry {
        label: EK::SelPopupRetranslate.text().to_string(),
        action: Some(MenuAction::Retranslate),
        selected: false,
    }];
    entries.push(Entry {
        label: EK::SelPopupEngine.text().to_string(),
        action: None,
        selected: false,
    });
    for p in ProviderKind::ALL {
        let label = match p {
            ProviderKind::GoogleGtx => EK::TransProviderGoogle.text(),
            ProviderKind::OpenAiCompatible => EK::TransProviderOpenAi.text(),
            ProviderKind::CustomRest => EK::TransProviderCustom.text(),
            ProviderKind::BingWeb => EK::TransProviderBing.text(),
            ProviderKind::IndexTranslate => EK::TransProviderIndex.text(),
            ProviderKind::DoubaoIme => EK::TransProviderDoubao.text(),
        };
        entries.push(Entry {
            label: label.to_string(),
            action: Some(MenuAction::Provider(p)),
            selected: p == current,
        });
    }
    entries.push(Entry {
        label: EK::SelPopupSettings.text().to_string(),
        action: Some(MenuAction::Settings),
        selected: false,
    });
    entries.push(Entry {
        label: EK::SelPopupClose.text().to_string(),
        action: Some(MenuAction::Close),
        selected: false,
    });
    open(Kind::More, instance, anchor, dpi, work, entries, 0);
}
