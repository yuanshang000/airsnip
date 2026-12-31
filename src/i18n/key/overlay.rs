// SPDX-License-Identifier: GPL-3.0-only
//! 覆盖层与贴图文案键（`tip.*` / `overlay.*` / `pin.*` / `error.*`，52 条）。

keys!(
    OverlayKey,
    Overlay {
        // ── 工具栏悬浮提示：工具（tip.tool.*，EDT-10）──
        TipToolMove,
        TipToolRect,
        TipToolArrow,
        TipToolText,
        TipToolHighlight,
        TipToolBlur,
        TipToolGlow,
        TipToolNumber,
        TipToolLine,
        TipToolEllipse,
        TipToolFreehand,
        TipToolWatermark,

        // ── 工具栏悬浮提示：控件（tip.*）──
        TipBadgeMenu,
        TipFill,
        TipLineStyle,
        TipUndo,
        TipRedo,
        TipPin,
        TipOcr,
        TipTranslate,
        TipCancel,
        TipLongshot,
        TipCopy,
        /// 「另存为」——与快捷键页的 `KeySave`（保存）区分。
        TipSave,
        TipQuickSave,
        /// 水印透明度滑杆（EDT-23）：直接拖。
        TipWaterAlpha,
        /// 水印间距滑杆（EDT-23）：直接拖。
        TipWaterGap,
        /// 第二行透明度滑杆的标签。
        WaterAlpha,
        /// 第二行间距滑杆的标签。
        WaterGap,
        /// 色块气泡（`{hex}`）。
        TipColorSwatch,
        /// 渐变色块气泡（`{from}` / `{to}`）。
        TipGradientSwatch,
        /// 圆角控制柄气泡。
        TipRadius,

        // ── 水印第二行（EDT-23 / ADR 0051）──
        /// 「文字」按钮。
        WaterText,
        /// 「图片」按钮。
        WaterImage,
        /// 「单个」按钮。
        WaterSingle,
        /// 「平铺」按钮。
        WaterTile,
        /// 「换图」按钮。
        WaterPickImage,

        // ── 取消截图提示（overlay.cancel.*）──
        /// 鼠标右键的键名（提示里与 `Esc` 并列）。
        CancelKeyRightButton,
        /// 贴图编辑模式下的取消提示（`{key}`）。
        CancelHintEditing,
        /// 普通截图下的取消提示（`{key}`）。
        CancelHintCapture,

        // ── 首屏快捷键提示（overlay.hints.* / issue #271 / ADR 0057）──
        /// 全屏键的说明。
        HintFullscreen,
        /// 上次区域键的说明。
        HintLastArea,
        /// 滚轮切吸附层级的说明（ADR 0039）。
        HintWheelLevel,
        /// 滚轮那行的键名列（滚轮没有 VK，只能写名字）。
        HintWheelKey,
        /// 再次截图的说明（issue #118）。
        HintRecapture,
        /// 退出键的说明。
        HintExit,
        /// 贴图编辑提示的保存行键名（issue #302）。
        HintPinSaveKey,
        /// 贴图编辑提示：保存到贴图（issue #302）。
        HintPinSave,
        /// 贴图编辑提示：取消编辑（issue #302）。
        HintPinCancel,

        // ── 覆盖层轻提示（overlay.toast.*）──
        /// 快速保存成功（`{name}`）。
        ToastSaved,

        // ── 文本输入与剪贴板互通（issue #220 / ADR 0049）──
        /// 复制标注文字成功（`{n}`）。
        TextCopied,
        TextCopyFailed,
        TextPasteEmpty,
        /// 粘贴超出 4096 字被截断（`{n}`）。
        TextPasteTruncated,

        // ── 屏幕吸色（issue #255 / ADR 0055）──
        /// 取色浮层提示：`Shift` 切换色值格式。
        PickerHintFormat,
        /// 取色浮层提示：`C` 复制色值。
        PickerHintCopy,

        // ── 输出错误（overlay.output.*）──
        OutputPinAllocFailed,
        OutputPinLockFailed,
        /// `{e}`
        OutputCopyFailed,
        OcrResultEmpty,
        OcrResultTitle,
        /// OCR result window states, actions and localized error categories (ADR 0069).
        OcrLoading,
        OcrTranslate,
        OcrRetry,
        OcrOpenSettings,
        OcrCopy,
        OcrCancel,
        OcrTranslating,
        OcrCancelled,
        OcrTimeout,
        OcrErrorComponentMissing,
        OcrErrorComponentDamaged,
        OcrErrorComponentIncomplete,
        OcrErrorInitFailed,
        OcrErrorRecognizeFailed,
        OcrErrorInvalidImage,
        OcrErrorServiceUnavailable,
        OcrErrorResponseInvalid,
        OcrErrorResponseTooLarge,
        OcrErrorEmptyTranslation,
        OcrErrorNetwork,
        OcrErrorTls,
        OcrErrorHttp,
        OcrErrorConfig,
        /// 原生图片翻译状态卡片与确认提示（ADR 0075）。
        OcrNativeImageTitle,
        OcrNativeImageHint,
        OcrImageUploadConfirmTitle,
        /// `{url}`
        OcrImageUploadConfirm,
        OcrErrorRateLimited,
        OcrErrorServer,
        /// Google 人机验证（ADR 0079）。
        OcrErrorGoogleVerify,
        OcrErrorGoogleVerifyHint,
        OcrErrorGoogleVerifyStill,
        OcrErrorRateLimitVerifyHint,
        OcrFieldImageMode,
        /// 翻译结果窗口关闭按钮（与「取消」区分）。
        OcrClose,
        /// 翻译未开启时的禁用原因（TR-01）。
        OcrTranslateOff,
        /// 无可翻译文本时的禁用原因。
        OcrTranslateNoText,
        /// 结果窗口错误提示：组件未安装。
        OcrHintComponentMissing,
        /// 结果窗口错误提示：组件损坏。
        OcrHintComponentDamaged,
        /// 结果窗口错误提示：模型文件缺失。
        OcrHintComponentIncomplete,
        /// 结果窗口错误提示：初始化失败。
        OcrHintInit,
        /// 结果窗口错误提示：可重试。
        OcrHintRetry,
        /// 结果窗口错误提示：选区图像无效。
        OcrHintInvalidImage,
        /// 结果窗口错误提示：服务不可用。
        OcrHintService,
        /// 翻译配置错误提示：到设置修正。
        OcrHintTranslationConfig,
        /// 翻译字段级错误：Base URL。
        OcrFieldBaseUrl,
        /// 翻译字段级错误：目标语言。
        OcrFieldTargetLanguage,
        /// 翻译字段级错误：模型。
        OcrFieldModel,
        /// 翻译字段级错误：API 密钥。
        OcrFieldApiKey,
        /// 翻译字段级错误：超时。
        OcrFieldTimeout,
        /// 翻译字段级错误：请求模板。
        OcrFieldTemplate,
        /// 翻译字段级错误：响应指针。
        OcrFieldPointer,
        /// 翻译字段级错误：请求头。
        OcrFieldHeaders,
        /// 翻译窗口卡片标题与字数统计。
        OcrSourceTitle,
        OcrTranslationTitle,
        /// `{n}`
        OcrCharCount,
        /// 统一结果窗口：识别区 / 翻译区动作与状态（ADR 0069）。
        OcrRecognizeAgain,
        OcrSelectAll,
        OcrPinWindow,
        OcrUnpinWindow,
        OcrRetranslate,
        OcrTranslationSettings,
        OcrCopyTranslation,
        /// Google 验证恢复按钮（ADR 0079）。
        OcrGoogleOpenBrowser,
        OcrGoogleRetry,
        OcrToastBrowserOpened,
        OcrToastBrowserFailed,
        OcrEdited,
        OcrTranslateHint,
        OcrResultWindowTitle,
        /// 结果窗口按钮点击反馈提示。
        OcrToastSourceCopied,
        OcrToastTranslationCopied,
        OcrToastCopyFailed,
        OcrToastSelectAll,
        OcrToastRecognizing,
        OcrToastPinned,
        OcrToastUnpinned,
        OcrToastSettingsOpened,
        /// `{lang}`
        OcrToastTargetLanguage,
        /// `{name}`
        OcrToastProvider,
        /// 翻译窗口语言标签（常见语言本地化显示，未知代码原样展示）。
        OcrLangAuto,
        OcrLangZhHans,
        OcrLangZhHant,
        OcrLangEn,
        OcrLangJa,
        OcrLangKo,
        OcrLangFr,
        OcrLangDe,
        OcrLangEs,
        OcrLangRu,
        /// `{e}`
        OutputSaveFailed,
        /// `{e}`
        QuickSaveFailed,

        // ── 贴图右键菜单与提示（pin.*）──
        PinMenuEdit,
        PinMenuCopy,
        PinMenuSave,
        PinMenuClose,
        PinMenuCloseAll,
        /// `{e}`
        PinCopyFailed,
        /// 贴图数量上限（`{limit}`）。
        PinLimitReached,
        /// 上限提示框标题。
        PinLimitTitle,
        /// 贴图编辑写回时内存分配失败。
        PinEditAllocFailed,
        /// 贴图编辑写回时内存锁失败。
        PinEditLockFailed,

        // ── 窗口与初始化错误（error.*，用户可见 MessageBox）──
        /// `{e}`
        ErrorOverlayWindow,
        ErrorPinWindowClass,
        /// `{e}`
        ErrorPinWindowCreate,
        /// `{e}`
        ErrorPinCreate,
        ErrorPinSize,
        /// 贴图边框（1px 蓝边）合成失败。
        ErrorPinBorderFailed,
        ErrorClipboardOpen,
    }
);
