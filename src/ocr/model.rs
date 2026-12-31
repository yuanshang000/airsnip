// SPDX-License-Identifier: GPL-3.0-only
//! OCR 结果窗口状态模型（ADR 0069）。
//!
//! 自绘窗口只消费这里的状态；后台线程通过请求代号回传结果，过期代号一律丢弃。

use super::{OcrError, OcrLine, RgbImage};

/// OCR 错误对用户展示时的分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcrErrorKind {
    /// 组件未安装（无有效活动版本）。
    ComponentMissing,
    /// 组件文件缺失、加载失败或缺符号。
    ComponentDamaged,
    /// 检测模型、识别模型或字典不存在。
    ComponentIncomplete,
    /// 引擎初始化失败。
    InitFailed,
    /// 单次识别失败。
    RecognizeFailed,
    /// 选区图像无效。
    InvalidImage,
    /// 后台 OCR 服务不可用。
    ServiceUnavailable,
}

impl OcrErrorKind {
    /// 将底层 OCR 错误归类为界面错误类别。
    pub fn of(error: &OcrError) -> Self {
        match error {
            OcrError::ComponentMissing => Self::ComponentMissing,
            OcrError::ComponentDamaged => Self::ComponentDamaged,
            OcrError::Dll(_) => Self::ComponentDamaged,
            OcrError::ModelNotFound(_) => Self::ComponentIncomplete,
            OcrError::Create(_) | OcrError::InvalidConfig(_) => Self::InitFailed,
            OcrError::Recognize(_) => Self::RecognizeFailed,
            OcrError::InvalidImage(_) => Self::InvalidImage,
            OcrError::WorkerClosed => Self::ServiceUnavailable,
        }
    }

    /// 组件类错误需要提供「打开设置」入口。
    pub fn needs_settings(self) -> bool {
        matches!(
            self,
            Self::ComponentMissing | Self::ComponentDamaged | Self::ComponentIncomplete
        )
    }
}

/// 结果窗口当前展示状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrViewState {
    Hidden,
    Loading {
        generation: u64,
    },
    Text {
        generation: u64,
        text: String,
    },
    Empty {
        generation: u64,
    },
    /// Index-Translate 原生图片翻译：不运行本地 OCR，直接展示说明并翻译截图。
    NativeImage {
        generation: u64,
    },
    Error {
        generation: u64,
        kind: OcrErrorKind,
        detail: Option<String>,
    },
}

impl OcrViewState {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Hidden)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading { .. })
    }
}

