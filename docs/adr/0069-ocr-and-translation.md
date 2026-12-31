# ADR 0069：基于 RapidOCRLite 的离线 OCR 与可选在线翻译

## 状态

已采纳，取代 ADR 0035 中关于 OCR / 翻译的结论。ADR 0022 与 ADR 0035 保留为历史记录。

## 背景

ADR 0035 因 WinRT OCR 精度、常驻开销与需求膨胀撤掉了 OCR / 翻译。现按新任务书重新引入，但边界与旧实现不同：

- OCR 引擎改为外置 RapidOCRLite DLL + PP-OCRv6 模型，按需加载，不常驻、不静态链接；
- 翻译与 OCR 解耦，只发送 OCR 文本，不发送截图图像，且必须由用户主动触发；
- 不恢复旧 `src/ocr/`（WinRT）与旧气泡窗口代码。

## 决策

### 1. 组件与加载边界

- 主程序不静态编译 OCR 模型，不启动时加载 OCR DLL，不创建常驻 OCR 子进程。
- RapidOCRLite DLL、PP-OCRv6 检测 / 识别模型与字典作为独立组件，放在 exe 同级 `components\ocr\<版本>\`（Phase 2 由组件管理器安装）。
- 仅允许 Apache-2.0 的引擎与 PP-OCRv6 权重；**禁止下载、打包或启用 lite / Indra 权重**（修改版 OpenRAIL-M，有使用范围限制）。
- DLL 未签名，完整性依赖独立组件清单的 Ed25519 签名与 SHA-256 校验。

### 2. OCR 运行约束

- 通过 Rust FFI 动态加载 DLL；同一时刻只允许一个 OCR 任务。
- 强制 `backend = CPU`、`rec_parallelism = 2`、`det_batch_size = 1`、其余批处理并行度为 1，`use_cls = 0`、`model_type = PPOCR`；SDK 内部常驻 SIMD 线程池通过 `PPOCR_BENCH_THREADS=2` 设默认上限（用户显式配置时尊重用户），首次加载前写入。
- 识别在独立后台线程执行，禁止在 UI 线程执行；失败只影响 OCR 结果，不影响截图。
- 引擎空闲 60 秒后释放，识别结果 / 图像缓冲通过对应 C ABI free 函数释放。
- 输入为选区原始截图（`Overlay.original`）的裁剪，不含标注对象。

### 3. 翻译边界

- 默认 Provider 为内置 Google GTX（`google_gtx`），同时支持内置 Bing 网页接口、OpenAI Compatible 与自定义 REST Provider，使用 WinHTTP（ADR 0071）；加载配置时保留所有已知 Provider 取值，未知值回落默认 Google GTX（ADR 0047）。
- API Key 用 Windows DPAPI 加密保存，不写入明文 `config.toml`、不写日志、不上传。
- 仅发送 OCR 文本；超时、取消、HTTP 错误不得影响 OCR 原文显示。
- 例外：ADR 0075 的 Index-Translate 原生图片模式可在用户显式触发并每次确认上传后发送选区截图（PNG Base64），不经过本地 OCR；其余 Provider 与场景仍只发送文本。
- 首期不承诺表格、公式或版式重建。

### 4. 统一结果窗口与新 UI

- 框选后工具栏提供「识图 / 翻译 / 复制 / 保存图片 / 取消」入口；识图与翻译共用同一张自绘结果窗口（类名 `airsnip.ocr-result`），不再维护独立的翻译伴随窗口。
- 识图只执行 OCR；翻译在无当前裁剪的 OCR 缓存时先识别再自动翻译，已有缓存时直接基于当前原文翻译。原文优先使用用户编辑结果。
- 原文卡片支持直接编辑（点击定位、拖选、`Ctrl+A/C/V/X`、方向键 / Home / End / Backspace / Delete / 换行）、复制、全选、重新识别、固定窗口、打开设置；翻译卡片支持复制译文、重新翻译、翻译设置和目标语言下拉。
- 原文与译文是两张独立卡片，分别滚动、分别显示状态与错误；翻译失败、超时、取消只影响翻译卡片，不改写原文 OCR 状态与复制结果。
- 修改翻译引擎 / 目标语言 / 端点后仅在翻译面板已请求且配置变化时自动重译（请求进行中也会取消旧请求并重启），不重新 OCR；翻译请求继续异步执行。
- 窗口为**无边框自绘窗口**：去掉 `WS_CAPTION` / `WS_SYSMENU` / `WS_MAXIMIZEBOX`，保留 `WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX`；`WM_NCCALCSIZE` 返回 0 使客户区覆盖整个窗口，自绘顶部栏（品牌标识 + 标题 + 标签页 + 自绘最小化 / 关闭按钮）是唯一标题区域，不再出现系统标题栏或重复关闭按钮。`WM_NCHITTEST` 按缩放后的边框厚度返回 `HTLEFT/RIGHT/TOP/BOTTOM` 及四角用于系统缩放，按钮 / 标签区域返回 `HTCLIENT`，标题栏空白返回 `HTCAPTION` 由系统拖动；按光标所在显示器工作区夹取并响应 `WM_DPICHANGED`，两张卡片按百分比分配高度，保证最小尺寸与多 DPI 下正文、按钮不越界 / 不重叠。
- 结果窗口**默认始终置顶**：`State.topmost` 默认 `true`，每次新识图 / 翻译 / 本地错误展示都重置为置顶；通过 `MSG_PRESENT` 在结果窗口线程执行 `ShowWindow(SW_RESTORE)`（最小化时还原）、`SetWindowPos(HWND_TOPMOST, SWP_SHOWWINDOW)`、`BringWindowToTop` 与 `SetForegroundWindow`，正常 UI 激活路径一次性完成，不做轮询或无限抢焦点循环。已存在结果窗口时复用同一 `HWND` 原地更新内容并再次激活，不重复创建窗口；OCR 完成时再发送一次 `MSG_PRESENT` 确保结果不被遮挡。用户仍可用「固定窗口 / 取消固定」切换置顶，关闭后资源释放并恢复默认置顶状态。
- 现代桌面视觉：浅色浅灰蓝底 `#F3F5FA`、蓝色主强调 `#2563EB`、紫色翻译次强调 `#7C3AED`（深色主题各自提亮）、18px 圆角卡片 + 柔和双层轻阴影、减少冗余边框、顶部胶囊标签页与状态胶囊；主数据字号 ≥16、次级正文 ≥15，仍为纯 CPU tiny-skia + DirectWrite 自绘。
- 截图工具栏「识图 / 翻译 / 复制 / 保存图片 / 取消」图标改为 Lucide 线性风格（`scan-text` / `languages` / `copy` / `image-down` / `x`），统一 24 网格、2px 圆头圆角描边；图标解析器扩展支持根 / 路径 `stroke` 属性并在加载时用 `PathStroker` 转轮廓，保留既有 Material 填充图标兼容；工具栏按钮仍保留中文文字标签与悬停提示。
- 性能边界不变：不重复初始化 OCR 引擎；关闭窗口取消在途任务并释放状态，OCR 引擎按既有空闲 60 秒策略回收，无驻留后台进程、无轮询与定时器。

