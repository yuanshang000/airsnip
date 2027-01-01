# AirSnip 原生 vivo ASR 语音引擎替换开发报告

- 日期：2027-01-01
- 分支：`master`（工作区改动，未提交）
- 架构决策：ADR 0080（取代 ADR 0072 的 WebView2 / Web Speech 技术栈，保留其交互决策）
- 规格依据：《AirSnip 原生 vivo ASR 语音引擎替换开发说明书》

## 1. 结论

语音识别已从「WebView2 + Web Speech API + Google」迁移为**纯 Rust 原生实现**：

```text
cpal(WASAPI) 采集 → 单声道/16kHz/s16le 分块 → tungstenite + Schannel WebSocket → vivo 在线 ASR
```

- 现有语音输入 / 语音翻译交互、热键、状态窗、结果窗、`SendInput` 提交、隐私确认、`[speech]` 配置**全部保留**。
- 已移除 `webview2-com` 依赖、`src/speech/{webview,ipc,process,resources}.rs`、`src/resources/speech/` 与 `host/flow/recovery.rs`。
- 真实 vivo 服务连接、签名样本、真实麦克风采集与真实识别均已实测通过（见 §3、§4）。
- 空闲不再常驻浏览器、音频设备、WebSocket 或轮询定时器（实测见 `docs/reports/speech-vivo-memory-report.md`）。

## 2. 实现结构

| 文件 | 职责 |
| --- | --- |
| `src/speech/asr/signing.rs` | 端点与常量、匿名 `user_id`、16 位 nonce、毫秒时间戳、MD5 签名、URL 构造；Android 兼容设备参数集中于此 |
| `src/speech/asr/protocol.rs` | `started` 请求 JSON、服务端 `started` / `result` / `error` 解析、`data.is_last` 判定 |
| `src/speech/asr/connection.rs` | 带超时的 TCP 建连 + Schannel TLS + WebSocket 升级；30ms 读超时轮询；错误映射剥离 URL |
| `src/speech/asr/vivo.rs` | 会话客户端：`started` → BINARY 音频 → `--end--` → 最终结果 → `--close--` |
| `src/speech/asr/error.rs` | `AsrError { code, detail }`，保留服务端错误码，描述截断 |
| `src/speech/audio/capture.rs` | cpal 默认/指定输入设备；回调内混单声道 → 重采样 → 量化 → 分块 → 有界队列；`finish()` 释放设备并返回尾部 |
| `src/speech/audio/resample.rs` | 流式线性插值重采样到 16 kHz |
| `src/speech/audio/format.rs` | 目标格式常量、s16 量化、1280 字节分块与尾部保留 |
| `src/speech/session/mod.rs` | `SessionData`：中间结果**替换**预览、最终结果只记录一次、文本上限 10000 字符 |
| `src/speech/session/worker.rs` | 每轮 `airsnip-asr-{id}` 工作线程；有界事件通道 + `WM_SPEECH_EVENT` 唤醒宿主；原子取消 |
| `src/speech/state.rs` | 八态状态机 `Disabled/Initializing/Ready/Connecting/Listening/Stopping/Finalizing/Failed` 与递增会话号 |
| `src/speech/host/{mod,lifecycle}.rs` | 宿主线程常驻空壳：隐藏宿主窗口、状态窗/结果窗、一次性截止定时器、事件消费、退出回收 |
| `src/speech/host/flow.rs`、`flow/{ui,translate}.rs` | 热键分发、状态推进、错误分流、最终提交与语音翻译出口 |
| `src/speech/config.rs` | 保留 `[speech]` 旧字段，新增 `input_device` 与 `[speech.vivo]`，全部容错 |

关键点：

- **不常驻引擎**：`airsnip-speech` 宿主线程只持有窗口与状态机，麦克风与网络只在按住热键期间的工作线程里存在。
- **不阻塞消息循环**：工作线程通过 `sync_channel(64)` 上报事件，投递后 `PostMessage` 唤醒宿主；取消通过 `AtomicU8`，退出时 cancel + drain + join 避免通道满导致死锁。
- **中间结果替换**：`data.text` 是累计文本，预览直接替换（`SessionData::set_interim`），绝不拼接。
- **最终结果只看 `data.is_last`**：`is_finish` 不参与判定。
- **Android 兼容参数**：`model=vivo Y35`、`system_version`、`product`、`android_version`、`net_type` 来自原逆向设备，集中定义在 `signing.rs` 并注释说明「不是 Windows 设备真实信息」；已由真实连接验证可用。

## 3. 协议验证