/// 按引擎返回行序规范化源文本：逐行 trim、丢弃空行、以单个 `\n` 连接。
///
/// 若结果未按位置排序，应先按 `(y, x)` 排序再调用本函数。
pub fn normalize_lines(lines: &[OcrLine]) -> String {
    let mut rows = lines
        .iter()
        .map(|line| (line.bbox.y, line.bbox.x, line.text.trim()))
        .collect::<Vec<_>>();
    rows.sort_by_key(|(y, x, _)| (*y, *x));
    rows.into_iter()
        .filter(|(_, _, t)| !t.is_empty())
        .map(|(_, _, t)| t.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

/// OCR 结果窗口模型：维护当前代号、保留本次裁剪以便重试，并让过期结果失效。
pub struct OcrResultModel {
    state: OcrViewState,
    generation: u64,
    image: Option<RgbImage>,
    translation_epoch: u64,
}

impl Default for OcrResultModel {
    fn default() -> Self {
        Self::new()
    }
}

impl OcrResultModel {
    pub fn new() -> Self {
        Self {
            state: OcrViewState::Hidden,
            generation: 0,
            image: None,
            translation_epoch: 0,
        }
    }

    pub fn state(&self) -> &OcrViewState {
        &self.state
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn translation_epoch(&self) -> u64 {
        self.translation_epoch
    }

    /// 结果窗口是否为系统模态消息框（目标行为必须为 false）。
    pub fn is_modal(&self) -> bool {
        false
    }

    /// 开始一次新的 OCR：复用同一窗口、代号递增、状态置「识别中…」。
    /// 返回本次请求代号与保留的原始裁剪。
    pub fn begin(&mut self, image: RgbImage) -> u64 {
        self.generation += 1;
        self.translation_epoch += 1;
        self.image = Some(image);
        self.state = OcrViewState::Loading {
            generation: self.generation,
        };
        self.generation
    }

    /// 以现成文本（全局划词翻译）直接进入结果态：不触发 OCR、不保存裁剪图。
    pub fn begin_text(&mut self, text: String) -> u64 {
        self.generation += 1;
        self.translation_epoch += 1;
        self.image = None;
        self.state = OcrViewState::Text {
            generation: self.generation,
            text,
        };
        self.generation
    }

    /// 原生图片翻译：保存截图并进入原生图片态，不经过本地 OCR。
    pub fn begin_native_image(&mut self, image: RgbImage) -> u64 {
        self.generation += 1;
        self.translation_epoch += 1;
        self.image = Some(image);
        self.state = OcrViewState::NativeImage {
            generation: self.generation,
        };
        self.generation
    }

    /// 重试当前请求（组件缺失或可重试错误）：使用内存中保留的同一裁剪。
    /// 原生图片态与关闭态不提供本地 OCR 重试。
    pub fn begin_retry(&mut self) -> Option<(u64, RgbImage)> {
        if matches!(self.state, OcrViewState::NativeImage { .. } | OcrViewState::Hidden) {
            return None;
        }
        let image = self.image.clone()?;
        Some((self.begin(image.clone()), image))
    }

    /// 后台结果回传。代号不是当前请求或窗口已关闭时丢弃并返回 false。
    pub fn complete(&mut self, generation: u64, result: Result<Vec<OcrLine>, OcrError>) -> bool {
        if generation != self.generation || !matches!(self.state, OcrViewState::Loading { .. }) {
            return false;
        }
        self.state = match result {
            Ok(lines) => {
                let text = normalize_lines(&lines);
                if text.is_empty() {
                    OcrViewState::Empty { generation }
                } else {
                    OcrViewState::Text { generation, text }
                }
            }
            // 不保存底层错误原文：可能含本地绝对路径/文件名，界面只展示分类与本地化提示。
            Err(error) => OcrViewState::Error {
                generation,
                kind: OcrErrorKind::of(&error),
                detail: None,
            },
        };
        true
    }

    /// 关闭结果窗口；仍在执行的请求结果必须被丢弃。
    pub fn close(&mut self) {
        self.generation += 1;
        self.state = OcrViewState::Hidden;
        self.image = None;
        self.translation_epoch += 1;
    }

    /// 最近一次识别使用的原始裁剪（含重试期间），用于判断工具栏翻译是否可复用缓存。
    pub fn image(&self) -> Option<&RgbImage> {
        self.image.as_ref()
    }

    /// 成功识别后的源文本；其它状态返回 `None`。
    pub fn source_text(&self) -> Option<&str> {
        match &self.state {
            OcrViewState::Text { text, .. } => Some(text),
            _ => None,
        }
    }

    /// 「翻译」按钮是否可点击：只有已有源文本且用户开启翻译时才可用。
    pub fn translate_enabled(&self, translation_enabled: bool) -> bool {
        matches!(self.state, OcrViewState::Text { .. }) && translation_enabled
    }
}

/// 将结果窗口左上角夹进选区所在显示器的工作区。
pub fn place_result_window(_anchor: (i32, i32), _work_area: (i32, i32, i32, i32), _size: (i32, i32)) -> (i32, i32) {
    let (ax, ay) = _anchor;
    let (wx, wy, ww, wh) = _work_area;
    let (sw, sh) = _size;
    (
        (ax.max(wx)).min(wx + ww - sw).max(wx),
        (ay.max(wy)).min(wy + wh - sh).max(wy),
    )
}

/// 新增 OCR 结果窗口的字号（基准像素）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OcrWindowFontSizes {
    pub body: f32,
    pub secondary: f32,
}

/// 结果窗口使用的正文字号与次级正文字号（供最小字号回归测试守门）。
pub fn result_window_font_sizes() -> OcrWindowFontSizes {
    OcrWindowFontSizes {
        body: 16.0,
        secondary: 15.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begin_text_enters_text_state_without_ocr_image() {
        let mut m = OcrResultModel::new();
        let g = m.begin_text("selected text".into());
        assert_eq!(
            m.state(),
            &OcrViewState::Text {
                generation: g,
                text: "selected text".into()
            }
        );
        assert!(m.image().is_none(), "划词文本不保存裁剪图，也不触发 OCR");
        assert_eq!(m.source_text(), Some("selected text"));
        assert!(m.begin_retry().is_none());
        // 迟到的旧 OCR 结果不能覆盖划词文本
        assert!(!m.complete(g.wrapping_sub(1), Ok(Vec::new())));
        assert_eq!(m.source_text(), Some("selected text"));
    }
}
