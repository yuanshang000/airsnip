# ADR 0080：原生语音引擎——WASAPI 采集 + vivo 在线 ASR WebSocket

- 状态：已接受（取代 ADR 0072 的技术栈）
- 日期：2027-01-01
- 关联：ADR 0072（切换式语音输入交互、热键、结果窗与文本提交）、ADR 0069（外部组件与在线翻译边界）

## 背景

ADR 0072 采用常驻 WebView2 + Web Speech API（`webkitSpeechRecognition`）实现语音输入。验证可用，但存在：

- 常驻 WebView2 进程组带来约 50–55 MB 私有工作集会驻留内存，与「常驻 ≈0 开销」目标冲突；
- 依赖系统 WebView2 Runtime，且无法控制识别协议细节（中间结果/最终结果判定、错误码、超时）。

本次将识别引擎替换为纯 Rust 原生实现：Windows WASAPI 采集（`cpal`）+ Rust 同步 WebSocket（`tungstenite` + `native-tls`/Schannel）+ vivo 在线 ASR 协议；保留原有热键、状态窗、结果窗、隐私确认、翻译与 `SendInput` 提交行为。

## 决策

1. **不常驻引擎**：`airsnip-speech` 宿主线程只保留隐藏 16×16 宿主窗口、低级键盘钩子与轻量状态机，不创建浏览器、音频设备、网络连接或定时器轮询；禁用时完全不启动。
2. **每轮识别一个工作线程**：按一下热键后创建 `airsnip-asr-{session}` 线程，独立完成
   `TCP 建连 → TLS(Schannel) 握手 → WebSocket 升级 → TEXT started → 等待 started 确认 → 打开麦克风 → 采集/分块发送 BINARY → --end-- → 等待 data.is_last → --close--/释放`。
   工作线程通过有界 `sync_channel(64)` 事件队列回报宿主，投递后 `PostMessage` 唤醒宿主消息循环；宿主不阻塞。
   取消命令通过 `AtomicU8` 传递，`Drop` / 退出时取消并 join，不遗留线程、进程或麦克风。
3. **vivo 协议参数集中管理**：
   - 端点 `wss://aispeech.vivo.com.cn/asr/v2`，`APP_ID=szz531vgefek1q39`，`APP_KEY=zr9pz4ozxgagls7ngj362634jbnxhxtg`，
     `package=com.vivo.ai.ime`，`sdk_version=5.0.5.9`，`client_version=2.6.0.2302210`；
   - 签名为五个字段（`appid`、`nonce_str`、`package`、`system_time`、`user_id`）按字段名升序拼接，末尾追加
     `key=<APP_KEY>`，MD5 小写十六进制；签名为原始值计算，URL Query 编码只在最终 URL 上进行，且不包含 `APP_KEY`；
   - `model` / `system_version` / `product` / `android_version` / `net_type` 是逆向兼容参数（来自原 Android 设备），
     集中定义在 `src/speech/asr/signing.rs`，**不代表 Windows 设备真实信息**；已在真实服务连接中验证可用；
   - 每次会话生成新的 16 位随机 nonce、毫秒时间戳与 9 位 request_id；匿名 `user_id` 为 32 位十六进制随机值，
     首次启用时生成并保存在 `[speech.vivo] user_id`，不含真实设备标识；
   - `APP_KEY` 是逆向协议的客户端签名材料，并非真正安全的服务端密钥，不写入日志、错误信息或界面。
4. **音频链路**：`cpal` 打开系统默认输入设备或配置的 `[speech] input_device`（名称或设备 ID）；
   采样格式按 `I8/I16/I32/I64/U8/U16/U32/U64/F32/F64` 适配，多声道取平均转为单声道，流式线性插值重采样到
   16 kHz，量化为 s16le 小端，按 40 ms（1280 字节）切块；停止时保留并发送不足 1280 字节的尾部。
   回调到工作线程之间使用有界 `sync_channel(64)`（约 80 KB / 2.56 s），队列满时丢弃新块并计数，绝不无限缓存。
   停止、出错、超时、休眠唤醒或退出都会释放 `Stream`（日志 `audio device released`）。
