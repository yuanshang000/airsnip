// SPDX-License-Identifier: GPL-3.0-only
//! 组件管理错误。

use std::fmt;

#[derive(Debug)]
pub enum ComponentError {
    InvalidManifest(String),
    Signature(String),
    HashMismatch,
    Download(String),
    Cancelled,
    UnsafeArchive(String),
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    /// OCR 识别进行中，禁止组件变更。
    Busy,
}

impl fmt::Display for ComponentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidManifest(message) => write!(f, "组件清单无效：{message}"),
            Self::Signature(message) => write!(f, "组件清单验签失败：{message}"),
            Self::HashMismatch => f.write_str("组件包 SHA-256 不匹配"),
            Self::Download(message) => write!(f, "组件下载失败：{message}"),
            Self::Cancelled => f.write_str("组件下载已取消"),
            Self::UnsafeArchive(message) => write!(f, "组件包路径不安全：{message}"),
            Self::Io(error) => write!(f, "组件文件操作失败：{error}"),
            Self::Zip(error) => write!(f, "组件包读取失败：{error}"),
            Self::Busy => f.write_str("OCR 识别进行中"),
        }
    }
}

impl std::error::Error for ComponentError {}
impl From<std::io::Error> for ComponentError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<zip::result::ZipError> for ComponentError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}
