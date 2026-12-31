// SPDX-License-Identifier: GPL-3.0-only
//! 修饰键位掩码与纯修饰键组合显示（从 `settings::hotkey` 拆出，控制单文件规模）。

/// 修饰键位掩码（与 `HotkeyConfig` 的 `*_modifiers` 一致）。
pub const MOD_ALT_BIT: u32 = 1 << 0;
pub const MOD_CTRL_BIT: u32 = 1 << 1;
pub const MOD_SHIFT_BIT: u32 = 1 << 2;
pub const MOD_WIN_BIT: u32 = 1 << 3;
/// 纯修饰键组合用的左右区分位（左/右 Shift、Ctrl、Alt、Win）。
pub const MOD_LSHIFT_BIT: u32 = 1 << 8;
pub const MOD_RSHIFT_BIT: u32 = 1 << 9;
pub const MOD_LCTRL_BIT: u32 = 1 << 10;
pub const MOD_RCTRL_BIT: u32 = 1 << 11;
pub const MOD_LALT_BIT: u32 = 1 << 12;
pub const MOD_RALT_BIT: u32 = 1 << 13;
pub const MOD_LWIN_BIT: u32 = 1 << 14;
pub const MOD_RWIN_BIT: u32 = 1 << 15;

/// 具体修饰键 → 左右区分位；非修饰键返回 0。
pub fn modifier_side_bit(vk: u32) -> u32 {
    match vk {
        0x10 | 0xA0 => MOD_LSHIFT_BIT,
        0xA1 => MOD_RSHIFT_BIT,
        0x11 | 0xA2 => MOD_LCTRL_BIT,
        0xA3 => MOD_RCTRL_BIT,
        0x12 | 0xA4 => MOD_LALT_BIT,
        0xA5 => MOD_RALT_BIT,
        0x5B => MOD_LWIN_BIT,
        0x5C => MOD_RWIN_BIT,
        _ => 0,
    }
}

/// 修饰键所属的 bit（`MOD_*_BIT`）；非修饰键返回 0。
pub fn modifier_bit(vk: u32) -> u32 {
    match vk {
        0x10 | 0xA0 | 0xA1 => MOD_SHIFT_BIT,
        0x11 | 0xA2 | 0xA3 => MOD_CTRL_BIT,
        0x12 | 0xA4 | 0xA5 => MOD_ALT_BIT,
        0x5B | 0x5C => MOD_WIN_BIT,
        _ => 0,
    }
}

/// 纯修饰键组合的显示名：区分左右（如 `右 Alt+右 Shift`，英文 `Right Alt+Right Shift`）；
/// 仅当配置使用通用修饰位（旧配置）时左右未知，退回 `Alt` / `Shift` 等通用名。
/// 顺序固定 Ctrl → Alt → Shift → Win。
pub(super) fn modifier_chord_name(vk: u32, mods: u32) -> String {
    use crate::i18n::SettingsKey as K;

    let bits = mods | modifier_bit(vk);
    let sides = mods | modifier_side_bit(vk);
    let ctrl = bits & MOD_CTRL_BIT != 0 || sides & (MOD_LCTRL_BIT | MOD_RCTRL_BIT) != 0;
    let alt = bits & MOD_ALT_BIT != 0 || sides & (MOD_LALT_BIT | MOD_RALT_BIT) != 0;
    let shift = bits & MOD_SHIFT_BIT != 0 || sides & (MOD_LSHIFT_BIT | MOD_RSHIFT_BIT) != 0;
    let win = bits & MOD_WIN_BIT != 0 || sides & (MOD_LWIN_BIT | MOD_RWIN_BIT) != 0;

    let label = |on: bool, left_bit: u32, right_bit: u32, left: K, right: K, plain: &str| -> Option<String> {
        if !on {
            return None;
        }
        let name = match (sides & left_bit != 0, sides & right_bit != 0) {
            (true, false) => left.text(),
            (false, true) => right.text(),
            _ => plain,
        };
        Some(name.to_string())
    };
    let parts = [
        label(ctrl, MOD_LCTRL_BIT, MOD_RCTRL_BIT, K::KeyLCtrl, K::KeyRCtrl, "Ctrl"),
        label(alt, MOD_LALT_BIT, MOD_RALT_BIT, K::KeyLAlt, K::KeyRAlt, "Alt"),
        label(
            shift,
            MOD_LSHIFT_BIT,
            MOD_RSHIFT_BIT,
            K::KeyLShift,
            K::KeyRShift,
            "Shift",
        ),
        label(win, MOD_LWIN_BIT, MOD_RWIN_BIT, K::KeyLWin, K::KeyRWin, "Win"),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join("+")
}
