// SPDX-License-Identifier: GPL-3.0-only
//! 弹窗滚动内容区绘制（ADR 0074）：原文 / 译文卡片、语言标题、朗读 / 复制图标、
//! 译文拖选高亮与滚动裁剪；绘制到临时像素图后贴回视口。

use tiny_skia::Pixmap;

use crate::i18n::ExtraSettingsKey as EK;
use crate::overlay::geometry::SelRect;
use crate::overlay::shape::rounded_rect;
use crate::render::text::{self as dwrite, FontSpec};

use super::icons;
use super::layout::{BODY_FONT_DIP, BOX_PAD_DIP, CAPTION_FONT_DIP, CAPTION_H_DIP, LayoutOut, SMALL_BTN_DIP};
use super::render::{blend_pink, border, box_fill, card_fill, draw_text, hov, paint_button_bg, pressed};
use super::state::Action;
use super::view::{PopupView, TransKind};

pub(super) fn paint_content(pixmap: &mut Pixmap, view: &PopupView, ly: &LayoutOut) {
    let p = view.palette;
    let s = view.scale;
    let pink = blend_pink(view.dot_rgb, p);
    // ── 可滚动内容区（先画到临时像素图，天然裁剪在视口内）──
    let vp = ly.viewport;
    if let Some(mut content) = Pixmap::new(vp.w.max(1) as u32, vp.h.max(1) as u32) {
        content.fill(tiny_skia::Color::from_rgba8(
            card_fill(view)[0],
            card_fill(view)[1],
            card_fill(view)[2],
            255,
        ));
        let scroll = view.scroll.round() as i32;
        let box_radius = (8.0 * s).max(2.0);
        for (box_rect, is_trans) in [(&ly.source_box, false), (&ly.trans_box, true)] {
            let r = SelRect {
                x: box_rect.x,
                y: box_rect.y - scroll,
                w: box_rect.w,
                h: box_rect.h,
            };
            rounded_rect(&mut content, r, box_radius, box_fill(view), Some(border(p)));
            let cap_y = box_rect.y + (BOX_PAD_DIP * s) as i32 - scroll;
            let cap_size = CAPTION_FONT_DIP * s;
            let cap_h = CAPTION_H_DIP * s;
            if !is_trans {
                let (_, th) = dwrite::measure(EK::SelPopupOriginal.text(), &FontSpec::new(cap_size));
                draw_text(
                    &mut content,
                    (BOX_PAD_DIP * s) as f32,
                    cap_y as f32 + (cap_h - th) / 2.0,
                    EK::SelPopupOriginal.text(),
                    cap_size,
                    false,
                    p.text_dim,
                    None,
                );
            } else {
                let label = format!("{} ▾", view.target_name);
                let (_, th) = dwrite::measure(&label, &FontSpec::new(cap_size));
                let lang_hover = hov(view, Action::TargetLang);
                if lang_hover {
                    if let Some((_, lr)) = ly.content_buttons.iter().find(|(a, _)| *a == Action::TargetLang) {
                        let rr = SelRect {
                            x: lr.x,
                            y: lr.y - scroll,
                            w: lr.w,
                            h: lr.h,
                        };
                        paint_button_bg(&mut content, rr, true, false, false, view, s);
                    }
                }
                draw_text(
                    &mut content,
                    (BOX_PAD_DIP * s - 2.0 * s).max(0.0),
                    cap_y as f32 + (cap_h - th) / 2.0,
                    &label,
                    cap_size,
                    false,
                    pink,
                    None,
                );
            }
            // 卡片右上角朗读 / 复制图标
            for (action, rect) in &ly.content_buttons {
                if !matches!(
                    action,
                    Action::CopySource | Action::CopyTrans | Action::SpeakSource | Action::SpeakTrans
                ) {
                    continue;
                }
                let want_trans = matches!(action, Action::CopyTrans | Action::SpeakTrans);
                if want_trans != is_trans {
                    continue;
                }
                let rr = SelRect {
                    x: rect.x,
                    y: rect.y - scroll,
                    w: rect.w,
                    h: rect.h,
                };
                let copied = view.copied == Some(*action);
                paint_button_bg(
                    &mut content,
                    rr,
                    hov(view, *action),
                    pressed(view, *action),
                    false,
                    view,
                    s,
                );
                let ink = if copied {
                    pink
                } else if hov(view, *action) || pressed(view, *action) {
                    p.text
                } else {
                    p.text_dim
                };
                let pad = (rr.w as f32 - (SMALL_BTN_DIP - 4.0) * s) / 2.0;
                let ir = SelRect {
                    x: rr.x + pad.round() as i32,
                    y: rr.y + pad.round() as i32,
                    w: ((SMALL_BTN_DIP - 4.0) * s).round() as i32,
                    h: ((SMALL_BTN_DIP - 4.0) * s).round() as i32,
                };
                match action {
                    Action::CopySource | Action::CopyTrans => icons::paint_copy(&mut content, ir, ink, s),
                    Action::SpeakSource | Action::SpeakTrans => icons::paint_volume(&mut content, ir, ink, s),
                    _ => {}
                }
            }
        }
        // 原文正文
        let src_y = ly.source_text_y - scroll;
        draw_text(
            &mut content,
            ly.source_text_x as f32,
            src_y as f32,
            &view.source,
            BODY_FONT_DIP * s,
            false,
            p.text,
            Some(ly.wrap),
        );
        // 译文正文（完成态支持拖选高亮）
        if let TransKind::Done(text) = &view.trans {
            let spec = FontSpec::new(BODY_FONT_DIP * s);
            if let Some((start, end)) = view.selection {
                let rgb = view.dot_rgb;
                let paint = crate::overlay::shape::paint_of([rgb[0], rgb[1], rgb[2], 70]);
                for (rx, ry, rw, rh) in dwrite::selection_rects(text, &spec, Some(ly.wrap), start, end) {
                    if let Some(rect) = tiny_skia::Rect::from_xywh(
                        ly.trans_text_x as f32 + rx,
                        ly.trans_text_y as f32 - scroll as f32 + ry,
                        rw,
                        rh,
                    ) {
                        content.fill_rect(rect, &paint, tiny_skia::Transform::identity(), None);
                    }
                }
            }
        }
        for line in &ly.trans_lines {
            let color = if line.dim { p.text_dim } else { p.text };
            draw_text(
                &mut content,
                ly.trans_text_x as f32,
                (line.y - scroll) as f32,
                &line.text,
                line.size,
                line.bold,
                color,
                Some(ly.wrap),
            );
        }
        // 视口像素图贴回主画布
        blit(&content, pixmap, vp.x, vp.y);
    }
}

fn blit(src: &Pixmap, dst: &mut Pixmap, dx: i32, dy: i32) {
    let sw = src.width() as usize;
    let sh = src.height() as usize;
    let dw = dst.width() as usize;
    let dh = dst.height() as usize;
    let sdata = src.data();
    let ddata = dst.data_mut();
    for y in 0..sh {
        let ty = dy as usize + y;
        if ty >= dh {
            break;
        }
        for x in 0..sw {
            let tx = dx as usize + x;
            if tx >= dw {
                break;
            }
            let si = (y * sw + x) * 4;
            let di = (ty * dw + tx) * 4;
            ddata[di..di + 4].copy_from_slice(&sdata[si..si + 4]);
        }
    }
}
