// SPDX-License-Identifier: GPL-3.0-only
//! 设置面板键盘交互（M3）：热键捕获、冲突检测、输入法屏蔽。
//! 从 `interact` 拆出，控制单文件规模；鼠标悬停与点击见 `super`。

use windows::Win32::UI::Input::Ime::{HIMC, ImmAssociateContext};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK};

use crate::app::message_box;

use super::super::Panel;
use super::super::controls::{MOD_ALT_BIT, MOD_CTRL_BIT, MOD_SHIFT_BIT, MOD_WIN_BIT, RowId, conflict_for, spec};

impl Panel {
    /// 热键捕获键盘输入（`lparam` 用于区分左右修饰键与扫描码）。
    pub(in crate::settings::panel) fn on_key(&mut self, vk: u32, lparam: isize) {
        let Some(id) = self.capturing else {
            return;
        };
        if vk == 0x1B {
            self.end_capture(); // Esc 取消
            return;
        }
        let scan = ((lparam as u32 >> 16) & 0xFF) as u32;
        let ext = (lparam as u32 & (1 << 24)) != 0;
        let key = crate::settings::hotkey::normalize_vk(vk, scan, ext);
        // 纯修饰键：普通热键继续等待主键；语音输入允许绑定单键（松开时确认，见 on_key_up），
        // 语音翻译还允许纯修饰键组合（如 Alt+Shift，按顺序记录）。
        if crate::settings::hotkey::is_modifier_key(vk) {
            if id == RowId::HotkeySpeech {
                self.capturing_mod.clear();
                self.capturing_mod.push(key);
            } else if id == RowId::HotkeySpeechTranslate && !self.capturing_mod.contains(&key) {
                self.capturing_mod.push(key);
            }
            return;
        }
        self.capturing_mod.clear();
        // 鼠标键不参与修饰键匹配（ADR 0019）：不记录，避免显示成「Ctrl+侧键」却不生效
        let mods = if crate::app::mouse::is_mouse_key(key) {
            0
        } else {
            held_modifiers()
        };
        self.finish_capture(id, key, mods);
    }

    /// 松键：语音输入 / 语音翻译捕获期间按下的纯修饰键（或组合）在这里落库。
    pub(in crate::settings::panel) fn on_key_up(&mut self, vk: u32, lparam: isize) {
        let Some(id) = self.capturing else {
            return;
        };
        if !crate::settings::hotkey::is_modifier_key(vk) {
            return;
        }
        if id != RowId::HotkeySpeech && id != RowId::HotkeySpeechTranslate {
            return;
        }
        let scan = ((lparam as u32 >> 16) & 0xFF) as u32;
        let ext = (lparam as u32 & (1 << 24)) != 0;
        let key = crate::settings::hotkey::normalize_vk(vk, scan, ext);
        if !self.capturing_mod.contains(&key) {
            return;
        }
        let members = std::mem::take(&mut self.capturing_mod);
        if id == RowId::HotkeySpeech {
            // 语音输入只支持单按修饰键（旧行为：最后一次按下的修饰键）
            self.finish_capture(id, members[members.len() - 1], 0);
            return;
        }
        if members.len() == 1 {
            self.finish_capture(id, key, 0);
            return;
        }
        // 纯修饰键组合：优先以 Alt 作主键（显示与默认 Alt+Shift 一致），其余记入修饰位
        let base = members
            .iter()
            .copied()
            .min_by_key(|k| modifier_priority(*k))
            .unwrap_or(key);
        let mods = members
            .iter()
            .filter(|k| **k != base)
            .fold(0u32, |acc, k| acc | crate::settings::hotkey::modifier_side_bit(*k));
        self.finish_capture(id, base, mods);
    }

    fn finish_capture(&mut self, id: RowId, vk: u32, mods: u32) {
        // 与其它已配置键冲突则拒绝（M3）：热键看键+修饰，工具键按虚拟键匹配
        if let Some(name) = conflict_for(&self.config, id, vk, mods) {
            message_box(
                None,
                &crate::i18n::t_with(
                    crate::i18n::Key::Settings(crate::i18n::SettingsKey::KeyConflict),
                    &[("name", name)],
                ),
                MB_OK | MB_ICONWARNING,
            );
            self.end_capture();
            return;
        }
        // 写回字段由元数据表决定（热键记键+修饰，覆盖层内键 / 工具键只记虚拟键）
        if let Some(key) = spec(id) {
            key.apply(&mut self.config, vk, mods);
        }
        self.end_capture();
        self.config_dirty = true;
    }

    /// 开始捕获：禁用输入法（防止按键被 IME 改写为 0xE5 等键码）。
    pub(super) fn begin_capture(&mut self, id: RowId) {
        self.capturing = Some(id);
        self.capturing_mod.clear();
        unsafe {
            let old = ImmAssociateContext(self.hwnd, HIMC(std::ptr::null_mut()));
            if !old.0.is_null() {
                self.ime_old = old;
            }
        }
    }

    /// 结束捕获：恢复输入法。
    pub(in crate::settings::panel) fn end_capture(&mut self) {
        self.capturing = None;
        self.capturing_mod.clear();
        unsafe {
            if !self.ime_old.0.is_null() {
                let _ = ImmAssociateContext(self.hwnd, self.ime_old);
                self.ime_old = HIMC(std::ptr::null_mut());
            }
        }
    }

    /// 面板关闭兜底：恢复输入法（防止异常路径残留禁用态）。
    pub(in crate::settings::panel) fn restore_ime(&mut self) {
        unsafe {
            if !self.ime_old.0.is_null() {
                let _ = ImmAssociateContext(self.hwnd, self.ime_old);
                self.ime_old = HIMC(std::ptr::null_mut());
            }
        }
        self.capturing = None;
        self.capturing_mod.clear();
    }
}

/// 纯修饰键组合里选主键的优先级：Alt > Ctrl > Shift > Win。
fn modifier_priority(vk: u32) -> u8 {
    match crate::settings::hotkey::modifier_bit(vk) {
        crate::settings::hotkey::MOD_ALT_BIT => 0,
        crate::settings::hotkey::MOD_CTRL_BIT => 1,
        crate::settings::hotkey::MOD_SHIFT_BIT => 2,
        _ => 3,
    }
}

/// 当前按住的修饰键位（与 `HotkeyConfig::modifiers` 的 MOD_* 位一致）。
fn held_modifiers() -> u32 {
    let mut m = 0u32;
    if key_down(0x10) {
        m |= MOD_SHIFT_BIT;
    }
    if key_down(0x11) {
        m |= MOD_CTRL_BIT;
    }
    if key_down(0x12) {
        m |= MOD_ALT_BIT;
    }
    if key_down(0x5B) || key_down(0x5C) {
        m |= MOD_WIN_BIT;
    }
    m
}

fn key_down(vk: i32) -> bool {
    unsafe { GetKeyState(vk) as u16 & 0x8000 != 0 }
}
