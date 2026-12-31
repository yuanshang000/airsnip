// SPDX-License-Identifier: GPL-3.0-only
//! 离线 OCR（ADR 0069 / OCR-P1）：RapidOCRLite 动态加载、模型初始化、识别与释放。
//!
//! 本阶段只提供独立引擎，不接入覆盖层 UI；DLL 与模型由后续组件管理器安装。
//! 约束：不静态链接、不启动时加载、不常驻进程、同一时刻只允许一个 OCR 任务。

mod engine;
mod error;
mod ffi;
mod flow;
mod image;
mod model;
mod result_actions;
mod result_auto_retranslate;
mod result_buttons;
mod result_edit;
mod result_error;
mod result_frame;
mod result_header;
mod result_lang_menu;
mod result_layout;
mod result_place;
mod result_provider_menu;
mod result_render;
mod result_route;
mod result_select;
mod result_selection;
mod result_state;
mod result_style;
mod result_text;
mod result_thread;
mod result_toast;
mod result_trans_card;
mod result_trans_header;
mod result_trans_select;
mod result_translate;
mod result_unified_model;
mod result_upload;
mod result_widgets;
pub(crate) mod result_window;
mod result_window_ctx;
mod result_window_ui;
mod runtime;
mod service;
mod window_ui;

pub use engine::{MAX_INFERENCE_THREADS, OcrConfig, OcrEngine, OcrLine, OcrRect};
pub use error::OcrError;
pub use flow::{OcrTriggerContext, OcrTriggerDecision, OutputEffects, OutputKind, decide_ocr_trigger, planned_output};
pub use image::RgbImage;
pub use model::{
    OcrErrorKind, OcrResultModel, OcrViewState, OcrWindowFontSizes, normalize_lines, place_result_window,
    result_window_font_sizes,
};
pub use runtime::{OcrRuntimeState, resolve_ocr_runtime};
pub use service::{OCR_IDLE_TIMEOUT, OcrBackend, OcrLoader, OcrService};