**新旧界面对比**

| 维度 | 旧 UI | 新 UI |
|---|---|---|
| 窗口结构 | OCR 结果窗口与翻译窗口分离，需在独立窗口查看 / 操作 | 单个统一结果窗口，原文与译文上下两张独立卡片同屏展示 |
| 工具栏入口 | OCR 默认隐藏，翻译入口不完整 | 识图、翻译、复制、保存、取消默认可见，可配置显隐 |
| 翻译触发 | 依赖结果窗口按钮，缺少同一裁剪缓存复用语义 | 「翻译」无缓存先 OCR 再译，有缓存直接译；缓存包含当前编辑文本 |
| 原文编辑 | 仅可选中复制 | 可直接编辑、粘贴 / 剪切 / 全选，并支持编辑后重新翻译 |
| 设置联动 | 关闭 / 重开设置后重新触发 | 引擎 / 目标语言 / 配置变化仅重译当前原文，不重复 OCR |
| 窗口形态 | 固定尺寸、系统标题栏、无置顶 / 缩放 | 无边框自绘标题栏，可拖动 / 缩放、默认置顶且可取消固定，适配多 DPI |
| 失败隔离 | 翻译失败状态与 OCR 耦合较紧 | 翻译失败 / 超时 / 取消与原文展示、复制完全隔离 |

