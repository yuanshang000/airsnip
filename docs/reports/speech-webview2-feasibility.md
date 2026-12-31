# AirSnip 语音输入 Phase 0 可行性验证报告（WebView2 + Web Speech API）

- 日期：2026-12-30 ～ 2026-12-31
- 阶段：Phase 0 — 仅技术可行性验证，**未开发正式语音输入功能，未修改 AirSnip 主程序**
- 验证工具：`tools/speech-feasibility/`（独立 crate，自带 `[workspace]`，不参与主程序构建；按要求仅本地留存，不提交仓库）
- 原始日志与截图：`tools/speech-feasibility/logs/`（JSONL 原始记录 + 汇总 + 截图；仅本地留存，不提交仓库）
- 结论：**A 可行**（带强制约束条件，详见第 14 节；约束不满足时应降级为 B）

> 说明：本报告所有数字均来自本机实际运行日志，未用理论推测替代。为满足“不改主程序”约束，验证宿主是独立的最小 Win32 + WebView2 程序；下文“宿主自身”指该验证程序主进程，“AirSnip 主进程”指临时启动的 `target/release/airsnip.exe`。

---

## 1. 测试环境

| 项目 | 实测值 |
| --- | --- |
| 操作系统 | Microsoft Windows 10 家庭中文版 10.0.19042，64 位（注：低于项目目标 Windows 11，需在 Win11 复测） |
| 架构 | x64 |
| CPU | 8 核 16 逻辑处理器；WMI/注册表型号字段在本机均返回 `Not Available` |
| 物理内存 | 15.78 GB |
| Rust | rustc 1.92.0 (ded5c06cf 2025-12-08) / cargo 1.92.0 |
| WebView2 Runtime | **135.0.3179.85**（固定版本目录 `C:\Program Files (x86)\Microsoft\EdgeWebView\Application\135.0.3179.85`） |
| WebView2 SDK | `webview2-com 0.39.1` + `webview2-com-sys 0.39.1`（静态 `WebView2LoaderStatic.lib`） |
| 其他依赖 | `windows 0.62.2`、`windows-core 0.62.2`、`serde`、`serde_json` |
| 独立用户数据目录 | `%TEMP%\airsnip-speech-feasibility\wv2-profile`（可用 `--data-dir` 覆盖；`--fresh-profile` 每次清空） |
| 默认麦克风 | `默认值 - 麦克风 (2- Realtek(R) Audio)`；48000 Hz；`channelCount` 实际为 2（即使请求 1） |
| 网络环境 | 在线；系统代理开启（本地代理）；`net_probe_result` 访问外网成功（~60 ms） |
| 音频输入源（测试用） | Windows SAPI `System.Speech.Synthesis.SpeechSynthesizer`，中文语音 Microsoft Huihui Desktop (zh-CN)，通过默认扬声器外放、再由默认麦克风采集（真实声学回环，不是伪造 API 返回值） |
| 独立 Edge 浏览器（仅 T09 网页输入框目标） | 148.0.3967.96（语音识别不启动 Edge 浏览器） |
| 基线中其他应用的 msedgewebview2.exe | 13 个（不属于本测试；日志记入 `baseline_wv_pids`，资源释放统计按本宿主 `GetProcessInfos` 追踪的 PID，不混入） |

**总体方法**：`tools/speech-feasibility` 创建原生宿主窗口 → 通过 `CreateCoreWebView2EnvironmentWithOptions` 创建独立 WebView2 环境 → 用 `SetVirtualHostNameToFolderMapping("speech.test", web, ALLOW)` 把本地测试页映射为 `https://speech.test/index.html`（安全上下文）→ JS 与 Rust 通过 `window.chrome.webview.postMessage` / `PostWebMessageAsJson` 双向通信。测试页 `tools/speech-feasibility/web/index.html` + `app.js` 负责能力探测、麦克风电平、`SpeechRecognition`、`getUserMedia`、IPC 用例；Rust 负责权限策略、IPC 独立校验、文本输入、内存/CPU 采样与 JSONL 日志。

常用命令：

```powershell
cd tools/speech-feasibility
cargo build
.\target\debug\speech-feasibility.exe --mode=probe --fresh-profile --log=logs/probe.log
.\target\debug\speech-feasibility.exe --mode=speech --cycles=2 --mic=host-allow --log=logs/speech-2cycle.log
.\target\debug\speech-feasibility.exe --mode=mic --mic=host-allow --log=logs/mic-try2.log
.\target\debug\speech-feasibility.exe --mode=lifecycle --cycles=2 --mic=host-allow --log=logs/lifecycle.log
.\target\debug\speech-feasibility.exe --mode=type --type-with-webview --log=logs/type-try1.log
```

---

## 2. API 兼容性（T01）

**步骤**：`probe --fresh-profile`，页面加载后上报全部能力字段（日志 `logs/probe.log`、`logs/probe-hidden.log`）。

| 能力 | 实测结果 |
| --- | --- |
| `window.SpeechRecognition` | **`undefined`**（`'SpeechRecognition' in window === false`） |
| `window.webkitSpeechRecognition` | **`function`**（`'webkitSpeechRecognition' in window === true`） |
| `window.webkitSpeechGrammarList` / `webkitSpeechGrammar` | `function` / `function` |
| `window.speechSynthesis` | `object` |
| `SpeechRecognition \|\| webkitSpeechRecognition` | 可解析，实际识别可工作（见第 4 节） |
| `isSecureContext` / `origin` | `true` / `https://speech.test`（虚拟主机映射） |
| `chrome.webview` | `true` |
| `navigator.mediaDevices` / `mediaRecorder` / `AudioContext` | `true` / `function` / `function` |
| `permissions` API | `true`；`microphone` 在 `prompt` 策略下返回 `prompt` |
| UA | `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/135.0.0.0 Safari/537.36 Edg/135.0.0.0` |
| 可见/隐藏时 `document.visibilityState` | `visible` / `hidden` |

**结论**：**T01 通过（仅带前缀 API）**。WebView2 Runtime 135 不支持无前缀 `SpeechRecognition` 构造函数，但支持并可使用 `webkitSpeechRecognition`。正式代码必须做 `window.SpeechRecognition || window.webkitSpeechRecognition` 探测，并在两者都不存在时进入“不支持”分支（测试页已实现 `api_missing` 上报路径）。

---

## 3. 麦克风权限（T02）

**步骤**：`--mode=mic` 的宿主策略三选一（`host-allow` / `prompt` / `host-deny`），通过 `PermissionRequested` 事件决定；页面用 `getUserMedia({audio:{channelCount:1,echoCancellation:false,noiseSuppression:false,autoGainControl:false},video:false})` 申请，失败时回退 `{audio:true}`；随后执行 显示 → 隐藏 → 恢复 → 最小化 → 恢复 → 停止，并记录 AudioContext `AnalyserNode` 的 RMS/Peak、track 状态、`document.hidden`。日志：`mic-try1.log`、`mic-try2.log`、`mic-controller.log`、`mic-deny.log`、`mic-prompt.log`、`mic-prompt2.log`、`prompt-screenshot*.png`。

**实测结果**：

