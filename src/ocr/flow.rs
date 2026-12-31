// SPDX-License-Identifier: GPL-3.0-only
//! OCR 显式触发与输出分流决策（ADR 0069）。
//!
//! 覆盖层按键与工具栏动作先经过这里，确保 OCR 只在用户显式操作时启动，
//! Enter / Ctrl+C / 双击 / 保存 / 贴图 / 长截图等原有输出不隐式触发 OCR。

/// 一次覆盖层内 OCR 触发判定的输入状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OcrTriggerContext {
    pub enabled: bool,
    pub has_config: bool,
    pub has_selection: bool,
    pub pin_edit: bool,
    pub text_editing: bool,
    pub ocr_key: u32,
    pub ocr_modifiers: u32,
    pub pressed_key: u32,
    pub modifiers: u32,
    pub via_toolbar: bool,
}

/// OCR 触发判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrTriggerDecision {
    /// 条件不满足：不启动 OCR、不弹窗、不访问组件或网络。
    Ignore,
    /// 文本输入态：按键必须交给文本对象输入字符。
    ForwardToText,
    /// 接受触发：使用当前选区原图裁剪创建 OCR 请求。
    Trigger,
}

/// 判断当前输入是否应启动 OCR。
pub fn decide_ocr_trigger(ctx: &OcrTriggerContext) -> OcrTriggerDecision {
    if ctx.text_editing {
        return OcrTriggerDecision::ForwardToText;
    }
    // 组件缺失/损坏也允许触发：结果窗口负责展示「未安装 / 损坏」并提供打开设置与重试入口。
    if !ctx.enabled || !ctx.has_selection || ctx.pin_edit {
        return OcrTriggerDecision::Ignore;
    }
    if ctx.via_toolbar || (ctx.ocr_key != 0 && ctx.pressed_key == ctx.ocr_key && ctx.modifiers == ctx.ocr_modifiers) {
        OcrTriggerDecision::Trigger
    } else {
        OcrTriggerDecision::Ignore
    }
}

/// 覆盖层现有输出动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputKind {
    Copy,
    DoubleClickCopy,
    DoubleClickPin,
    Save,
    QuickSave,
    Pin,
    Longshot,
}

/// 输出动作应产生的副作用。`opens_ocr` 必须恒为 false：OCR 只能显式触发。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OutputEffects {
    pub closes_overlay: bool,
    pub copies: bool,
    pub saves: bool,
    pub pins: bool,
    pub starts_longshot: bool,
    pub opens_ocr: bool,
}

/// 计算原版输出动作的副作用集合（回归保护：不得夹带 OCR）。
pub fn planned_output(kind: OutputKind, ocr_enabled: bool) -> OutputEffects {
    let mut effects = OutputEffects::default();
    match kind {
        OutputKind::Copy | OutputKind::DoubleClickCopy => {
            effects.copies = true;
            effects.closes_overlay = true;
            let _ = ocr_enabled;
        }
        OutputKind::DoubleClickPin | OutputKind::Pin => {
            effects.pins = true;
            effects.closes_overlay = true;
        }
        OutputKind::Save => {
            effects.saves = true;
            effects.closes_overlay = true;
        }
        OutputKind::QuickSave => {
            effects.saves = true;
            effects.closes_overlay = true;
        }
        OutputKind::Longshot => {
            effects.starts_longshot = true;
            effects.closes_overlay = true;
        }
    }
    effects
}