| 项 | 结果 |
| --- | --- |
| MD5 签名样本 | 说明书样本 `user_id=e97b8…1848` / `system_time=1798770180942` / `nonce=CMsf2DFIsZLvzfJL` → `cf923a7ccdadab1c658d1de7125d9e38`，与单测断言一致 |
| URL 编码 | Query 值 UTF-8 编码，签名使用原始值；URL 不含 `APP_KEY`（单测断言） |
| 建连 | 真实 `wss://aispeech.vivo.com.cn/asr/v2`，Schannel TLS + WebSocket 升级成功（日志 `vivo websocket connected`） |
| `started` | 服务端回 `action=started, code=0`，日志 `vivo started success` |
| 真实识别（WAV 回放） | `cargo test vivo_real_service_recognizes_wav -- --ignored --nocapture`：16 kHz 单声道 s16le WAV（SAPI 合成）分块发送，收到多段 `interim`，`final` 24 字符，测试通过 |
| 真实识别（麦克风） | 应用实跑 4 轮，`speech.log` 记录 `final received chars=2 / 3 / 4`，文本经 `SendInput` / 悬浮窗输出 |

## 4. 音频链路验证

| 项 | 结果 |
| --- | --- |
| 真实默认输入设备 | `cargo test audio_real_input_captures_chunks -- --ignored`：`device=麦克风 (2- Realtek(R) Audio) rate=48000 channels=2 format=f32`，1000ms 采集得到 `chunks=24 bytes=30720 tail=960 dropped=0` |
| 48kHz 立体声 f32 → 16kHz 单声道 | 单测：4800 帧产生 2 个 1280 字节完整块 + 320 样本尾部 |
| 重采样 | 单测：16k 直通、48k→16k、8k→16k 与正弦幅度/过零点 |
| 有界队列 | 单测：队列满后丢弃新块并计数，长度不增长 |
| 尾部保留 | 单测：非整块尾部在停止时必须发送 |
| 设备缺失 | 单测：报 `audio_capture` |

## 5. 状态与超时

- 状态机八态、会话号递增、过期事件丢弃、`Stopping/Finalizing` 重复停止忽略均有单测。
- `Connecting` 阶段再次按热键直接放弃本轮，不再等待 `started`。
- 工作线程自身超时：建连/`started` = `connection_timeout_ms`（默认 15000，钳位 1–60 s）；`--end--` 后等最终结果 = `final_timeout_ms`（默认 8000，钳位 1–30 s）。
- 宿主兜底：一次性 `SetTimer`，仅 Connecting / Stopping / Finalizing 存在；Ready/Listening 空闲无定时唤醒。
- 无自动重连：连接异常结束提示 `service_ended`，由用户再次按热键重试。

## 6. 安全与日志

- 日志只写状态、会话号、字符数、设备摘要、错误码与描述。
- **不记录完整 URL / 签名 / `user_id` / `APP_KEY` / 完整音频 / 完整识别文本**；`map_ws_error` 丢弃可能带 Query 的原始 URL，单测断言 `deadbeef`、`user_id` 不出现在错误描述中。
- `APP_KEY` 仅存在于源码常量与签名计算，不进入界面、配置、错误提示或日志；注释明确其为逆向协议的客户端签名材料，不是安全的服务端密钥。
- 自动更新私钥未触碰、未入库。

## 7. 验证结果

| 命令 | 结果 |
| --- | --- |
| `cargo check` | 通过（无 warning） |
| `cargo fmt --check` | 通过 |
| `cargo test` | 1002 passed / 0 failed / 32 ignored |
| `cargo build --release` | 通过 |
| `pwsh scripts/check-i18n.ps1` | 已迁移范围剩余硬编码 0 |
| `pwsh scripts/gen-third-party.ps1` | 已写入，225 个 crate |
| `cargo deny check licenses bans sources` | bans ok / licenses ok / sources ok |

`cargo deny check` 的 advisory 库需联网抓取 RustSec 数据库，本机网络拒绝连接（`fatal: unable to access 'https://github.com/RustSec/advisory-db/'`），该项未完成，需联网环境补跑。

## 8. 已知事项与待人工确认

1. **服务端 VAD 自动收尾**：实测中有一轮用户在未再次按热键时服务端即返回最终结果（`end_vad_time=2000`），此时按 `stopped=false` 正常提交；随后用户再按热键开启的是新会话。行为符合「不自动重连、最终结果只提交一次」，但与「必须再按一次停止」的直觉略有差异，属服务端静音判停。
2. **句柄数增长**：启用与禁用两种模式下，启动后约 20 s 句柄数均从约 203 增至约 257，语音关闭时同样发生，与本次语音改动无关（来自划词翻译/托盘等既有模块），未在本次改动范围内处理。
3. **多屏混合 DPI**：本机无多屏环境，未覆盖（与项目既有待办一致）。
4. **真实 vivo 服务可用性**：协议与端点来自逆向，若服务端调整参数或风控，需重新验证；兼容参数已在 `signing.rs` 集中，便于替换。
5. 运行期生成的 `config.toml` 中 `[speech]` 只写入旧字段（`enabled`/`consent`/…），`input_device` 与 `[speech.vivo]` 在用户未改动时按默认值工作，`user_id` 在首次启用时生成并持久化。