1. **host-allow（宿主在 `PermissionRequested` 中 `SetState(ALLOW)`）**
   - `PermissionRequested` 在页面请求麦克风时触发（`kind=microphone`，`uri=https://speech.test/`），宿主允许后 `getUserMedia` 成功。
   - 已初始化过的 profile：`permission_requested` 在 ts 708 ms，`mic_started` 在 ts 869 ms（**约 0.16 s** 完成）；`lifecycle` 中从宿主发 `mic_start` 到 `mic_started` 为 **488～559 ms**。
   - 实际轨道设置：`label=默认值 - 麦克风 (2- Realtek(R) Audio)`、`sampleRate=48000`、`channelCount=2`（请求为 1，未强约束）、`echoCancellation=false`、`noiseSuppression=false`、`autoGainControl=false`、`latency=0.01`、`readyState=live`。
   - 电平采样 20 次，各阶段 RMS 稳定在 0.003～0.0045（本底噪声级别，未触发明显电平跃升；TTS 外放时 RMS/Peak 见第 4 节与第 13 节）。
   - **失败记录**：`mic-try1.log`（新 profile 首次申请）在 6 s 等待内未收到 `mic_started`，记录 `start_timeout`、`mic_started=false`；同一 profile 立即重跑 `mic-try2.log` 在 0.5 s 内成功。后续把超时放宽到 20 s；在 `prompt` 新 profile 的 `mic-prompt2.log` 中，从 `permission_requested`(686 ms) 到 `mic_started`(19786 ms) 耗时约 **19.1 s**，接近 20 s 上限。

2. **host-deny（宿主 `SetState(DENY)`）**
   - `PermissionRequested` 决定 `deny` 后，页面收到 `getUserMedia` 拒绝：`NotAllowedError: Permission denied`（`mic-deny.log`，ts 655→657 ms）；`mic_summary.mic_error=true`、`mic_started=false`、采样 0。宿主可完全控制拒绝行为。

3. **prompt（默认策略，宿主不调用 `SetState`，新 profile）**
   - 页面窗口内出现 WebView2 权限提示条：“**speech.test 想要使用麦克风 [阻止] [允许]**”（截图 `logs/prompt-screenshot2.png`；`prompt-screenshot.png` 为另一次截图）。
   - 两次新 profile 实测：`mic-prompt.log` 中 `permission_requested`(686 ms) → `mic_started`(2844 ms) 约 2.2 s；`mic-prompt2.log` 中约 19.1 s（提示条在 2 s 截图时仍可见，约 17 s 后才继续）。**默认 prompt 的完成时机不稳定**，且提示条挂在 WebView2 窗口内：窗口被隐藏/最小化/控制器不可见时用户看不到提示，申请可能长时间挂起或失败。
   - `mic-prompt*.log` 与截图保留为“默认策略”行为记录。

4. **隐藏 / 最小化期间的采集**
   - 窗口 `ShowWindow(SW_HIDE)`（`mic-try2.log` 的 `hidden` 阶段）：track 全程 `live`，`track_ended_events=0`，电平持续采样；`document.hidden` 仍为 `false`（本机 WebView2 135 实测未把宿主隐藏反映到 Page Visibility）。
   - 最小化（`minimized` 阶段）：track `live`，采样持续，`document.hidden` 仍为 `false`。
   - **控制器隐藏** `ICoreWebView2Controller::SetIsVisible(false)`（`mic-controller.log` 的 `hidden` 阶段）：`document.hidden=true`，`visibilitychange` 触发，页面定时器被节流（2 s 内只采到 1 个 `mic_level` 样本）；但 **track 仍为 `live`，麦克风没有被挂起**。
   - 停止：`track.stop()` + `AudioContext.close()` 后，`tracksBefore.readyState=live` → `tracksAfterTrackStop`/`tracksAfterContextClose` 均为 `ended`，`audioState=closed`（`mic-try2.log` 的 `mic_stopped`，ts 10902）。未发现停止后继续采集或 track 自动结束（`track_ended_events=0`）。

**结论**：**T02 通过**，但生产实现必须：显式处理 `PermissionRequested`，使用自建授权弹窗/录制指示，而不是依赖 WebView2 默认窗口内提示条；授权/启动麦克风必须由用户显式触发，停止时 `track.stop()` 并关闭音频上下文；对首次麦克风初始化预留 ≥20 s 的超时与进度反馈。

---

## 4. 中文识别效果（T03）

**步骤**：`--mode=speech --cycles=1 --listen-secs=20 --mic=host-allow` 启动后，用 `scripts/say.ps1` 播放中文 TTS（Base64 传 UTF-8 文本，避免 Windows PowerShell 5.1 编码损坏），日志记录 `SpeechRecognition` 的全部事件与逐条 transcript。参数固定为 `lang="zh-CN"`、`continuous=true`、`interimResults=true`、`maxAlternatives=1`。

**实测记录**：

`logs/speech-tts1.log`（清晰、间隔播放；“你好，这是一段语音识别测试。”逐字回放）：

| 类型 | 时间（自构造） | 内容 |
| --- | --- | --- |
| interim（节选） | ~7.1 s 起 | `你好` → `你好这是` → `你好这是一万` → `你好这是一段语音` → `你好这是一段语音识别` → `你好这是一段语音识别测试` |
| final #0 | 9.08 s | **`你好，这是一段语音识别测试。`**（与 TTS 原文逐字一致，服务自动补逗号、句号） |
| final #1 | 11.51 s | `今天天气很好。` |
| final #2 | 15.19 s | `设置。`（连续识别按段切分，可能只保留句尾/片段） |
| final #3 | 19.41 s | `这是第二句测试。` |

该轮统计：interim 14 条、final 4 条、errors `[]`。中文可稳定识别，标点由服务生成。

`logs/speech-2cycle.log`（两轮启停；TTS 与背景声音重叠，记录真实波动）：

- 第 1 轮 finals：`你好，这是一万元。`（“一段语音”→误识为“一万元”）、`天气很好。`（漏“今天”）、`打开。`（漏“设置”）；interim 含 `你好这是一万` 等。
- 第 2 轮 finals：`执掌无尽海域的无冕之王。找出来到这个世界的时候。`、`好。`——该轮麦克风拾取到了环境中与测试句无关的语音/背景声（真实麦克风连续采集所致，非模拟数据）；同时验证了第二轮 `speech_start`/`speech_stop` 仍正常触发并有 `session=2` 的 final 输出。
- 两轮 `speech_cycle_end` 均通过 `end_event` 结束，`stop_timeouts=0`，无误识别 API 错误。

`logs/speech-online-net.log`、`speech-hide-window.log`、`speech-minimize.log`、`speech-controller-hide.log`、`speech-hidden-host-wv-visible.log` 中也均获得真实中文 final（多为片段，例如 `你好。`、`测试。`、`天气很好。`、`打开。`），全部带中文标点。

**限制与如实说明**：

- 本机没有人工说中文的条件，输入源为 **TTS 经扬声器→麦克风声学回环**，不是模拟 API 返回值，但也不是真人/噪声环境评测；未计算 WER，不能据此给出准确率数字。
- `confidence` 在所有 final 中均为 **0**（Chromium Web Speech 常见行为），不能用于置信度阈值。
- 同一 TTS 句在不同轮次出现“一段语音→一万元”“今天/原本”等漏词/误识，识别质量受 TTS 语速、分段、环境音与网络影响；正式产品需要真人中文、噪声与网络波动验收。

