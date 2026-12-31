// SPDX-License-Identifier: GPL-3.0-only
//! English 文案（区域分文件：设置面板 / 覆盖层与贴图 / 长截图）。

mod app;
mod longshot;
mod overlay;
mod settings;
mod settings_extra;
mod speech;
mod target_lang;

pub(in crate::i18n) use app::app;
pub(super) use longshot::longshot;
pub(super) use overlay::overlay;
pub(super) use settings::settings;
pub(super) use settings_extra::settings_extra;
pub(super) use speech::speech;
pub(super) use target_lang::NAMES as TARGET_LANG_NAMES;
