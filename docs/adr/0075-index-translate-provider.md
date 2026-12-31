# ADR 0075：Bilibili Index-Translate 文本与原生图片翻译

- 状态：已实现（自动化测试使用本地 Mock；真实服务与线上模型待人工验收）
- 日期：2026-12-31
- 相关：ADR 0047（i18n / 配置容错）、ADR 0069（OCR 与翻译边界）、ADR 0071（内置翻译 Provider）、ADR 0074（全局划词翻译）

## 背景

在现有 OpenAI 兼容 / 自定义 REST / 内置 Google GTX、Bing 之外，接入无需 API Key 的
Bilibili Index-Translate（`Index-Translate-35B-A3B`），并支持两种截图翻译方式：

1. 本地 OCR + 文本翻译（现有流程）；
2. Index-Translate 原生图片翻译（直接上传选区截图，不经过本地 OCR）。

约束：复用现有 WinHTTP 传输、超时、取消、字段校验与结果窗口；不引入新 WebView2、不常驻进程、
不硬编码或记录密钥 / 用户原文 / 截图内容；图片上传前必须由用户显式触发并确认。

## 决策

1. **Provider 与配置**：`ProviderKind` 新增 `index_translate`，显示名 `Bilibili Index-Translate`；
   默认地址 `https://index-translate.bilibili.com/v1`、默认模型 `Index-Translate-35B-A3B`；
   设置页可编辑 Base URL 与模型，留空回落官方默认值。无需且不使用 API Key：`requires_api_key()`
   返回 false，旧配置残留的 OpenAI 密钥不会被读取用于请求（文本与图片请求均不发送 `Authorization`）。
   `ScreenshotTranslateMode` 新增 `ocr_text`（默认）/ `native_image`，未知值容错回落到 `ocr_text`，
   旧配置缺字段自动为 `ocr_text`；自定义枚举保持手写容错反序列化（ADR 0047）。
2. **文本协议**（`translate/index_translate.rs`）：POST `{base}/chat/completions`，请求头仅
   `Content-Type: application/json` 与官方要求的 `User-Agent: Index-Translate-Client/1.0`
   （避免 WAF 拒绝）。请求体：
   `model`、`messages:[{role:"user",content:"请将以下[源语言]文本翻译为<目标语言>，只输出译文，不要解释：\n\n<text>"}]`、
   `temperature: 0`、`stream: false`、`chat_template_kwargs: {"enable_thinking": false}`。
   源语言为 `auto` / 空时不写源语言由模型自动检测；目标语言与源语言按语言代码动态替换为中文语言名。
   解析 `choices[0].message.content`，剥离 `<think>...</think>` 与残留标签，空内容报
   `EmptyTranslation`，缺字段报 `MissingTranslation`。
3. **原生图片协议**（`translate/index_image.rs`）：把 `RgbImage` 用现有 `png` 编码为 PNG，再手写标准
   Base64（不引入新依赖），生成 `data:image/png;base64,...`；请求体使用 OpenAI 兼容 `content` 数组：
   `{"type":"text","text":"请将图片中的文字翻译为<目标语言>，只输出译文。"}` 与
   `{"type":"image_url","image_url":{"url":"data:image/png;base64,..."}}`，其余字段与文本请求一致。
   `ImageTranslationBackend` 复用 `TranslationBackend` / `run_with_timeout` / `send_request`。
4. **流程与确认**：工具栏「翻译」在 `uses_native_image()` 时路由到原生图片结果态，**即使同一裁剪已有
   缓存 OCR 文本也不调用本地 OCR**；结果窗口原文卡片显示原生图片说明与隐私提示，不提供复制 / 全选 /
   重新识别。首次翻译、重新翻译、切换目标语言均先弹出确认框，明确显示将上传截图的目标 Base URL；
   拒绝则不发任何请求且保留窗口。设置页保存不会自动重触发原生图片上传；切换设置后由用户显式点击重试
   并再次确认。取消沿用取消令牌（关闭 WinHTTP 句柄）与 `TranslationModel` 代际校验，迟到响应丢弃。
   原生图片模式下结果窗口的 OCR 文本编辑、识别等入口不作用于图片。
5. **设置页**：Index-Translate 的翻译通用页隐藏 API Key / 清除密钥行，改为「截图翻译方式」下拉、
   「测试连接」按钮与状态 / 提示行（无需新增超出 552 固定高的行）。选择 Index-Translate 时预置默认
   地址与模型（可改）；字段变更会清除旧测试状态。测试连接在后台线程发送固定探针 `"Hello"`，
   不发送任何用户原文或截图，经 `WM_TRANS_TEST` 通知重绘；超时、HTTP 429、HTTP 5xx、网络错误分别给出
   本地化提示。常规请求的错误状态同样对 429 与 5xx 使用单独文案。
6. **错误与隐私**：`TranslateError` 仅携带类别 / 状态码，不含请求体、响应体、密钥、原文或图片；
   新增本地 PNG 编码失败类别 `ImageEncode`；不新增日志输出。全局划词翻译、语音翻译、结果窗口文本翻译
   复用同一 Provider，文字请求不附带图片。

7. **语音翻译回退**：翻译 Provider 为内置 Google GTX 且请求失败（网络、超时、HTTP、解析或空译文）时，
  自动回退到 Bilibili Index-Translate 官方默认地址与模型重试一次；回退请求不携带任何 API Key，
  每次尝试使用独立取消令牌避免 Google 超时令牌导致回退被立即取消；Google 成功或当前 Provider
  非 Google 时不访问 Index-Translate（`speech/host/flow/translate/fallback.rs`）。

## 自动化测试

`src/spec_tests/index_translate_tests.rs` 使用项目既有 `HttpTransport` Mock：无 API Key 请求格式与请求头、
Base URL / 模型可改、中英日互译提示词、长文本不截断、PNG / Base64 回环、图片请求体与无 Authorization、
429 / 5xx / 空响应 / JSON 解析失败、超时取消与迟到结果丢弃、原生图片态不触发 OCR、配置保存恢复与旧配置
兼容；并补充结果错误映射、上传确认文案、设置页行布局与测试按钮状态测试。现有 OpenAI / 自定义 REST /
Google / Bing 测试保持通过。

## 已知限制

- 原生图片翻译依赖 Index-Translate 服务的多模态接口与可用网络；自动化测试只验证协议与状态机，
  真实端点、模型输出质量与线上限流待人工端到端验收。
- 图片以 PNG 原始分辨率上传，超大选区受现有响应 1 MiB 与超时约束；不提供本地图片压缩。
- 原生图片结果仅展示模型返回的纯文本译文，不保留原图版式或逐行区域映射。