**结论**：**T03 功能通过**——WebView2 `webkitSpeechRecognition` 确实能进行中文语音识别并返回带标点中文；**准确率未量化，需 Phase 1 真人测试**。

---

## 5. 实时识别与最终识别（T04）

**步骤**：同第 4 节；页面注册 `onstart`/`onaudiostart`/`onsoundstart`/`onspeechstart`/`onspeechend`/`onsoundend`/`onaudioend`/`onresult`/`onnomatch`/`onerror`/`onend`，逐条上报；`onresult` 同时上报原始 `resultIndex`、`results[].isFinal`、transcript、confidence，并转发约定格式的 `speech_result` 给 Rust。Rust 日志中两类事件分开：`speech_result_parsed`（仅测试模式统计原始 results，区分 is_final）与 `ipc_validation`（校验后仅在 final 输出 `emit`）。

**实测事件序列与延迟**（`speech-tts1.log`；以 `constructed` 为 0）：

| 事件 | 相对构造时间 | 说明 |
| --- | --- | --- |
| `constructed` | 0 ms | 创建 `webkitSpeechRecognition`，设置 lang/continuous/interimResults/maxAlternatives |
| `start` | **2068 ms** | 调用 `r.start()` 到 `onstart`（首次冷启动约 2 s） |
| `audiostart` | 2248 ms | 麦克风音频开始 |
| `soundstart` / `speechstart` | 4448 ms | 检测到说话 |
| 首个 `result`（interim） | 7090 ms | `isFinal=false` |
| 最终 `result` #0 | 9080 ms | `isFinal=true`，`resultIndex=0` |
| `speechend`/`soundend`/`audioend` | — | 停止说话/流结束 |
| `end` | 约 21.1 s（发出 stop 后） | 结束 |

其它观测：

- `speech-2cycle.log` 第 1 轮 `start` 2171 ms、`audiostart` 2345 ms、首 `result` 7494 ms、`end` 14696 ms；第 2 轮在 `speech_start` 后重新构造并正常启动/结束；两轮分别 interim 15 / final 5（合计），`stop_timeouts=0`。
- **热启动**：`lifecycle.log` 中已先启动 `getUserMedia`（麦克风权限已授予、音频服务已预热）时，`speech_start` 到 `SpeechRecognition.onstart` 仅 **12～18 ms**（两次创建轮次分别 13 ms、12 ms）。说明首次 ~2 s 延迟主要来自 SpeechRecognition 服务冷启动/授权链路。
- `onerror`：离线场景收到 `error=network`（见第 12 节）；正常在线未出现错误；`onnomatch` 在片段未匹配时出现；`onend` 总会触发。`resultIndex` 随 final 段递增（0,1,2,3…），`continuous=true` 下单次会话会连续产出多段 final（`resultIndex` 递增），页面按 `i` 与 `res.isFinal` 分别上报。
- 临时结果与最终结果**严格区分**：JS 发送 `is_final=false/true` 与 `result_index`；Rust 只有在 `is_final=true` 且通过校验后才 `action=emit` 写入 `emitted_finals`，interim 只计入 `interim_seen`、不进入最终结果列表。

**结论**：**T04 通过**。能够接收实时 interim 结果与 final 结果；事件、`resultIndex`、`isFinal`、`onerror`/`onend` 均按预期工作；正常停止后 `end` 在数百毫秒到约 2 s 内到达（3 s 超时保护未触发）。

---

## 6. 隐藏窗口测试（T06）

**步骤与结果**（`--mode=speech`，TTS 在识别期间播放；`--window=hidden` 控制宿主窗口创建时是否显示，`--wv-visible=false` 控制 WebView2 控制器是否可见，`--hide-after-ms`/`--minimize-after-ms` 在开始后 5 s 隐藏或最小化）：

| 配置 | 日志 | 结果 |
| --- | --- | --- |
| 宿主窗口**启动即隐藏**，但控制器可见（`--window=hidden`，`wv_visible=true`） | `speech-hidden-host-wv-visible.log` | **成功**：`start` 2062 ms、finals 7586/13429/16123 ms（`您好。`/`好。`/`打开。`）；`document` 初始 `hidden` 但仍能识别 |
| 宿主窗口隐藏 **且控制器启动即不可见**（`--window=hidden --wv-visible=false`） | `speech-hidden-start.log` | **失败**：`constructed` 于 322 ms，`PermissionRequested` 于 418 ms 被宿主 allow，但 14 s 内**从未触发 `start`/`audiostart`/`result`**；14.3 s 发 stop 后仅触发 `end`；`final_results=0`、`interim_results=0`、`errors=[]`（无错误事件，属于静默不启动） |
| 可见启动 → 5 s 时 `ShowWindow(SW_HIDE)` 隐藏宿主窗口 | `speech-hide-window.log` | **成功**：隐藏发生于 ts 5357 ms（after_ms=5000，`window_visible=false`）；之后 finals 8535/9596/12267/13508 ms 持续到达；track 保持 `live` |
| 可见启动 → 5 s 时最小化 | `speech-minimize.log` | **成功**：最小化于 ts 5374 ms（after_ms=5027）；之后 finals 8998/13339/16023 ms 到达 |
| 可见启动 → 5 s 时隐藏控制器（`--hide-method=controller`） | `speech-controller-hide.log` | **成功**：`SetIsVisible(false)` 于 ts 5362 ms；`document.hidden=true`、定时器节流；finals 10626/11871/13569/16061 ms 仍到达 |
| 隐藏宿主下的 probe 页面与 IPC | `probe-hidden.log` | **成功**：`documentVisibilityState=hidden`，页面 ready、18 项 IPC 测试通过（accepted 6 / rejected 10 / duplicate 1 / stale 1）；`probe_exit` 正常关闭 |

补充：一次 `probe-hidden --fresh-profile` 的 `create_ms` 为 5780 ms（同配置早先 `probe-hidden-early.log` 为 226 ms、普通可见 `probe.log` 为 273 ms），属于创建耗时抖动，保留记录。

**结论**：**T06 有条件通过**。不需要显示完整 Chrome/Edge 浏览器窗口；但有一个硬约束：**WebView2 控制器不能在启动时处于不可见状态（`SetIsVisible(false)` / 隐藏创建）后开始识别**，否则 `SpeechRecognition` 静默不启动且不报错。可行做法是：创建宿主窗口（可隐藏/屏外）时保持控制器可见，开始识别后隐藏整个宿主窗口、最小化或隐藏控制器都不影响进行中的识别；生产代码需要自己实现“`start`/`audiostart` 超时”检测，不能只等 `onerror`。

---

## 7. Rust 通信测试（T05）

**步骤**：`--mode=probe --fresh-profile`（`logs/probe.log`）。页面通过 `window.chrome.webview.postMessage(JSON)` 发送消息，Rust `WebMessageReceived` 读取 `WebMessageAsJson` 自行 `serde_json` 解析并按白名单校验；约定格式为：

```json
{"type":"speech_result","text":"...","is_final":false,"result_index":0}
```

实际实现额外携带可选 `cycle` 字段用于多轮会话重置，未知字段被忽略（`extra_field_ignored` 用例验证）。Rust 只接受 `type == "speech_result"`，按 `text` 为字符串且长度 1..=10000 字符、`is_final` 为布尔、`result_index` 为非负整数校验；不接受任何命令/类型分发（`exec`/`eval` 均拒绝），没有未经验证的任意命令执行接口。测试消息带 `case` 字段标识用例（同样作为未知字段忽略）。