5. **协议事件语义**：
   - 中间结果 `result`（`data.is_last != true`）的 `data.text` 是累计文本，预览直接**替换**，绝不拼接；
   - 只有 `data.is_last == true` 才视为最终结果，`is_finish` 不参与判定；
   - 已知 `action=started/result/error`，未知事件、空中间结果忽略；服务端 `code` 非 0 或 `action=error` 保留原始错误码，
     映射为 `vivo_<code>` 提示；连接关闭/异常不无限重连，由用户再次按热键重试。
6. **状态机**：`Disabled → Initializing → Ready → Connecting → Listening → Stopping → Finalizing → Ready`，初始化失败为 `Failed`。
   会话号递增，所有工作线程事件按会话号过滤，过期事件丢弃；进入 `Stopping/Finalizing` 后重复停止安全忽略；
   `Connecting` 阶段用户再次按热键直接放弃连接，不等待 started。
7. **超时与兜底**：
   - 建连/started 确认：`[speech.vivo] connection_timeout_ms`（默认 15000，钳位 1–60 s）；
   - `--end--` 后等待最终结果：`final_timeout_ms`（默认 8000，钳位 1–30 s）；
   - 工作线程自身超时之外，宿主用一次性 `SetTimer` 兜底（Connecting=连接超时+3 s，Stopping=max(连接,最终)+3 s，
     Finalizing=最终+2 s），只在等待阶段存在；Ready/Listening 空闲无定时唤醒。
8. **隐私与日志**：
   - 隐私说明改为「vivo 在线语音识别服务」，仍要求首次启用确认；
   - 日志只记录状态、会话号、字符数、设备摘要与错误码/描述；**不记录完整 URL、签名、user_id、APP_KEY、
     完整音频内容或完整识别文本**；错误映射剥离 URL，日志/错误提示不可能包含签名或 APP_KEY；
   - 语音翻译仍只在用户主动触发翻译热键时，把最终识别文本发送到当前配置的在线翻译服务。
9. **配置兼容**：保留 `[speech]` 原有字段（`enabled`、`consent`、`mode`、`language`、`auto_submit`、`preview`、
   `floating_window`、`translate_target`）；新增 `input_device` 与 `[speech.vivo]`（`punctuation`、`chinese2digital`、
   `connection_timeout_ms`、`final_timeout_ms`、`user_id`），全部有默认值与容错，旧配置无需迁移。
10. **依赖变更**：移除 `webview2-com`；新增 `cpal 0.18.2`（Apache-2.0，WASAPI 采集）、`tungstenite 0.30.0`
    （MIT/Apache-2.0，WebSocket）、`native-tls 0.2.18`（MIT/Apache-2.0，Windows 走 Schannel）、`md-5 0.10.6`
    （Apache-2.0/MIT）、`getrandom 0.4.4`（MIT/Apache-2.0）、`url 2.5.9`（MIT/Apache-2.0）。
    均为宽松许可证，与 GPL-3.0-only 兼容。已重新生成 `THIRD-PARTY.md`。

## 后果

- 语音模块不再依赖 WebView2 Runtime，不产生 `msedgewebview2` 子进程，也不写入本地桥接页面资源。
- 识别只在按一下热键期间占用麦克风与网络；空闲时无音频采集、无 WebSocket、无轮询定时器。
- 真实 vivo 服务连接、签名样本和 16 kHz PCM 链路均已实测通过（见 `docs/reports/speech-vivo-migration-report.md`）。
- 原 ADR 0072 中关于切换式热键、纯修饰键低级钩子、状态窗/结果窗、`SendInput`、剪贴板回退、语音翻译出口的交互决策继续有效；WebView2 相关章节由本 ADR 取代。
