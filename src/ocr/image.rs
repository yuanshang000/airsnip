// SPDX-License-Identifier: GPL-3.0-only
//! OCR 输入图像：RGBA 选区 → 紧凑 RGB（ADR 0069）。
//!
//! RapidOCRLite 接受行主序 8 位 RGB；AirSnip 截图为 RGBA，进入 FFI 前只做
//! 一次无损去 alpha 转换，不修改原始截图，也不对像素做放大或二值化。

use super::OcrError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbImage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

impl RgbImage {
    /// 校验尺寸与缓冲区后构造。
    pub fn new(width: u32, height: u32, rgb: Vec<u8>) -> Result<Self, OcrError> {
        if width == 0 || height == 0 {
            return Err(OcrError::InvalidImage(format!("图像尺寸不能为 0：{width}x{height}")));
        }
        if width > i32::MAX as u32 || height > i32::MAX as u32 {
            return Err(OcrError::InvalidImage(format!(
                "图像尺寸超出引擎范围：{width}x{height}"
            )));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(3))
            .ok_or_else(|| OcrError::InvalidImage("图像字节数溢出".into()))?;
        if rgb.len() != expected {
            return Err(OcrError::InvalidImage(format!(
                "RGB 字节数不匹配：期望 {expected}，实际 {}",
                rgb.len()
            )));
        }
        Ok(Self { width, height, rgb })
    }

    /// 由 RGBA 原始缓冲构造，丢弃 alpha 通道。
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Self, OcrError> {
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .ok_or_else(|| OcrError::InvalidImage("图像像素数溢出".into()))?;
        let expected = pixels
            .checked_mul(4)
            .ok_or_else(|| OcrError::InvalidImage("RGBA 字节数溢出".into()))?;
        if rgba.len() != expected {
            return Err(OcrError::InvalidImage(format!(
                "RGBA 字节数不匹配：期望 {expected}，实际 {}",
                rgba.len()
            )));
        }
        let mut rgb = Vec::with_capacity(pixels * 3);
        for px in rgba.chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        Self::new(width, height, rgb)
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    /// 从原始截图像素图裁剪选区并去掉 alpha，得到送入 OCR 的 RGB 图。
    /// 不读取标注对象、不缩放、不二值化、不做 EXIF 变换。
    pub fn from_pixmap_region(
        original: &tiny_skia::Pixmap,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) -> Result<Self, OcrError> {
        if x < 0
            || y < 0
            || width == 0
            || height == 0
            || x as u32 + width > original.width()
            || y as u32 + height > original.height()
        {
            return Err(OcrError::InvalidImage("选区超出原图范围".into()));
        }
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        let data = original.data();
        for row in 0..height {
            for col in 0..width {
                let i = (((y as u32 + row) * original.width() + x as u32 + col) * 4) as usize;
                rgb.extend_from_slice(&data[i..i + 3]);
            }
        }
        Self::new(width, height, rgb)
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn rgb(&self) -> &[u8] {
        &self.rgb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_to_rgb_drops_alpha_in_order() {
        let rgba = [1, 2, 3, 255, 4, 5, 6, 0, 7, 8, 9, 128, 10, 11, 12, 1];
        let img = RgbImage::from_rgba(2, 2, &rgba).unwrap();
        assert_eq!(img.rgb(), &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    }

    #[test]
    fn rejects_zero_and_mismatched_buffers() {
        assert!(RgbImage::new(0, 1, Vec::new()).is_err());
        assert!(RgbImage::new(1, 1, vec![0; 2]).is_err());
        assert!(RgbImage::from_rgba(1, 1, &[0; 3]).is_err());
    }
}