**18 项 IPC 用例实测结果**（`logs/probe.log` 的 `ipc_validation` 行）：

| 用例 | 输入特征 | 结果 | 动作/原因 |
| --- | --- | --- | --- |
| interim_zh | 中文临时结果 idx=0 | accepted | emit（is_final=false） |
| final_zh | 中文最终结果 idx=0 | accepted | emit（is_final=true） |
| unicode_mixed_final | `你好，世界！Hello 123 —— üñîçødé ✓ 🎤`，idx=1 | accepted | emit（30 字符 Unicode/中文/emoji 原样保留） |
| duplicate_final | 与 final_zh 相同 idx=0 重复 final | accepted（合法消息） | drop_duplicate（`duplicates_ignored=1`） |
| final_index_3 | idx=3 最终结果 | accepted | emit |
| stale_interim_index_2 | idx=2 的迟到 interim（已到 idx=3） | accepted（合法消息） | drop_stale_interim（`stale_or_out_of_order_ignored=1`） |
| interim_after_final | idx=4 interim | accepted | emit |
| unsupported_exec_type | `{"type":"exec","cmd":"calc.exe"}` | rejected | unsupported_type |
| unsupported_eval_type | `{"type":"eval","code":"1+1"}` | rejected | unsupported_type |
| missing_text | 无 text 字段 | rejected | text_missing_or_not_string |
| wrong_text_type | `text:12345` | rejected | text_missing_or_not_string |
| empty_text | `text:""` | rejected | empty_text |
| oversize_text_15000_chars | 15000 字符 | rejected | text_too_long（上限 10000 字符） |
| 原始字符串 `not-json { broken payload` | 非 JSON 对象 | rejected | invalid_json_shape |
| `null` | 非对象 | rejected | invalid_json_shape |
| `[1,2,3]` | 数组 | rejected | invalid_json_shape |
| missing_type | 无 type | rejected | missing_type |
| extra_field_ignored | 合法字段 + extra_field | accepted | emit（idx=9），未知字段忽略 |

汇总（`probe_exit.ipc`）：`accepted=6`（其中 emit 4 + 重复丢弃 1 + 过期丢弃 1）、`rejected=10`、`duplicates_ignored=1`、`stale_or_out_of_order_ignored=1`、`emitted_finals` 4 条（索引 0/1/3/9）、`interim_seen=3`、`max_text_chars=10000`。另外控制消息（`ping`/`ipc_tests`/`speech_start` 等）由页面以 `source:"js"` 标记，Rust 分流到控制事件而非 `speech_result` 校验通道；宿主发送 `ping` 后收到 `host_pong {nonce,seq}`（`logs/probe.log` ts 457 ms），验证双向通信。

**在线语音实测**：`speech-tts1.log` 的 `probe_exit.ipc` 为 `accepted=18`、`rejected=0`、`interim_seen=14`、`emitted_finals` 4 条（索引 0..3，与页面 final 一一对应，中文标点与 Unicode 完整）；`speech-2cycle.log` 为 `accepted=20`、`rejected=0`、两轮 `emitted_finals` 共 5 条（session 1 为索引 0..2，session 2 重新从索引 0 开始，说明多轮重置生效；早期因未按轮次重置 `last_final_index` 导致第 2 轮 final 被误判过期的缺陷已修复，旧日志 `speech-visible.log` 保留为失败记录）。

**结论**：**T05 通过**。合法中文/Unicode/emoji/临时/最终结果均能正确传入 Rust 并按约定日志输出；非法 JSON、未知类型、空/超长/类型错误文本、重复 final、过期/乱序结果均被安全处理；没有开放任意命令执行。

---

## 8. Windows 文本输入测试（T09）

**步骤**：`--mode=type --type-with-webview`（`logs/type-try1.log`）。机制：保存目标窗口/焦点 → 构造包含中文、标点、数字的字符串 → `SendInput` + `KEYEVENTF_UNICODE` 注入（每个 UTF-16 码元 2 个事件）；备选方案写入剪贴板 `CF_UNICODETEXT` 后 `Ctrl+V` 并恢复剪贴板；`AttachThreadInput` + `SetForegroundWindow`/`SetFocus` 做跨进程焦点恢复。**只输入 final 文本，不输入 interim**，本阶段不实现完整语音输入 UI。

**结果**（`logs/type-try1.log`）：

| 目标 | 测试内容 | 期望 | 实际 | 结果 |
| --- | --- | --- | --- | --- |
| 记事本（Win32 Edit） | SendInput Unicode 首次输入 | `你好，世界！这是 AirSnip 语音输入测试。` | 完全一致；48 个事件 = 24 字符 × 2 | **通过** |
| 记事本 | 追加输入不覆盖 | `…测试。 追加第二段：标点、数字 123。` | 完全一致；`overwrote_previous=false`；34 事件 | **通过** |
| 记事本 | 剪贴板 `Ctrl+V` 粘贴追加 | 前两段 + `剪贴板粘贴测试：中文，标点！` | 完全一致；`clipboard_restored=true`；4 事件 | **通过** |
| 记事本（焦点恢复） | 点击焦点在记事本 → 打开 WebView2 窗口（`foreground_pid` 变为宿主自身，`webview_stole_foreground=true`）→ 关闭 → 重新聚焦 → 仅输入一次 final | `语音识别完成：最终文本只写入一次。` | 完全一致；`initial_focused=true`、`restored_focused=true`、`matched=true`、`no_duplicate=true`；34 事件 | **通过** |
| Edge 网页输入框（`typing-target.html`） | SendInput Unicode 输入并通过 `document.title` 回读 | `浏览器输入框：你好，世界！AirSnip 123` | 完全一致；`retried_with_click=false`；48 事件 | **通过** |
| 微信聊天输入框 | 安装检查 | — | `wechat_installed=false`（本机未安装），未测试 | **未验证** |
| Microsoft Word | `scripts/type-word.ps1` 用 COM 打开 Word，由验证工具向 Word 窗口发送 Unicode，COM 回读 `$doc.Content.Text` | `Word 输入测试：你好，世界！AirSnip 123。` | **失败**：Office 未激活，Word 弹出“输入产品密钥”（`NUIDialog`，见 `type-word-v1-fail-activation-dialog.log`、`type-word-v2-fail-activation-dialog.log`）；关闭弹窗后标题为“文档1 - Word (未经授权产品)”，焦点已到 `_WwG` 子窗口（`focus_is_child=true`、`foreground_is_target=true`），工具发出 56 个事件，但文档回读为空（`got=""`、`got_raw_b64="DQ=="`、`matched=false`，`type-word-v3-fail-unfocused.log`、`type-word.log`）。失败原因是本机 Word 未授权激活限制编辑，而不是 SendInput 机制在标准输入控件上的失败 | **环境阻塞，未验证** |

**结论**：**T09 部分通过**。已实测确认最终文字可通过 `SendInput` Unicode 写入 Win32 标准编辑框和 Chromium 网页输入框，追加不覆盖、剪贴板粘贴可恢复、焦点可保存/恢复且不重复写入；微信本机未安装、Word 因未激活无法完成输入验证，需在已授权 Word 与安装微信的测试机上补测。第一版“只写 final”原则在测试中已遵守。

