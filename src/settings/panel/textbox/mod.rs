// SPDX-License-Identifier: GPL-3.0-only
//! 「保存」页路径模板与水印子页四角文本框的自绘单行输入框状态（OUT-2 / ADR 0041；issue #313）。
//!
//! 面板此前没有任何文本输入（ADR 0004 的「自绘界面」一路自绘），这里最小化实现：
//! 字符数组 + 光标下标，支持插入 / 退格 / 删除 / 左右 / Home / End / 粘贴 / IME 结果串。
//! **不做选中与鼠标定位光标**（路径模板通常只是改几个变量，输入完就走），
//! 点击输入框 = 光标置于末尾。绘制、可见区裁剪与 IME 锚点在 `draw` 子模块。

mod draw;

pub(super) use draw::{draw, sync_ime_pos};

use super::Panel;
use super::controls::RowId;

/// 输入框内的编辑态。
pub(crate) struct Editing {
    /// 正在编辑哪一行（保存页的文件名 / 水印子页四角文本框，issue #313）。
    row: RowId,
    chars: Vec<char>,
    caret: usize,
}

impl Editing {
    pub(super) fn new(row: RowId, text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        Self {
            row,
            caret: chars.len(),
            chars,
        }
    }

    pub(super) fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub(super) fn chars(&self) -> &[char] {
        &self.chars
    }

    pub(super) fn caret(&self) -> usize {
        self.caret
    }

    /// 正在编辑的行。
    pub(super) fn row(&self) -> RowId {
        self.row
    }

    /// 插入一段文本（粘贴 / IME 结果串）：换行与控制字符一律拒收（单行输入框）。
    pub(super) fn insert_str(&mut self, s: &str) {
        let add: Vec<char> = s.chars().filter(|c| !c.is_control()).collect();
        if add.is_empty() {
            return;
        }
        let tail = self.chars.split_off(self.caret);
        self.chars.extend(add);
        self.caret = self.chars.len();
        self.chars.extend(tail);
    }

    pub(super) fn backspace(&mut self) {
        if self.caret > 0 {
            self.caret -= 1;
            self.chars.remove(self.caret);
        }
    }

    pub(super) fn delete(&mut self) {
        if self.caret < self.chars.len() {
            self.chars.remove(self.caret);
        }
    }

    pub(super) fn left(&mut self) {
        self.caret = self.caret.saturating_sub(1);
    }

    pub(super) fn right(&mut self) {
        self.caret = (self.caret + 1).min(self.chars.len());
    }

    pub(super) fn home(&mut self) {
        self.caret = 0;
    }

    pub(super) fn end(&mut self) {
        self.caret = self.chars.len();
    }
}

/// 某一行输入框的当前文本（非编辑态展示与编辑初值共用）。
pub(super) fn text_of(panel: &Panel, row: RowId) -> String {
    match row {
        RowId::QuickName => super::savepage::file_name(panel),
        RowId::WaterTopLeft => panel.config.watermark.top_left.clone(),
        RowId::WaterTopRight => panel.config.watermark.top_right.clone(),
        RowId::WaterBottomLeft => panel.config.watermark.bottom_left.clone(),
        RowId::WaterBottomRight => panel.config.watermark.bottom_right.clone(),
        RowId::TransBaseUrl => {
            if panel.config.ocr.translation.provider == crate::settings::ProviderKind::IndexTranslate {
                panel.config.ocr.translation.effective_base_url().to_string()
            } else {
                panel.config.ocr.translation.base_url.clone()
            }
        }
        RowId::TransModel => {
            if panel.config.ocr.translation.provider == crate::settings::ProviderKind::IndexTranslate {
                panel.config.ocr.translation.effective_model().to_string()
            } else {
                panel.config.ocr.translation.model.clone()
            }
        }
        RowId::TransSourceLang => panel.config.ocr.translation.source_language.clone(),
        RowId::TransTimeout => panel.config.ocr.translation.timeout_secs.to_string(),
        RowId::TransApiKey => {
            if panel.has_api_key {
                "••••••••".to_string()
            } else {
                String::new()
            }
        }
        RowId::TransTemplate => panel.config.ocr.translation.request_template.clone(),
        RowId::TransPointer => panel.config.ocr.translation.response_pointer.clone(),
        RowId::TransHeaders => super::transpage::headers_text(&panel.config.ocr.translation.headers),
        RowId::SelMinLen => panel.config.selection_translate.min_text_length.to_string(),
        RowId::SelMaxLen => panel.config.selection_translate.max_text_length.to_string(),
        RowId::SelDotColor => panel.config.selection_translate.dot_color.clone(),
        RowId::SelExcluded => panel.config.selection_translate.excluded_processes.join(", "),
        _ => String::new(),
    }
}

