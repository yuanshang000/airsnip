// SPDX-License-Identifier: GPL-3.0-only
//! 行为规格（art_01MB2S77VWKX8M90N5YBCGTB6A）逐条示例测试。
//!
//! 每个示例对应一个测试：OCR-01..13 / RES-01..02 / TR-01..13 / SET-01..05 /
//! CMP-01..09 / REG-01..06。实现完成前允许以「未实现 / 当前临时行为」失败，
//! 但不得因测试代码本身的编译或拼写问题失败。

mod component_tests;
mod index_translate_tests;
mod ocr_tests;
mod regression_tests;
mod settings_tests;
mod support_tests;
mod translate_tests;