---

## 9. 内存测试（T08 — 内存）

**统计口径**（必须区分）：

- 每个进程调用 Win32 `GetProcessMemoryInfo`（`PROCESS_MEMORY_COUNTERS_EX`）：**Private Bytes = `PrivateUsage`**（进程私有提交字节，不是物理内存增量）；**Working Set = `WorkingSetSize`**（进程工作集，包含共享 DLL/共享页）。
- WebView2 进程清单由官方 `ICoreWebView2Environment8::GetProcessInfos` 获取（kind：browser / renderer / gpu / utility / crashpad 等），按 PID 逐个取数后求和；**不把系统里其他应用的 13 个 msedgewebview2.exe 计入**。
- 明确警告：**所有进程 Working Set 直接相加会重复计算共享页面，不能当作“实际物理内存增量”**；表中同时给出 Private Bytes 与 Working Set 两套值，结论以 Private Bytes 为主、Working Set 仅作参考。
- 采样方式：`--mode=lifecycle --cycles=2`，每阶段结束及活动阶段每 2 s 一次 `mem_snapshot`（日志 `logs/lifecycle.log`，可读汇总 `logs/lifecycle-analysis.txt`）；AirSnip 主进程另用 `scripts/airsnip-idle.ps1` 启动 `target/release/airsnip.exe` 实测 20 次/1 s（`logs/airsnip-idle.jsonl`，同时取 Perf Counter 的 Private Working Set）。

**AirSnip 原有待机（主进程，release 构建，20 次采样）**：

| 指标 | 数值 |
| --- | --- |
| Private Bytes | **3.00～3.04 MB**（采样后段稳定 3,006,464 B） |
| Working Set | **16.13～16.15 MB** |
| Private Working Set（Perf Counter） | **2.36～2.38 MB**（低于 15 MB 目标） |
| CPU | 20/20 次采样 **0.00%**（单核口径） |
| 线程 / 句柄 | 7～8 / 293～297 |

**生命周期 6 个阶段（2 轮创建-销毁；数值为区间，单位 MB；`self`=验证宿主主进程，`wv`=本次 WebView2 全部子进程之和）**：

| 阶段（采样标签） | self Private | self WS | wv Private 合计 | wv WS 合计 | wv 进程数 | 说明 |
| --- | --- | --- | --- | --- | --- | --- |
| 1. 原有待机（baseline_before_wv2 / baseline_end） | 1.76 / 1.76 | 11.45 / 11.72 | 0 | 0 | 0 | 未创建 WebView2；宿主自身无 wv 进程 |
| 2. WebView2 创建后（after_create） | 2.60–3.28 | 16.97–17.96 | 30.5–30.6 | 90.5–90.7 | 1（browser） | controller 创建返回的瞬间，仅 browser 进程 |
| 2b. 页面就绪（after_ready） | 2.62–3.29 | 17.36–17.98 | 127.9–129.7 | 253.3–262.9 | 5（browser+renderer+gpu+2 utility） | 页面 ready（create_ms 238/227；since_create 341/335 ms） |
| 2c. WebView2 空闲 10 s（idle_end） | 3.14–3.29 | 17.66–18.00 | 147.1 | 297.0–298.9 | 5 | 空闲稳定后约 147 MB Private / 297 MB WS |
| 3. 麦克风启动后（after_mic_start） | 3.15–3.29 | 17.71–18.00 | 164.2–164.5 | 356.1–357.8 | 7 | 多出 2 个 audio 相关 utility（+~17 MB Private） |
| 3b. 麦克风运行中（mic_active_end） | 3.16–3.29 | 17.73–18.00 | 170.4–170.6 | 366.2–367.8 | 7 | 5 s 稳定采样 |
| 4. 连续识别开始（after_speech_start） | 3.16–3.29 | 17.75–18.00 | 159.9–160.1 | 334.3–336.1 | 6 | 停止 getUserMedia 后 1 个 audio utility 退出 |
| 4b. 连续识别中（speech_active_end） | 3.20–3.22 | 17.83–17.96 | 163.2–170.9 | 341.9–350.4 | 6 | 10 s 识别期，含 periodic 采样（见附录日志） |
| 5. 停止识别后（after_speech_stop，WebView2 仍存活） | 3.20–3.22 | 17.84–17.96 | 162.8–171.0 | 341.6–349.8 | 6 | **与识别中基本持平**，停止识别本身不释放 WebView2 内存 |
| 6a. 销毁调用后（after_destroy，子进程尚未退出） | 3.20 | 17.85–17.94 | 141.1–143.2 | 283.1–287.4 | 5–6（tracked） | `controller.Close()` 后瞬间仍计入存活子进程 |
| 6b. 完全释放后（after_exit / after_release_end / final） | **3.18** | **17.81** | **0** | **0** | **0** | 两轮后相同，无跨轮累计；相对自身基线 +1.42 MB Private / +6.09 MB WS |

**分进程明细（第 1 轮，单位 MB）**：

| 进程 | 空闲（idle_end）Private / WS | 识别中（speech_active_end）Private / WS |
| --- | --- | --- |
| browser | 33.2 / 103.4 | 37.0 / 113.2 |
| renderer | 25.9 / 57.2 | 27.4 / 64.8 |
| gpu | 68.9 / 84.6 | 78.3 / 94.7 |
| utility (audio 前已有) | 11.1 / 32.3 | 11.2 / 32.8 |
| utility (另一) | 8.1 / 19.5 | 8.1 / 19.5 |
| utility (识别阶段 audio) | —（空闲时不存在） | 8.9 / 25.3 |
| **合计** | **147.1 / 297.0** | **170.9 / 350.4** |

**结论（T08 内存）**：

- **仅当 WebView2 完全销毁后**，语音功能对主进程的待机内存影响很小（验证宿主残留 +~1.4 MB Private / +~6.1 MB WS；WebView2 子进程为 0）；AirSnip 现有空闲 3.0 MB Private / 2.36 MB Private WS，符合 15 MB 目标，按现有证据“释放后待机 ≤20 MB”可达（需在正式集成后复测）。
- **WebView2 存活期间开销很大**：空闲约 147 MB Private（5 个进程），识别期约 163–171 MB Private（6 个进程），Working Set 合计约 300–367 MB（重复计共享页，仅供参考）；如常驻 WebView2，**必然不满足待机 ≤20 MB**。因此必须采用“按需创建、用完销毁”，不要保留 WebView2 常驻。

---

## 10. CPU 测试（T08 — CPU）

**口径**：`GetProcessTimes` 取每个相关进程的 CPU 时间增量，采样间隔约 1 s；报告两种百分比：**占单核百分比**（delta_cpu / dt）和**占全部 16 逻辑处理器百分比**（除以 16）。`combined` = 宿主自身 + WebView2 全部子进程；**TTS 播放用的 PowerShell 进程不属于被测对象，未计入**。活动阶段每秒采样一次 CPU，每 2 s 采样一次内存，两轮重复；日志 `logs/lifecycle.log` 的 `cpu_sample` 行与 `logs/lifecycle-analysis.txt` 汇总。