### 5. 文档与界面

- 新增用户可见文案必须进四语语言表；设置面板新增 OCR / 翻译页。
- 工具栏新增「识图」「翻译」「取消」槽位并默认显示：框选后可直接识图、翻译、复制、保存图片或取消；沿用工具栏显隐设置与窄屏 / 高缩放夹取策略，用户可在设置里单独隐藏。

## 影响

- 新增 `src/ocr/`、后续 `src/translate/`、`src/component/`。
- 修改 `overlay/toolbar`、`overlay/annotate/output`、`settings`、`i18n`、`app` 消息分发等。
- 同步修订 `AGENTS.md`、PRD §5.2、README 与 `THIRD-PARTY.md`。

## 实现状态

- `src/ocr/ffi.rs` 通过动态加载解析 RapidOCRLite C ABI 符号，主程序不静态链接 DLL；`src/ocr/engine.rs` 在首次任务时校验模型、初始化并强制 CPU / 两线程 / PPOCR，`Drop` 释放结果与引擎。
- `src/ocr/service.rs` 提供共享的单任务后台 worker（串行队列、最新代际生效、空闲 60 秒释放引擎）；启动与空闲不创建识别线程、不加载 DLL。
- `src/ocr/runtime.rs` 优先读取 `components\ocr\current`，兼容手动路径；组件缺失/损坏时仍允许触发，由结果窗口展示本地化原因与「打开设置 / 重试」。
- 统一结果窗口为无边框自绘窗口（tiny-skia + DirectWrite，最小字号 16/15），采用浅灰蓝底、蓝色主强调 + 紫色翻译次强调、顶部品牌标题栏与胶囊标签页、大圆角卡片柔和轻阴影与状态胶囊：原文卡片显示字数 / 已编辑 / 加载状态与复制、全选、重新识别、固定窗口按钮；翻译卡片显示目标语言与当前 Provider、独立滚动，并提供翻译 / 重新翻译 / 取消、复制译文、翻译设置按钮。窗口移除系统标题栏 / 系统关闭按钮，自绘标题栏支持拖动与最小化 / 关闭按钮，边缘支持缩放与 DPI 变化，按光标所在显示器工作区夹取；默认置顶并通过 `MSG_PRESENT` 正常激活 / 还原 / 前台显示，复用同一窗口实例；翻译按钮在未开启时可见但禁用并显示原因，点击时读取最新配置与 DPAPI 密钥，取消 / 超时通过关闭请求句柄中断阻塞调用。旧独立翻译窗口（`result_translate_model/render/window.rs`）已移除。
- 设置面板新增 OCR 页（通用 / 组件）与翻译页（通用 / 自定义请求），包含 OCR 热键默认 `T`（Hotkeys 页）、工具栏 OCR 按钮开关、Provider（OpenAI 兼容 / 自定义 REST / Google GTX / Bing 网页接口，内置接口无需密钥并隐藏凭据字段）/ Base URL / 模型 / 源语言 / 目标语言 / 超时 / API Key 密文保存与清除、自定义模板 / 响应 JSON Pointer / 请求头、字段级校验与保存前规范化；组件管理支持检查更新、下载安装、回滚与二次确认卸载，打开面板不联网。
- 真实 RapidOCRLite + PP-OCRv6 tiny 组件、真实截图框选与 Google GTX 翻译已在界面端到端跑通（框选夹具文字 → 识图 → 翻译：输出「AirSnip OCR 测试 123 / 你好世界456」；`real_engine_recognizes_ppm_fixture` 输出 `AIRSNIP OCR TEST 123`）；Bing 网页接口已通过真实接口集成测试（`real_bing_web_translates_hello_world`，ignored）。当前仓库不打包任何 OCR 组件，组件缺失时仍由结果窗口展示本地化原因与设置入口。

## 未采纳方案

- 继续使用 `Windows.Media.Ocr`：精度与旧问题未解决。
- 把模型或 ONNX Runtime 静态编入主程序：违反体积与组件边界。
- 发送截图图像到多模态接口：扩大隐私边界，且与“只翻译 OCR 文本”解耦目标冲突。
