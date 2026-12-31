# ADR 0071：内置 Google 翻译（GTX）与 Bing 翻译（网页接口）

## 状态

已采纳，作为 ADR 0069 翻译 Provider 的补充。

## 背景

ADR 0069 首期只提供 OpenAI Compatible 与自定义 REST 两种 Provider，两者都需要用户自行准备接口地址、模型或密钥。为了开箱即用，增加不需要配置密钥的内置网页接口选项，同时保持“只发送用户显式触发的 OCR 文本、不发送截图图像”的边界。

## 决策

- `ProviderKind` 新增 `google_gtx` 与 `bing_web` 两种取值；默认 Provider 为内置 Google GTX，设置下拉顺序为 Google GTX → OpenAI Compatible → 自定义 REST → Bing 网页接口；未知值回落默认 Google GTX（ADR 0047）。配置加载时必须保留所有已知 Provider 原始取值（`google_gtx` / `bing_web` / `openai_compatible` / `custom_rest`），不得在启动迁移时改写为其他 Provider。
- 内置 Provider 不需要也不读取 Base URL、模型与 API Key；校验只要求目标语言非空、超时在 5–120 秒之间。设置页在选中内置 Provider 时隐藏上述字段并展示隐私提示。
- Google GTX：`GET https://translate.googleapis.com/translate_a/single?client=gtx&sl=&tl=&dt=t&q=`，`q` 做完整百分号编码；拼接响应数组第一段各 segment 的译文。
- Bing 网页接口：先 `GET https://www.bing.com/translator` 解析页面中的 `IG`、防滥用 `key/token` 与 `translator.*` IID，再 `POST https://www.bing.com/ttranslatev3` 表单（`fromLang` / `to` / `text` / `token` / `key`），解析 `[0].translations[].text`。每次请求重新获取令牌，不缓存会话。
- 语言代码映射：应用内的 `zh-Hans` / `zh-Hant` 分别映射为 Google 的 `zh-CN` / `zh-TW`、Bing 的 `zh-Hans` / `zh-Hant`；源语言为 `auto` 时 Google 传 `sl=auto`，Bing 传 `fromLang=auto-detect`。
- HTTP 传输层增加 GET 支持（Bing 取令牌页与 Google GTX）；两者仍复用禁止跟随重定向、1 MiB 响应上限、取消/超时与脱敏错误映射。
- 内置 Provider 不需要 API Key，因此结果窗口翻译流程在缺少密钥文件时传入空密钥并继续执行；OpenAI Compatible / 自定义 REST 的密钥必填规则保持不变。

## 影响

- 新增 `src/translate/builtin.rs`，扩展 `src/translate/` 的请求方法、校验与后端分派。
- 设置面板翻译页 Provider 下拉新增两项；内置 Provider 隐藏 Base URL / 模型 / API Key / 清除密钥行，改为只读提示。
- 新增四语 Provider 名称与内置提示文案。

## 限制

- 两个接口均为非官方稳定契约的网页接口，上游改版、限流或网络不可达时可能返回错误；错误只影响本次翻译，不影响 OCR 原文。
- Google 服务在部分网络环境（包括中国大陆直连）不可达；Bing 网页接口可直连时可用，但同样可能受地区重定向或风控影响。