| 场景（标签） | 1 s 样本数 | WebView2 占单核 avg / max | 合计占全部 16 逻辑 CPU avg / max | 说明 |
| --- | --- | --- | --- | --- |
| AirSnip 原有待机（独立脚本） | 20 | —（无 WebView2） | **0.00% / 0.00%**（AirSnip 单进程占单核 0.00%） | 20 次全 0 |
| 验证宿主基线（baseline，未创建 WebView2） | 3 | 0.00% / 0.00% | 0.032% / 0.097% | 0.097% 来自宿主自身一次 1.55% 单核采样（日志/采样开销），非 wv |
| WebView2 创建后空闲（idle，10 s/轮 ×2） | 18 | **3.07% / 21.43%** | **0.218% / 1.340%** | 空闲并非严格 0%：每轮前段出现 1–2 个 9–21% 单核的突发采样，其余多为 0% |
| 麦克风启动并运行（mic_active，5 s/轮） | 8 | **5.03% / 7.75%** | **0.338% / 0.484%** | 含音频采集 utility 进程 |
| 连续识别进行中（speech_active，10 s/轮，含 TTS 播放期间） | 18 | **4.41% / 21.04%** | **0.297% / 1.315%** | 稳态多在 0–15.7% 单核；TTS 期间有结果回传时出现 ~21% 单核的瞬时采样 |
| 停止识别后、WebView2 仍存活（speech_stopped，3 s/轮） | 5 | 1.75% / 4.67% | 0.130% / 0.357% | 停止识别后 CPU 下降但 WebView2 进程仍在 |
| WebView2 已释放（after_release + final） | 4 + 1 | **0.00% / 0.00%** | 0.024% / 0.095%（after_release），0.000%（final） | 子进程退出后 wv CPU 为 0；宿主自身偶有 1.5% 单核日志/采样开销 |

注：首次 lifecycle 试跑（`logs/lifecycle-v1.log`）在 `Releasing` 阶段以 25 ms 间隔做 Toolhelp32 全量快照，宿主自身出现 12–17% 单核采样；已将 PID 退出轮询降为 250 ms 后重跑，上表为修正后的最终 `logs/lifecycle.log`。

**结论（T08 CPU）**：

- AirSnip 现有待机 CPU 实测 **0.00%**，满足 0% 目标。
- **WebView2 存活但空闲时并非 0%**：平均约 0.22% 全部 CPU（3.07% 单核），存在最高 ~1.34% 全部 CPU（21.4% 单核）的突发采样；若常驻会破坏“待机 CPU 0%”红线。
- 识别期间平均仅约 0.30% 全部 CPU（占单核 4.4%），瞬时最高 1.32% 全部 CPU；停止后 WebView2 仍存活时约 0.13%。
- **WebView2 完全释放后 WebView2 CPU 回到 0.00%**，整体满足按需启停的 CPU 目标。

---

## 11. 资源释放测试（T07）

**步骤**：`--mode=lifecycle --cycles=2` 每轮执行 创建 → 页面就绪 → 空闲 → 麦克风 → 持续识别 → 停止 → `controller.Close()` + 释放 `ICoreWebView2`/环境（`destroy_webview`）→ 以 250 ms 间隔轮询追踪 PID 是否仍存在 → 再次创建第二轮；日志 `logs/lifecycle.log`、`logs/lifecycle-v2.log`、`logs/lifecycle-v1.log`。

**实测结果**：

| 项目 | 第 1 轮 | 第 2 轮 |
| --- | --- | --- |
| 创建耗时 `create_ms` | 238 ms | 227 ms |
| `page_ready`（since_create） | 341 ms | 335 ms |
| 销毁调用 `close_ms`（controller.Close） | 9 ms | 25 ms |
| 追踪到的 WebView2 子进程 PID 数 | 7（browser/renderer/gpu/4 utility） | 7（browser/renderer/gpu/4 utility） |
| 全部子进程退出等待 `waited_ms` | **566 ms** | **320 ms** |
| `processes_exit_timeout` | 0 | 0 |
| 退出后 `remaining_tracked_pids` | 空 | 空 |
| 退出后系统 `msedgewebview2_pids_now` | 与基线一致（13 个均为其他应用） | 与基线一致 |
| 退出后 wv Private/WS | 0 / 0 | 0 / 0 |
| 再次创建 | 第 2 轮正常创建并完成识别 | —（最终释放，日志 `final` 无遗留） |

其它轮次记录：`lifecycle-v2.log`（297/303 ms）；早期 `lifecycle-v1.log` 第 2 轮曾出现 `waited_ms=3086`，仍在 15 s 超时内，保留为耗时波动记录。所有生命周期过程中，先启动的 `getUserMedia` 在销毁前已 `stop`：track `ended`、AudioContext `closed`（`mic-try2.log`）；销毁后子进程全部退出，无残留 `msedgewebview2.exe` 属于本宿主。

**结论**：**T07 通过**。停止识别后主动关闭控制器/释放 WebView2，可将本次创建的全部 5–7 个 WebView2 子进程在约 0.3–0.6 s 内退出（个别轮次 3.1 s），进程数回到系统基线，内存与 CPU 归零并可再次创建使用；未发现每轮残留或泄漏。注意：停止识别 ≠ 释放 WebView2；必须显式销毁整个环境才能释放内存与 CPU。

---

## 12. 网络与隐私测试

**1) 离线行为（真实断网模拟）**

- 方法：给 WebView2 传 `AdditionalBrowserArguments = --host-resolver-rules="MAP * ~NOTFOUND"`（**注意**：该值含空格必须带引号；首次未加引号导致 Chromium 只收到 `MAP`，测试仍可联网，该无效记录保留为 `logs/speech-offline-invalid-arg.log`，随后修正并确认 browser 进程命令行为 `--host-resolver-rules="MAP * ~NOTFOUND"`）。
- 页面网络探针：`net_probe_result {ok:false, error:"Failed to fetch", ms:9}`；虚拟主机 `speech.test` 仍正常加载（本地映射不经过 DNS）。
- 识别事件（`logs/speech-offline.log`）：`constructed` 361 ms → **`error: "network"` 464 ms** → `start` 2435 ms → `audiostart` 2603 ms → `audioend` 2608 ms → **`error: "network"` 2609 ms** → `end` 2609 ms；`final_results=0`、`interim_results=0`；12 s 监听中 TTS 正常播放但**无任何识别结果**。
- 结论：Web Speech API 在本机 **依赖网络**，离线无法识别，会报 `network` 错误；**不得描述为完全离线**。

**2) 在线网络观测**

- `scripts/netwatch.ps1` 在识别期间每 150 ms 轮询，`logs/netwatch-online.txt` 记录到的远端连接均经由本机系统代理（启动/页面加载阶段与语音识别开始后约 2 s 时出现）。
- 本机系统代理开启了本地代理，因此真实远端域名/IP 被本地代理遮蔽，**无法从本机 TCP 连接断言识别服务端具体域名**；但离线必失败 + 在线才出结果，结合 Chromium Web Speech 的实现，可确认音频需要送往远端识别服务（不能视为本地处理）。正式产品必须向用户明示“语音音频会发送到第三方在线语音服务”，并说明网络不可用时的失败行为。

**3) 首次授权 / 拒绝 / 再次启动 / 账号 / API Key**

