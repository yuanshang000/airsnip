// SPDX-License-Identifier: GPL-3.0-only
//! OCR 错误类型。消息保持技术描述，界面层在 Phase 4 映射为四语文案。

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrError {
    /// 组件未安装（无有效活动版本）。
    ComponentMissing,
    /// 组件文件缺失或损坏。
    ComponentDamaged,
    /// 配置路径或参数无效。
    InvalidConfig(String),
    /// DLL 不存在、加载失败或缺符号。
    Dll(String),
    /// 检测 / 识别模型或字典不可用。
    ModelNotFound(String),
    /// 引擎创建失败（模型损坏、内存不足、运行库错误等）。
    Create(String),
    /// 单次识别失败。
    Recognize(String),
    /// 选区图像不符合输入要求。
    InvalidImage(String),
    /// 后台 worker 已关闭，无法提交新任务。
    WorkerClosed,
}

impl fmt::Display for OcrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentMissing => f.write_str("OCR component is not installed"),
            Self::ComponentDamaged => f.write_str("OCR component is damaged"),
            Self::InvalidConfig(m) | Self::Dll(m) | Self::ModelNotFound(m) => f.write_str(m),
            Self::Create(m) => write!(f, "OCR 引擎初始化失败：{m}"),
            Self::Recognize(m) => write!(f, "OCR 识别失败：{m}"),
            Self::InvalidImage(m) => write!(f, "OCR 输入图像无效：{m}"),
            Self::WorkerClosed => f.write_str("OCR 后台任务已关闭"),
        }
    }
}

impl std::error::Error for OcrError {}
