// SPDX-License-Identifier: GPL-3.0-only
//! 设置行标识（SYS-5 / ASR-CH-001）；保持控件模型单文件规模有界。

use super::{ToolbarGroup, ToolbarSlot};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowId {
    /// 开机自启开关。
    Autostart,
    /// 连按两次退出开关（OUT-3，issue #120）：有未保存标注时，同一键连按两次才退出。
    ConfirmCancel,
    /// 界面语言（I18N-1，issue #151 / ADR 0047）：通用页一行真下拉。
    Lang,
    /// 截图热键。
    HotkeyShot,
    HotkeyOcr,
    /// 语音输入热键（按一下开始 / 再按停止，支持单按修饰键，ADR 0080）。
    HotkeySpeech,
    /// 语音翻译热键（按一下开始识别、再按停止后翻译并显示结果，默认右 Alt+右 Shift）。
    HotkeySpeechTranslate,
    /// 贴图热键。
    HotkeyPin,
    /// 再次截图键（覆盖层内按下，默认 Shift+F1，issue #118）：当前画面作为新底图重新框选。
    HotkeyRecapture,
    /// 保存（另存为对话框）键（OUT-2 / ADR 0041，默认 Ctrl+S）：覆盖层内带修饰键的组合键。
    HotkeySave,
    /// 快速保存键（OUT-2 / ADR 0041，默认 Alt+S）：按模板路径直接落盘。
    HotkeyQuickSave,
    /// 贴图边框切换热键（M2b，默认 Ctrl+F3）。
    HotkeyBorder,
    /// 长截图键（覆盖层内按下，默认 S）。
    HotkeyLongshot,
    /// 全屏键（覆盖层内按下，默认 F，ADR 0040）：光标所在显示器的整屏作为选区。
    HotkeyFullscreen,
    /// 上次区域键（覆盖层内按下，默认 R，ADR 0040）：复用上次框选区域。
    HotkeyLastArea,
    /// 工具切换键：移动选区（ADR 0036，框选完成后的缺省态；开 = 指针）。
    ToolMove,
    /// 工具切换键（M3）：矩形 / 箭头 / 文本 / 模糊 / 荧光笔 / 高亮。
    ToolRect,
    ToolArrow,
    ToolText,
    ToolBlur,
    ToolHighlight,
    ToolGlow,
    /// 工具切换键：序号标记（EDT-12）。
    ToolNumber,
    /// 工具切换键：直线（EDT-13）。
    ToolLine,
    /// 工具切换键：椭圆（EDT-14）。
    ToolEllipse,
    /// 工具切换键：手绘自由笔画（EDT-15）。
    ToolFreehand,
    ToolWatermark,
    /// 无修饰键风险提示（只读）。
    Widenote,
    /// 一键恢复默认快捷键（SYS-2，快捷键页底部）。
    ResetKeys,
    /// 贴图位置：屏幕中间（M2b）。开 = 居中，关 = 原位置。
    PinPosCenter,
    /// 双击选区空白的动作（ADR 0036）：开 = 贴到屏幕，关 = 复制截图。
    DoubleClick,
    /// 窗口吸附（CAP-6 / ADR 0037，issue #62）：默认开，关闭后行为与未实现本项时一致。
    WindowSnap,
    /// 控件级捕捉（CAP-6 二级 / ADR 0039）：在整窗吸附上再下钻到 UIA 子控件。
    ControlSnap,
    /// 首屏快捷键提示（ADR 0057，issue #271）：没有选区时在屏幕左侧列按键。
    KeyHints,
    /// 屏幕吸色（issue #281）：移动态光标旁显示取色浮层；关掉后不显示（`C` / `Shift` / 方向键微调一并失效）。
    ColorPicker,
    /// 语音输入开关（ADR 0080）：开启前弹出在线识别/麦克风隐私确认。
    SpeechEnable,
    SpeechProvider,
    /// 识别完成后自动提交最终文本。
    SpeechAutoSubmit,
    /// 识别期间显示实时预览（仅浮窗）。
    SpeechPreview,
    /// 无输入焦点时显示原生结果悬浮窗。
    SpeechFloating,
    /// 语音翻译目标语言（Google 翻译语言表的下拉）。
    SpeechTranslateLang,
    /// 划词翻译设置行（ADR 0074）。
    SelEnable,
    SelButtonSize,
    SelDotColor,
    SelAutoHide,
    SelMinLen,
    SelMaxLen,
    SelClipboard,
    SelAlwaysTop,
    SelAutoCopy,
    SelTargetLang,
    SelExcluded,
    /// 识别语言（v1 只读：简体中文）。
    Ocr,
    Translation,
    OcrToolbar,
    OcrHint,
    CompStatus,
    CompVersion,
    CompSignature,
    CompLicense,
    CompModels,
    CompMessage,
    CompCheckUpdate,
    CompInstall,
    CompRollback,
    CompUninstall,
    TransProvider,
    TransBaseUrl,
    TransModel,
    TransSourceLang,
    TransTargetLang,
    TransTimeout,
    TransImageMode,
    TransTest,
    TransApiKey,
    TransClearKey,
    TransErrors,
    TransTemplate,
    TransPointer,
    TransHeaders,
    TransTemplateHint,
    TransHeadersHint,
    TransPointerHint,
    TransBuiltinHint,
    /// 打开日志文件夹（SYS-9 / ADR 0046）：长截图日志常开，用户只需把文件取出来；
    /// 按钮行为复用 `output::quick::open_folder`。
    OpenLogFolder,
    /// 配置文件位置（ADR 0067）：只读一行，展示当前实际路径（exe 同目录或回退的 %APPDATA%）。
    ConfigPath,
    /// 主题：跟随系统。
    ThemeFollow,
    /// 主题：浅色。
    ThemeLight,
    /// 主题：深色。
    ThemeDark,
    /// 界面缩放（CAP-5）：自动（按显示器 DPI + 分辨率）。
    UiScaleAuto,
    /// 界面缩放：固定 100%。
    UiScale100,
    /// 界面缩放：固定 125%。
    UiScale125,
    /// 界面缩放：固定 150%。
    UiScale150,
    /// 界面缩放：固定 175%。
    UiScale175,
    /// 界面缩放：固定 200%。
    UiScale200,
    // 旧版只有一个「整条路径模板」输入框（`QuickTemplate`），ADR 0041 改成目录 + 文件名。
    /// 关于（版本与许可）。
    About,
    /// 作者 / 维护者（关于页，点击用浏览器打开 GitHub 主页）。
    Author,
    /// 发布页（关于页，点击用浏览器打开）：GitHub Releases。
    Homepage,
    /// 项目地址（关于页，点击用浏览器打开）。
    Repo,
    /// 第三方组件声明入口（M5，PRD §9）。
    Licenses,
    /// 检查更新（SYS-7）：右侧显示当前更新状态，整行可点。
    CheckUpdate,
    /// 我要反馈（SYS-8）：不单独占一行，作为「关于」行右侧的按钮；
    /// 点击后把版本 / Windows 版本 / 显示器 / HDR / 显卡写进剪贴板。
    CopyInfo,
    /// 启动时自动检查更新开关（SYS-7）。
    AutoCheckUpdate,
    /// 快速保存后显示通知（OUT-2 / ADR 0041，默认开）。
    SaveNotify,
    /// 快速保存同时复制到剪贴板（OUT-2 / ADR 0041，默认关）。
    SaveCopy,
    /// 保存目录（OUT-2 / ADR 0041）：只读一行，点击 = 用资源管理器选目录。
    QuickDir,
    /// 文件名模板（OUT-2 / ADR 0041）：自绘输入框（不含扩展名，可含变量）。
    QuickName,
    /// 保存格式下拉（PNG / JPEG / WebP）。
    QuickFormat,
    /// 同名策略下拉（自动加序号 / 覆盖）。
    QuickOnExist,
    /// 模板预览（只读）：渲染后的真实路径。**纯展示、不可点**（ADR 0041 修订：
    /// 曾经点它会弹资源管理器，误点代价大且不是用户预期）。
    QuickPreview,
    /// 打开模板目录。
    SaveOpenFolder,
    /// 变量说明（展开浮层，列出所有可用变量）。
    VarHelp,
    /// 自动水印预设（issue #313）：四角文本框。
    WaterTopLeft,
    WaterTopRight,
    WaterBottomLeft,
    WaterBottomRight,
    /// 水印字体（下拉，选项 = 现有字体列表）。
    WaterFont,
    /// 水印文字颜色（下拉，选项 = 快捷色板，色块+色名）。
    WaterColor,
    /// 水印黑底不透明度（0–100% 滑杆）。
    WaterBgAlpha,
    /// 占位符提示行（只读）。
    WaterHint,
    /// 工具栏元素显隐开关（EDT-16）：一个元素一行（多列排布）。
    Toolbar(ToolbarSlot),
    /// 工具栏组头（EDT-16）：整组全显 / 全隐，部分可见时半选。
    ToolbarGroup(ToolbarGroup),
}