- **首次运行**：在 `--fresh-profile` + 默认 `prompt` 策略下，窗口内出现“speech.test 想要使用麦克风 [阻止][允许]”提示条（截图 `logs/prompt-screenshot2.png`）；在 `host-allow` 策略下无 UI 提示、直接允许；在 `host-deny` 下立即拒绝（`NotAllowedError`）。**生产宿主必须自己实现授权 UI 和录制中指示，不得沿用静默 allow**。
- **拒绝行为**：`host-deny` 下 `PermissionRequested` 决定 deny，`getUserMedia` 立即 reject `NotAllowedError: Permission denied`，无采样数据（`mic-deny.log`）。
- **再次启动**：每次创建 WebView2 环境/页面请求麦克风时宿主都会收到 `PermissionRequested`（本次 host-allow 各轮均触发并显式 `SetState(ALLOW)`）；测试未验证“prompt 策略下用户点允许后在下一次启动是否记住决定”（两次新 profile 均重新出现提示条；且 `prompt2` 耗时 ~19 s），生产不应依赖持久化浏览器授权，建议每次会话由宿主明确授权并在用户同意后放行。
- **Chrome/Edge 登录、Google API Key**：全程使用全新独立 WebView2 用户数据目录，**未登录任何账号、未配置任何 API Key/密钥**，在线识别即可工作；未观察到 WebView2 弹出登录窗口（仅麦克风提示条）。说明该能力复用 WebView2 Runtime 内置的语音服务配置，但服务可用性与账号/区域策略未来可能变化，不能保证。
- **麦克风采集边界**：验证工具只在收到显式 `mic_start`/`speech_start` 后采集；停止时 `track.stop()`、`AudioContext.close()`，页面无后台持续采集；关闭 WebView2 后子进程退出。宿主没有把音频写入磁盘，只计算了 RMS 电平并交给浏览器识别服务。**由于 host-allow 可静默采集，正式产品必须坚持用户主动触发 + 可见录制指示 + 停止即释放。**

---

## 13. 已知问题

1. **无前缀 `SpeechRecognition` 不存在**：WebView2 135 仅提供 `webkitSpeechRecognition`；必须兼容前缀并处理 `api_missing`。结果与 Runtime 版本相关（本次固定 135.0.3179.85）。
2. **云端/网络依赖与隐私**：离线必报 `error=network`、零结果；在线识别依赖远端服务，音频会离开本机。本机因系统代理无法确认具体远端域名/供应商，需产品/法务确认隐私披露与合规；不得宣称离线/本地识别。
3. **不可见控制器启动时识别静默失败**：`--window=hidden --wv-visible=false` 下 `SpeechRecognition` 仅 `constructed`，14 s 内无 `start`/`audiostart`/`result`，且无 `onerror`（`speech-hidden-start.log`）。必须保证启动时控制器可见（宿主窗口可隐藏），并自行增加启动超时检测。
4. **默认权限提示不稳定且依赖窗口可见性**：`prompt` 策略使用窗口内提示条；两次新 profile 从请求到 `mic_started` 分别为约 2.2 s 和 19.1 s；窗口隐藏时提示条不可见。必须由宿主处理 `PermissionRequested` 并自建授权交互。
5. **首次麦克风初始化可很慢**：新 profile 首次 `getUserMedia` 出现 6 s 超时失败（`mic-try1.log`）及约 19 s 才成功（`mic-prompt2.log`）；已预热 profile 为 0.16–0.56 s。需要 ≥20 s 超时/重试与启动阶段提示。
6. **WebView2 存活资源开销大**：空闲约 147 MB Private（5 进程），识别期 163–171 MB Private（6 进程），WS 合计约 300–367 MB（重复计共享页）；空闲 CPU 非 0（平均 0.22% 全部 CPU，突发 1.34%）。常驻模式不满足待机目标，必须按需创建并彻底销毁；销毁后宿主仍有 +1.42 MB Private / +6.09 MB WS 的 DLL/运行时残留。
7. **识别准确率未定量**：仅 TTS 声学回环；清晰单句曾逐字命中，但存在“一段语音→一万元”“今天天气很好→天气很好/好”“打开设置→打开/设置”等漏词、误识；`confidence` 恒为 0；环境背景语音会被真实采集并识别。需真人中文、噪声、语速与网络波动测试。
8. **麦克风电平测试未形成明确结论**：`mic-tts*.log` 中 TTS 播放时 RMS 未出现明显高于本底（max ~0.0068 vs 本底 0.003–0.004），但 `SpeechRecognition` 自身能正常听到 TTS；说明页面 `AnalyserNode` 电平不能作为识别输入是否有效的判据（受系统混音/AGC/采样路径影响）。
9. **T09 目标覆盖不完整**：微信未安装（`wechat_installed=false`）；Word 因本机 Office 未激活弹出“输入产品密钥”、标题显示“(未经授权产品)”，关闭弹窗后 SendInput 发出 56 事件但文档 COM 回读为空（`type-word*.log` 全部保留）。需在已授权 Word 与安装微信的机器补测。
10. **测试工具自身缺陷与修正记录**（均保留失败日志）：
    - `speech-visible.log`：多轮识别第 2 轮 final 被误判 `drop_stale_final`（IPC 状态未按轮次重置）；已加入可选 `cycle`/`reset_sequence()` 修复，`speech-2cycle.log` 验证两轮均可 emit；
    - `speech-offline-invalid-arg.log`：`--host-resolver-rules` 未加引号导致“假离线”；修正后 `speech-offline.log` 才出现真实 `network` 错误；
    - `lifecycle-v1.log`：释放阶段 25 ms 全量进程快照造成宿主 CPU 噪声（12–17% 单核），改为 250 ms 后重跑得最终数据；
    - `probe-hidden.log` 一次 `create_ms=5780`（其他可见/隐藏运行为 226–273 ms），为创建抖动；
    - 工具为独立测试代码，个别文件超过主程序“单文件 ≤300 行”约定（`src/ctx.rs`、`src/metrics.rs`、`src/input.rs`、`src/modes/lifecycle.rs`、`src/wv.rs`），且编译器有 8 个 dead-code 警告；不参与主程序编译，清理/整合时再拆分。
11. **环境差异**：本机是 Windows 10 19042（项目目标为 Windows 11）；CPU 型号不可读；固定 WebView2 Runtime 135；Windows 11、其他 Runtime 版本、无系统代理/直连网络下的表现需复测。
12. **运行时更新风险**：Web Speech 依赖 WebView2 Runtime 的内部实现（而非稳定公开标准）；Runtime 升级可能改变前缀、权限提示、服务端行为或可用性，需要版本检测与降级提示。

---

## 14. 测试结论

**决策：A 可行**（附强制约束）。T01–T09 实测汇总：

