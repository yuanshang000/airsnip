// SPDX-License-Identifier: GPL-3.0-only
//! 工具栏「翻译」路由判定（ADR 0075）：原生图片模式绝不调用本地 OCR，即使同一裁剪已有缓存文本。

/// 工具栏「翻译」的路由：原生图片模式永远不走本地 OCR（即使同一裁剪已有缓存文本）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TranslateRoute {
    NativeImage,
    CachedText,
    RecognizeThenTranslate,
}

pub(super) fn translate_route(native_image_mode: bool, has_cached_text: bool) -> TranslateRoute {
    if native_image_mode {
        TranslateRoute::NativeImage
    } else if has_cached_text {
        TranslateRoute::CachedText
    } else {
        TranslateRoute::RecognizeThenTranslate
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_image_mode_never_routes_to_local_ocr_even_with_cached_text() {
        assert_eq!(translate_route(true, false), TranslateRoute::NativeImage);
        assert_eq!(translate_route(true, true), TranslateRoute::NativeImage);
        assert_eq!(translate_route(false, true), TranslateRoute::CachedText);
        assert_eq!(translate_route(false, false), TranslateRoute::RecognizeThenTranslate);
    }
}