/// 把编辑结果写回工作副本：空文本 = 未配置 / 该角不挂。
fn write_back(panel: &mut Panel, row: RowId, text: String) {
    let before = panel.config.ocr.translation.clone();
    let next = if text.trim().is_empty() {
        String::new()
    } else {
        text.clone()
    };
    match row {
        RowId::QuickName => {
            let next = if next.is_empty() { None } else { Some(next) };
            if panel.config.quick_save.name != next {
                panel.config.quick_save.name = next;
                panel.config_dirty = true;
            }
        }
        RowId::WaterTopLeft | RowId::WaterTopRight | RowId::WaterBottomLeft | RowId::WaterBottomRight => {
            let corner = match row {
                RowId::WaterTopLeft => crate::editor::WaterCorner::TopLeft,
                RowId::WaterTopRight => crate::editor::WaterCorner::TopRight,
                RowId::WaterBottomLeft => crate::editor::WaterCorner::BottomLeft,
                _ => crate::editor::WaterCorner::BottomRight,
            };
            if panel.config.watermark.corner(corner) != next {
                panel.config.watermark.set_corner(corner, next);
                panel.config_dirty = true;
            }
        }
        RowId::TransBaseUrl => {
            let next = text.trim().to_string();
            if panel.config.ocr.translation.base_url != next {
                panel.config.ocr.translation.base_url = next;
                panel.config_dirty = true;
            }
        }
        RowId::TransModel => {
            let next = text.trim().to_string();
            if panel.config.ocr.translation.model != next {
                panel.config.ocr.translation.model = next;
                panel.config_dirty = true;
            }
        }
        RowId::TransSourceLang => {
            let next = text.trim().to_string();
            if panel.config.ocr.translation.source_language != next {
                panel.config.ocr.translation.source_language = next;
                panel.config_dirty = true;
            }
        }
        RowId::TransTimeout => {
            let secs = text.trim().parse::<u32>().unwrap_or(0);
            if panel.config.ocr.translation.timeout_secs != secs {
                panel.config.ocr.translation.timeout_secs = secs;
                panel.config_dirty = true;
            }
        }
        RowId::TransTemplate => {
            if panel.config.ocr.translation.request_template != text {
                panel.config.ocr.translation.request_template = text;
                panel.config_dirty = true;
            }
        }
        RowId::TransPointer => {
            let next = text.trim().to_string();
            if panel.config.ocr.translation.response_pointer != next {
                panel.config.ocr.translation.response_pointer = next;
                panel.config_dirty = true;
            }
        }
        RowId::TransHeaders => {
            let headers = super::transpage::parse_headers(&text);
            if panel.config.ocr.translation.headers != headers {
                panel.config.ocr.translation.headers = headers;
                panel.config_dirty = true;
            }
        }
        RowId::SelMinLen => {
            let next = text.trim().parse::<usize>().unwrap_or(1).clamp(1, 1000);
            if panel.config.selection_translate.min_text_length != next {
                panel.config.selection_translate.min_text_length = next;
                if panel.config.selection_translate.max_text_length < next {
                    panel.config.selection_translate.max_text_length = next;
                }
                panel.config_dirty = true;
            }
        }
        RowId::SelMaxLen => {
            let next = text.trim().parse::<usize>().unwrap_or(10000).clamp(1, 100000);
            if panel.config.selection_translate.max_text_length != next {
                panel.config.selection_translate.max_text_length = next;
                panel.config_dirty = true;
            }
        }
        RowId::SelDotColor => {
            let next = crate::settings::selection::normalize_hex_color(&text)
                .unwrap_or_else(|| crate::settings::selection::DEFAULT_DOT_COLOR.to_string());
            if panel.config.selection_translate.dot_color != next {
                panel.config.selection_translate.dot_color = next;
                panel.config_dirty = true;
            }
        }
        RowId::SelExcluded => {
            let list = crate::settings::SelectionTranslateSettings::parse_process_list(&text);
            if panel.config.selection_translate.excluded_processes != list {
                panel.config.selection_translate.excluded_processes = list;
                panel.config_dirty = true;
            }
        }
        _ => {}
    }
    if panel.config.ocr.translation != before {
        super::trans_test::reset(panel);
    }
}

/// 开始编辑：取该行当前文本作为初值；API Key 每次从空输入开始（不回显密文或掩码）。
pub(super) fn begin(panel: &mut Panel, row: RowId) {
    let text = if row == RowId::TransApiKey {
        String::new()
    } else {
        text_of(panel, row)
    };
    panel.editing = Some(Editing::new(row, &text));
    sync_ime_pos(panel);
}

/// 结束编辑并写回工作副本；API Key 走 DPAPI 密文保存，不进入配置文本。
pub(super) fn commit(panel: &mut Panel) {
    let Some(e) = panel.editing.take() else {
        return;
    };
    if e.row == RowId::TransApiKey {
        let value = e.value();
        let value = value.trim();
        if !value.is_empty() {
            let dir = crate::settings::Config::config_dir();
            match crate::translate::SecretStore::save_api_key(&dir, value) {
                Ok(()) => {
                    panel.has_api_key = true;
                    if panel.config.ocr.translation.enabled {
                        panel.trans_show_errors = false;
                    }
                }
                Err(_) => crate::app::message_box(
                    Some(panel.hwnd),
                    crate::i18n::ExtraSettingsKey::TransKeyError.text(),
                    windows::Win32::UI::WindowsAndMessaging::MB_OK
                        | windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING,
                ),
            }
        }
        return;
    }
    write_back(panel, e.row, e.value());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_moves_and_deletes_by_char() {
        let mut e = Editing::new(RowId::QuickName, "a中文");
        assert_eq!(e.caret(), 3, "光标应在末尾");
        e.left(); // 光标落在「中」「文」之间
        e.backspace(); // 删掉「中」
        assert_eq!(e.value(), "a文");
        assert_eq!(e.caret(), 1);
        e.delete(); // 删掉「文」
        assert_eq!(e.value(), "a");
        e.home();
        e.insert_str("x");
        assert_eq!(e.value(), "xa");
        e.end();
        assert_eq!(e.caret(), 2);
    }

    /// 粘贴 / IME 结果串里的换行与控制字符被拒收（单行输入框）。
    #[test]
    fn insert_str_drops_control_chars() {
        let mut e = Editing::new(RowId::QuickName, "");
        e.insert_str("D:\\shots\r\nx\u{7}");
        assert_eq!(e.value(), "D:\\shotsx");
    }
}