| 目标 | 判定 | 依据摘要 |
| --- | --- | --- |
| T01 WebView2 是否支持 Web Speech API | **通过（带前缀）** | `SpeechRecognition` undefined；`webkitSpeechRecognition` function 且实际可用 |
| T02 是否能够调用电脑麦克风 | **通过** | `getUserMedia` 成功，track live，RSS 采样，停止后 ended/closed；deny 立即拒绝 |
| T03 是否能够进行中文语音识别 | **通过（功能）** | TTS 声学回环得到中文 final；准确率仅定性，未做真人定量 |
| T04 实时/最终识别结果 | **通过** | interim/final、`resultIndex`/`isFinal`、完整事件序列与两轮启停均验证 |
| T05 结果传给 Rust | **通过** | 18 项 IPC 校验全部符合预期；在线 18 条合法消息 0 拒绝 |
| T06 不显示完整浏览器窗口 | **有条件通过** | 宿主窗口隐藏/最小化/控制器隐藏均不影响已开始的识别；启动时控制器不可见则静默不启动 |
| T07 停止后释放 WebView2 | **通过** | 销毁后 5–7 个子进程 0.32–0.57 s 退出，进程数回基线，内存归零，可再次创建 |
| T08 内存与 CPU 目标 | **有条件通过** | 完全释放后 wv=0、CPU=0%、主进程残留小；WebView2 存活期约 147–171 MB Private / 0.2–0.3% 全部 CPU，**不能常驻** |
| T09 最终文字输入其他软件 | **部分通过** | 记事本（含追加/粘贴/焦点恢复）、Edge 网页输入框通过；微信未安装、Word 未激活未验证 |

**必须同时满足的前提（否则本结论降级为 B 部分可行，甚至 C 不可行）**：

1. **在线前提**：语音识别需要联网并会把音频送往第三方在线识别服务；产品必须明示并提供隐私说明，离线场景必须给出明确错误提示。
2. **显式授权**：只在用户主动触发时创建/启动麦克风；宿主自己处理 `PermissionRequested` 并做授权 UI 与录制指示，禁止静默 allow 或后台持续采集。
3. **按需创建/彻底销毁**：语音会话结束立即销毁 WebView2 环境，不常驻；接受首次冷启动约 2 s（SpeechRecognition `start`）与约 0.2–0.5 s 创建开销。
4. **隐藏策略**：宿主窗口可以隐藏，但 WebView2 控制器须在启动阶段可见/正常附着；并自行检测 `start` 无响应（超时）。
5. **仅 final 输入**：T09 第一版只把通过 Rust 校验的 final 文本写入目标窗口，interim 只用于 UI 展示；输入前保存并恢复前台焦点，避免重复写入。
6. **版本与能力探测**：检测 WebView2 Runtime 是否存在及版本，JS 侧做 `SpeechRecognition || webkitSpeechRecognition` 兼容与 `api_missing` 处理。

---

## 15. 下一阶段建议（不在本次执行）

1. **先落 ADR**：记录“WebView2 + Web Speech API 按需语音输入”的架构决策、在线/隐私边界、不常驻/用完销毁原则、PowerShell 外部 TTS 测试不作为产品依赖。
2. **封装独立语音模块（Phase 1 再开工）**：固定测试页本地资源（`https://speech.test` 或用虚拟主机映射），仅暴露 `speech_result` 单向数据通道与宿主→JS 的最小控制白名单（start/stop）；Rust 侧沿用本次的严格校验、去重、乱序/过期丢弃和按轮次重置，不新增任意命令执行接口。
3. **生命周期实现**：在独立线程/STA 中按需创建 WebView2，宿主窗口可隐藏但控制器保持可见；用户停止/窗口关闭/异常时 `Close()` 并释放全部 COM 引用，确认子进程退出；实现 `start`/`audiostart` 超时（例如 8–10 s）与明确错误码；不要在应用待机时保留任何 WebView2 进程或定时器。
4. **权限与隐私 UI**：AirSnip 自己的授权弹窗（首次/每次策略按产品定义）、录制指示、错误提示（`not-allowed`/`network`/`no-speech`/`audio-capture`/超时）；明确告知联网与音频离开本机，提供关闭开关。
5. **文本注入**：保存目标窗口焦点 → 显示/隐藏语音窗口 → 识别期间只预览 interim → 结束时恢复焦点并用 `SendInput` Unicode 写入 final（必要时剪贴板粘贴并恢复剪贴板）；严格避免 interim 写入和重复写入。
6. **验证矩阵补测**：Windows 11 目标机、不同 WebView2 Runtime（含 135 固定版与最新 Evergreen）、直连与代理网络、真人中文/噪声/长句、已授权 Word、安装微信、剪贴板/焦点边界（管理员窗口、UWP、多屏 DPI）。
7. **性能复测**：在 AirSnip 集成后按同样口径复测待机（应保持 CPU 0%、Private WS ≤15 MB）、创建到可用延迟、识别期间增量与释放后残留（目标待机 ≤20 MB）；确认是否需预创建（若预创建会破坏 0% 待机则放弃）与创建延迟优化。
8. **工具处置**：`tools/speech-feasibility/` 保持独立、可整体删除；Phase 1 不要把测试代码并入主 crate；如需保留回归用例，再按项目规范拆分到 ≤300 行/文件并清理警告。

---

## 附录：交付物与证据索引

- 独立验证工具：`tools/speech-feasibility/`（Cargo.toml、src/、web/、scripts/）
  - Rust 入口与模式：`src/main.rs`、`src/cli.rs`、`src/runner.rs`、`src/wv.rs`、`src/ctx.rs`、`src/ipc.rs`、`src/metrics.rs`、`src/input.rs`、`src/typing.rs`、`src/type_word.rs`、`src/modes/{probe,speech,mic,lifecycle}.rs`
  - 测试页面：`web/index.html`、`web/app.js`、`web/style.css`、`web/typing-target.html`
  - 辅助脚本：`scripts/say.ps1`（TTS 回环，Base64 UTF-8）、`scripts/shot.ps1`（截图）、`scripts/netwatch.ps1`（连接观测）、`scripts/type-word.ps1`（Word COM 回读）、`scripts/airsnip-idle.ps1`（AirSnip 待机采样）
- 关键日志（均位于 `tools/speech-feasibility/logs/`）：
  - API/IPC：`probe.log`、`probe-hidden.log`、`probe-early.log`、`probe-hidden-early.log`
  - 语音识别：`speech-tts1.log`（清晰单轮）、`speech-2cycle.log`（两轮启停）、`speech-online-net.log`、`speech-hide-window.log`、`speech-minimize.log`、`speech-controller-hide.log`、`speech-hidden-host-wv-visible.log`、`speech-hidden-start.log`（失败）、`speech-offline.log`、`speech-offline-invalid-arg.log`（测试参数失败记录）、`speech-visible.log`（早期 IPC 跨轮缺陷记录）、`speech-try1.log`
  - 麦克风/权限：`mic-try1.log`（首次超时失败）、`mic-try2.log`、`mic-controller.log`、`mic-deny.log`、`mic-prompt.log`、`mic-prompt2.log`、`mic-tts.log`、`mic-tts2.log`、截图 `prompt-screenshot.png` / `prompt-screenshot2.png`
  - 生命周期/性能：`lifecycle.log`（最终）、`lifecycle-v2.log`、`lifecycle-v1.log`、`lifecycle-analysis.txt`（阶段与 CPU 汇总）、`airsnip-idle.jsonl`、`airsnip-release-build.txt`、`netwatch-online.txt`
  - 文本输入：`type-try1.log`、`type-word.log`、`type-word-v1-fail-activation-dialog.log`、`type-word-v2-fail-activation-dialog.log`、`type-word-v3-fail-unfocused.log`
- 正式报告：本文件 `docs/reports/speech-webview2-feasibility.md`
- 工作区状态：仅新增 `tools/` 与 `docs/reports/`，未修改 AirSnip 主程序源码；未执行 commit / push / PR；未进入 Phase 1。
