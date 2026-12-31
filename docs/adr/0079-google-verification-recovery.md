# ADR 0079：Google 翻译人工验证识别与恢复机制（实验性）

- 状态：**已回退**（v1.3.3 发布，v1.3.4 撤回；实测浏览器验证无法解除 Google 对程序请求的限制）
- 日期：2026-12-31
- 相关：ADR 0047（i18n / 配置容错）、ADR 0069（OCR 与翻译）、ADR 0078（结果窗口交互）

## 背景

内置 Google GTX 翻译在出口 IP 被判定为异常流量时，会返回 `302` 跳转到
`google.com/sorry` 验证页，或直接返回 200 的验证 HTML；旧实现把前一种显示成笼统的
`翻译服务请求失败 (HTTP 302)`，后一种被当成响应体解析后报 JSON 无效，用户不知道该做什么。
本机制只做「识别 + 引导用户在系统浏览器完成验证 + 手动重试」，不解决验证码、不读取浏览器数据。

## 决策

1. **识别统一放在 HTTP 边界**（`translate/http.rs::send_request`，所有服务与传输共享）：
   - `3xx` 且 `Location` 为 **https、Google 官方域名（`google.com` / `*.google.com`）、路径
     `/sorry` 或其子路径** → `TranslateError::GoogleVerification`，并记下内存中的验证地址；
     其它 `3xx`（含非 Google、http、伪域名如 `evilgoogle.com`）保持 `TranslateError::Redirect`。
   - WinHTTP 继续使用 `WINHTTP_OPTION_REDIRECT_POLICY_NEVER`，仅对 3xx 读取 `Location` 头
     （`translate/winhttp_location.rs`），**不跟随任何未知重定向**。
   - `200` 且响应体以 `<` 开头并包含 `google.com/sorry` 或 `unusual traffic` + `google` →
     `GoogleVerification`，绝不把验证页当译文解析。正常 JSON 不受影响。
   - `429` 仍单独作为限流（`Http(429)`），不一律当成验证码；Google 服务下提示文案附带
     「稍后重试或检查浏览器是否需要验证」，不自动换服务或循环重试。
   - WinHTTP 的 TLS / 证书类错误码映射为 `TranslateError::Tls`（与普通网络错误分开提示）。
   - `TranslateError::GoogleVerification` 不携带验证地址、URL 参数、响应体、原文或密钥；
     验证地址只保存在内存静态里，窗口关闭（`cleanup_all`）即清空，无持久化。
2. **结果窗口复用**：`TransPanelBody::Verify { title, detail, can_open }`。
   在 Google 服务且开启「检测到验证时显示提示」时显示：
   - 标题「Google 翻译需要人工验证」+ 说明（提示先在浏览器完成验证，再回来重试）；
   - 页脚按钮「打开浏览器验证」（仅 `can_open` 时）与「验证完成，重新尝试」；
     右侧服务下拉照常保留，可手动切换其它翻译服务（不会自动向第三方发送）。取消 = 关闭窗口。
   - 用户点击重试后仍被拦截，文案切换为「浏览器验证未能恢复 AirSnip 的翻译请求…」，
     由 `google_verify::LAST_RETRY_FAILED` 记录；不自动重试、不轮询、不后台反复打开浏览器。
   - 关闭「检测到验证时显示提示」后回落为原有 `HTTP 302` 错误流程；关闭「人工验证恢复」后
     不再提供打开浏览器按钮（仍可手动重试 / 切换服务）。
3. **打开浏览器**：只在用户显式点击时调用 `app::open::url_checked`
   （`ShellExecuteW`，系统默认浏览器）；打开前再次校验地址必须是 Google `/sorry`，否则用固定
   入口 `https://www.google.com/sorry/index`；通过 toast 告知成功 / 失败（失败时提示手动访问）。
   不创建常驻进程、不引入 WebView2、不阻塞 UI 线程。
4. **设置开关**（`TranslationSettings`，四语标签，`serde(default)` 兼容旧配置）：
   - `google_verify_hint`（默认 `true`）：「检测到 Google 验证时显示提示」；
   - `google_verify_recovery`（默认 `true`）：「人工验证恢复（实验性）」。
   仅在 Google GTX 服务下显示这两行；两个开关互不依赖，可分别关闭。
5. **脱敏诊断日志**：`[GoogleTranslate] status=… / error=VerificationRequired /
   browser_opened=… / retry=user_initiated / retry_result=success|failure` 写入
   `%TEMP%\airsnip\airsnip-google-translate.log`（512 KB 上限，测试中不写）。
   不记录源文本、译文、Cookie、凭据、验证码内容、验证 URL 参数或 API Key。
6. **范围限制**：不修改 Google 端点与既有 HTTP 逻辑；不改动其它翻译服务；不绕过 TLS；
   不读取浏览器私有数据；不提供验证码识别 / 自动提交。WebView2 内置验证页留作后续可选阶段
   （需复用单实例、不得抢占已有任务），本期不实现。

## 回退

- 用户侧：设置 → 翻译 → 关闭「人工验证恢复（实验性）」或「检测到验证时显示提示」，
  立即恢复 v1.3.2 的错误展示与行为，无需重启。
- 代码侧：删除 `translate/google_verify.rs`、`translate/winhttp_location.rs`、
  `ocr/result_trans_card.rs` 中的 `Verify` 分支、两个设置字段与对应 i18n 键即可完全还原；
  HTTP 边界、错误类型与 WinHTTP 改动均为局部新增分支。

## 回退记录（v1.3.4）

实机验证结果：在浏览器完成 Google `/sorry` 验证后，AirSnip 再次请求仍被 Google 拦截——
浏览器侧通过验证不复用程序会话，本机制只多出提示文案与两个实验开关，没有实际恢复效果。
v1.3.4 已完整撤回本节决策中的 1～5 项（识别、验证态 UI、两个开关、诊断日志、TLS 错误分类），
行为回到 v1.3.2；本文保留作为历史记录，避免后人重复同样的方案。WebView2 方案亦未采用。
