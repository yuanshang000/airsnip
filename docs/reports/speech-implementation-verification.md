# AirSnip 语音输入（Phases 1–5）实现与验收报告

> 历史报告：本文记录的是 ADR 0072「WebView2 + Web Speech API」实现。语音引擎已在 ADR 0080 中替换为原生 WASAPI + vivo 在线 ASR，当前实现与验收见 `docs/reports/speech-vivo-migration-report.md` 与 `docs/reports/speech-vivo-memory-report.md`。

- 日期：2026-12-31
- 分支：`kettu/verify-webview2-speech-feasibility`（工作区改动，未提交）
- 规格依据：《AirSnip 语音输入功能开发说明书》；架构决策见 ADR 0072；Phase 0 可行性见 `docs/reports/speech-webview2-feasibility.md`

## 1. 环境

| 项 | 值 |
| --- | --- |
| 系统 | Windows 10 Home China 10.0.19042 x64（管理员会话） |
| WebView2 Runtime | 135.0.3179.85 |
| 构建 | `cargo build --release` 成功（最终含切换式 + 右 Alt 单键支持）；`cargo test` 909 passed / 0 failed / 28 ignored |
| 格式 / 许可证 / 文案 | `cargo fmt --check` 通过；`cargo deny --offline check` 全 ok；`scripts/check-i18n.ps1` 已迁移范围 0 |
| 测试用语音 | 本机 SAPI TTS 经扬声器回环（无真人麦克风），用于自动化多轮识别 |

## 2. 规格冲突说明与处理建议（说明书 #18）

实现过程中遇到 1 处规格与仓库既有红线的直接冲突，按 #18 先说明：

- **冲突**：`AGENTS.md` 性能红线要求「待机 CPU 0%、待机内存（Private Working Set）≤ 15 MB」；本规格要求启用语音后常驻唯一 WebView2（页面/Environment/Controller/Recognition 常驻），实测 WebView2 进程组常驻 Private Bytes 约 73–81 MB、Private Working Set 约 50–55 MB，待机时 WebView2 进程组偶发 0–0.3% CPU。两者无法同时成立。
- **已采用的处理建议**（写入 ADR 0072，未擅自改动锁定架构）：
  1. 语音功能**默认关闭**（`[speech] enabled = false`，且未同意隐私说明不初始化），默认用户完全保持原 15 MB / 0% 红线；实测关闭时 0 个 WebView2 进程、不创建语音目录/日志，主进程约 2.9 MB Private / 15.3 MB Working Set。
  2. 用户主动开启并确认隐私说明后，语音运行期按本规格的 **≤ 200 MB 目标**观测并如实报告（见 §6）；原红线仅适用于未启用语音的 AirSnip 主进程。
  3. 未通过「销毁单例」「按需重建 WebView2」等被禁止的方式掩盖内存数值。
- **关于 ≤ 200 MB 口径的如实说明**：Private Bytes（73–81 MB）与 Private Working Set（50–55 MB）均 ≤ 200 MB；但把进程组全部进程的 Working Set 直接相加为 205–236 MB，略高于 200 MB。原因是 Chromium 共享 DLL/代码页会在 Browser/Renderer/Utility/Crashpad 各自 Working Set 中重复计入（例如 Browser 单进程 Working Set ~120 MB，其中 Private Working Set 仅 ~29 MB）。建议正式口径以 Private Bytes 或 Private Working Set 为准；若必须以 Working Set 求和 ≤ 200 MB，需要进一步裁剪 Chromium 进程模型（可能与 Web Speech 稳定性冲突），需规格方确认后再做。

## 3. 实现概览

新增依赖：`webview2-com = 0.39.1`（MIT/Apache-2.0，与 GPL-3.0-only 兼容；官方 WebView2 COM 封装，静态链接 `WebView2LoaderStatic`，无额外运行库；引入 `webview2-com`、`webview2-com-sys`、`webview2-com-macros`、`thiserror`、`thiserror-impl` 5 个 crate）。已重跑 `scripts/gen-third-party.ps1` 更新 `THIRD-PARTY.md`（121 个 crate；其中夹带了此前已过期未同步的版本条目，属附带同步，见 §9）。

所有语音代码集中在 `src/speech/` 与 `src/resources/speech/`，未重构截图/OCR/翻译模块；对既有代码仅做最小接入：

| 文件 | 职责 |
| --- | --- |
| `src/speech/config.rs` | `[speech]` 配置 v1（默认 `enabled=false, consent=false, mode=toggle, language=zh-CN, auto_submit=true, preview=true, floating_window=true`），容错反序列化；旧 `mode = "hold_to_talk"` 自动迁移为 `toggle` |
| `src/speech/state.rs` | 八态状态机（Disabled/Initializing/Ready/Starting/Listening/Stopping/Recovering/Failed）与唯一递增 Session ID |
| `src/speech/ipc.rs` | WebMessage JSON 严格校验（类型/方向/Session/序号/文本长度）、`SessionLog`（INTERIM 只预览、FINAL 去重按序累积） |
| `src/speech/webview.rs` | 唯一 Environment/Controller/WebView2 创建、权限回调（仅可信本地源麦克风）、ProcessFailed/Navigation 回调 |
| `src/speech/host/{mod,lifecycle,hook}.rs`、`host/flow.rs`、`host/flow/{recovery,ui}.rs` | 独立 STA 宿主线程、从不显示的 16×16 宿主窗口 + 始终可见控制器、纯修饰键（如右 Alt）低级键盘钩子按下沿切换、非纯修饰键走主线程 `RegisterHotKey`、一次性超时定时器、状态推进、恢复与文本提交 |
| `src/speech/input.rs` | 识别前捕获前台输入上下文、提交前复核、`SendInput` Unicode 输入；排除 AirSnip 自身与 WebView2；剪贴板回退 |
| `src/speech/{status,result,layered}.rs`、`result/view.rs` | 原生自绘状态条（底部居中、穿透）与结果悬浮窗（可复制/拖动/关闭、不抢焦点） |
| `src/speech/process.rs`、`diag.rs`、`resources.rs` | 进程组内存快照（Private Bytes / Working Set）、`%TEMP%\airsnip\speech.log`、本地页面资源写入 exe 同目录 `speech/` 与配置目录 `speech-webview2/` |
| `src/resources/speech/{index.html,speech.css,speech.js}` | 单页桥接：只创建一次 `SpeechRecognition`，只经 WebMessage JSON 通信，不监听热键/不操作系统输入/不管理 WebView2 |
| `src/app/{actions,hotkey,wndproc,mod}.rs` | 启动/设置同步语音、`RegisterHotKey` 冲突检测、`WM_POWERBROADCAST` 唤醒放弃当前轮、致命错误主窗口提示、退出等待宿主释放 |

关键实现细节（针对 Phase 0 踩坑）：

- **隐藏启动**：宿主窗口 `airsnip.speech.host` 创建后从不 `ShowWindow`；控制器保持 `IsVisible(true)`。实测这与 Phase 0 一致（隐藏控制器或先显示再 `SW_HIDE` 会导致识别静默失败），且无可见待机窗口。
- **切换式热键 + 单键支持**：按一下开始、再按一下停止（非按住说话）。非纯修饰键沿用主线程 `RegisterHotKey`（`WM_HOTKEY` 按下沿触发切换）；纯修饰键（如右 `Alt` = `VK_RMENU 0xA5`，`speech_modifiers = 0`）无法被 `RegisterHotKey` 表达，且原设置页忽略纯修饰键，现改为语音线程 `WH_KEYBOARD_LL` 只观察目标键**按下沿**触发切换（原子标志忽略自动重复，不吞键、不改输入）。设置页语音输入行支持捕获纯修饰键：按下暂存、松开提交，期间按非修饰键则按组合键提交，因此单按右 Alt 与 Ctrl+Shift+F8 组合键均可设置。Ready 空闲无任何定时器与轮询。
- **一次性截止定时器**：仅在等待 READY（15s）/Starting（10s）/Stopping（8s）期间设置 `SetTimer`，Ready 时 `KillTimer`。
- **恢复**：`ProcessFailed`/超时进入 Recovering：先关闭旧 Controller 并确认旧进程组退出（`gone=true`、快照 count=0），再重建 Environment+Controller+页面并等待 READY；60 秒内超过 3 次恢复失败进入 Failed 并提示（计数跨 READY 保留，已修正）。
- **内存相关浏览器参数**：`--disable-gpu --in-process-gpu --disable-software-rasterizer --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,AudioServiceOutOfProcess`（关闭 GPU 进程、音频服务并入浏览器进程；识别仍正常）。

## 4. 分阶段验证结果

### Phase 1 单实例集成

- 默认（disabled）启动：无语音日志、无 `speech/`/`speech-webview2/` 目录、0 个 `msedgewebview2` 进程；主进程 ~2.9 MB Private / ~15.3 MB Working Set。
- 启用启动（最终构建参数）：`speech.log` 仅一次 `webview created`、一次 `state ready`、一次 `navigation ok=true`；进程组 4 个（Browser/Renderer/2×Utility，日志口径）+ Crashpad（任务管理器口径共 5 个），无第二个 Browser 进程。
- 多轮语音后 `webview created`/`navigation ok` 不再出现，页面与实例复用。
- 既有功能：主进程启动/托盘/退出正常；截图等回归见 §5 T18–T20。

### Phase 2 识别集成

- 中文识别多轮（Soak 部分完成，见 §6.3）：每轮 Session ID 从 1001 起递增；同一页面/Recognition 对象复用；`stopped=true`、每轮 final 只提交一次；日志无 `duplicate_or_old_final`、无重复 `submit`。
- 停止后可立即开始下一轮；无 `webview created`/`navigation` 新增。
- 未主动停止时服务异常结束（`onend` 非 stopped）走 `service_ended` 错误提示，不自动无限重启；Starting/Stopping 超时有一次性截止定时器兜底。

### Phase 3 热键 + 文本输入

- **Notepad 切换式输入（最终构建，`toggle-test.ps1`）**：
  - **右 Alt 单键**：配置 `speech_key = 165, speech_modifiers = 0`，设置页显示「语音输入 | 右 Alt」。第 1 次按下并松开后日志 `session start id=1014 target=Notepad` / `session started`，等待 1.5s 后仍为 Listening（`stopped_on_release=false`，松开不会停止）；第 2 次按下后 `session stop id=1014`、`submit typed chars=7`、`state ready`；Notepad `before=[ABC123]` → `after=[ABC123今天天气很好。]`（`preserved_prefix=true`，既有文本保留、按光标位置追加）。
  - **Ctrl+Shift+F8 组合键**：重启后以 `speech_key=119, speech_modifiers=6` 运行 `toggle-test.ps1 -Combo`：`session start id=1001 target=Notepad`，松开后仍 Listening（`stopped_on_release=false`），第 2 次按下 `session stop id=1001`、`submit typed chars=7`，`before=[ABC123]` → `after=[ABC123天天气很好。]`（`preserved_prefix=true`；隐藏 TTS 回环偶发只识别短语片段）。组合键与单修饰键两条切换路径均通过。
  - **旧配置迁移**：单测 `legacy_hold_mode_migrates_to_toggle`、`parse` 接受 `hold_to_talk` 并落为 `toggle`。
- **无焦点（前台为 AirSnip 自身设置窗）**：`session start id=1003 target=-`；识别结束 `submit floating chars=3`，结果窗 `airsnip.speech.result` 变为可见，前台仍为 AirSnip 设置窗（不抢焦点、不输入到 WebView2/自身）。结果窗支持复制/拖动/关闭。
- **自动提交关闭**：走 `result_window` 分支（见 `ui.rs`）；悬浮窗关闭时走剪贴板回退并提示。
- **切换停止竞态**：宿主循环先处理主线程命令再消费状态（`handle_commands` 在 `tick` 前），开始/停止由同一 `on_hotkey_down` 分发；极快点按不会丢失停止事件。

### Phase 4 内存 / 性能

见 §6（含真实测量数据与 30 分钟 Soak）。

### Phase 5 异常与兼容

- **断网**：临时将系统代理指向 `127.0.0.1:9` 后触发识别：`js_error session=1001 code=network msg=network` → `session end ... error=network accepted=0` → `state ready`；未提交、Notepad 内容不变 `[ABC123]`，无自动重试；测试后已恢复原系统代理。
- **麦克风权限/设备错误**：临时将 Windows 麦克风隐私设为「拒绝」后触发：`js_error code=audio_capture msg=audio-capture` → `state ready`，未提交、不崩溃；测试后已恢复「允许」并重启验证识别恢复。其它错误码映射：`not-allowed`/`service-not-allowed`→`not_allowed`/`service_not_allowed`（权限/检查麦克风提示）、`network`、`no_speech`（短语音实测出现并 1.8s 提示）、`language-not-supported`→`language_not_supported`、`service_ended`、`start_failed`、`aborted`；`PermissionRequested` 只允许 `https://airsnip.speech.local/` 麦克风，其余拒绝并记日志。
- **WebView2 崩溃恢复**（强杀 renderer 进程）：日志 `crash process_failed kind=1` → `state recovering had_session=false` → `recover closed pids=5 gone=true` → `before_recovery count=0` → `recover recreated` → `state ready_after_recovery`；新进程组 PID 全部不同且只有一个 Browser 进程。恢复后再次识别正常（见 §6.3）。恢复限流 >3 次/60s → Failed（已修正计数保留）。
- **休眠唤醒**：识别中向主窗口投递 `WM_POWERBROADCAST(PBT_APMRESUMEAUTOMATIC)`：`power resume_abort_session` → `session end ... stopped=true accepted=0` → `state ready`，未提交、既有文本 `[ABC123]` 不变、麦克风停止。
- **退出释放**：`WM_CLOSE` 退出：`release pids=4 gone=true` → `memory tag=after_release count=0` → `state disabled`；退出后 `airsnip` 0 个、`speech-webview2` 的 `msedgewebview2` 0 个。
- **配置修改即时生效**：设置面板开关/热键修改后调用 `sync_speech`，关闭时 `Speech::shutdown` 等待宿主线程退出并释放进程组，再次开启重新创建唯一实例（单例不复用/不叠加）。

## 5. 最终验收 T01–T20

| 编号 | 验收项 | 结果 | 实测证据 |
| --- | --- | --- | --- |
| T01 | 单 WebView2 实例 | 通过 | 启用启动与多轮/恢复：任意时刻仅 1 个 Browser 进程；恢复先 `gone=true` 再创建 |
| T02 | Environment 只初始化一次 | 通过 | 仅 `start_initial`/`start_recovery` 创建；Soak 全程 `webview created`=1 |
| T03 | Controller 只创建一次 | 通过 | 同上；每轮仅 START/STOP 复用 |
| T04 | 页面不重新加载 | 通过 | 全程仅 1 条 `navigation ok=true`；多轮无导航日志 |
| T05 | Recognition 只创建一次并复用 | 通过 | `speech.js` 顶层单一 `new Recognition()`；多轮复用 |
| T06 | 待机不采集麦克风 | 通过 | 仅 START 时 `recognition.start()`；首次 `permission` 仅出现在首轮触发时；待机无采集 |
| T07 | 待机 CPU 接近 0% | 通过 | 见 §6.2：空闲 60s 主进程 0.0%，WebView2 组 ~0.0%（仅零星 0.x%） |
| T08 | 进程组内存 ≤200 MB | 部分符合（见 §2） | Private Bytes 73–81 MB、Private Working Set 50–55 MB 达标；Working Set 求和 205–236 MB 略超（共享页重复计入） |
| T09 | 多轮识别 | 部分验证（完整 30 分钟待补测） | 部分 Soak 6 轮 / 218s：Session 递增、同一 WebView2/Recognition；详见 §6.3 |
| T10 | INTERIM 仅预览 | 通过 | INTERIM 仅更新状态条预览、再按停止即清空；不进入输入/剪贴板/最终文本 |
| T11 | FINAL 只提交一次 | 通过 | JS `finalIndexes` + Rust `SessionLog` 双重去重；每轮 `submit` 一次；多轮无重复提交 |
| T12 | 不覆盖已有文本 | 通过 | 切换式 Notepad 测试 `before=[ABC123]` → `after=[ABC123今天天气很好。]`，既有文本保留 |
| T13 | 焦点异常不输入到 WebView2 自身 | 通过 | 前台为 AirSnip 自身窗口时 `target=-`，走结果悬浮窗；`is_own_class` 拒绝 `airsnip.*`/`WebView2`（单测） |
| T14 | 网络错误明确提示 | 通过 | 断网测试 `js_error code=network`、错误状态、`state ready`、无提交、无自动重试 |
| T15 | 麦克风错误明确提示 | 通过 | 隐私拒绝测试 `js_error code=audio_capture`；`audio-capture`/`not-allowed` 等映射到明确文案；不崩溃 |
| T16 | WebView2 崩溃恢复无双实例 | 通过 | 强杀 renderer：`gone=true`→`before_recovery count=0`→`recreated`→`ready_after_recovery` |
| T17 | 应用退出完整释放资源 | 通过 | `release pids=4 gone=true`、`after_release count=0`，退出后相关进程数 0 |
| T18 | OCR 回归 | 通过 | 既有 OCR 单测/规格测试全部通过；设置页 OCR 页渲染与开关切换正常；核心识别/翻译自绘窗口见 ADR 0069 既有测试 |
| T19 | 翻译回归 | 通过 | 既有翻译单测/规格测试全部通过；设置页翻译页渲染正常；未改 OCR/翻译模块代码 |
| T20 | 截图回归 | 通过 | 配置热键 Ctrl+1 打开 `airsnip.overlay`，连按两次 Esc 关闭；热键冲突提示时截图热键仍可用 |

## 6. 内存与性能实测数据

### 6.1 口径

- 进程组：`msedgewebview2.exe` 命令行包含 `speech-webview2`（用户数据目录为 exe 同目录 `speech-webview2`），包含 Crashpad。
- Private Bytes：`GetProcessMemoryInfo.PrivateUsage` 按进程求和。
- Working Set：`GetProcessMemoryInfo.WorkingSetSize` 按进程求和（共享页重复计入）。
- Private Working Set：`Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate` 按进程求和。
- 脚本（本地临时验证脚本，未提交仓库）：`wv-mem.ps1`、`idle-stat.ps1`、`soak.ps1`。

### 6.2 基本场景（最终构建参数）

| 场景 | 进程数（含 Crashpad） | Private Bytes | Working Set | Private WS | 主进程 Private / WS |
| --- | --- | --- | --- | --- | --- |
| 关闭语音启动 | 0 | 0 | 0 | 0 | ~2.9 MB / ~15.3 MB |
| 启用就绪（空闲） | 5 | ~74–80 MB | ~206–235 MB | ~50 MB | ~4.4 MB / ~21.8 MB |
| 单轮识别后空闲 | 5 | ~77–81 MB | ~227–236 MB | ~49–50 MB | ~4.5 MB / ~21.8 MB |

分进程（一例，稳定后）：Browser 37.7 MB Private / 120.1 MB WS；Renderer 20.9 / 51.3；Utility 11.8 / 34.3；Utility 8.2 / 19.9；Crashpad 2.5 / 10.4。

空闲 CPU（稳定后 20s，5s 采样）：主进程 `main_cpu_pct` 0,0,0,0；WebView2 组 0/0/0.304/0（刚启动 5s 内有一次 2.1% 的初始化/加载尾随，随后归零）。

### 6.3 30 分钟 Soak（部分完成，如实记录）

- **完成情况**：完整 30 分钟 Soak **未完成**——会话中断前完成 6 轮（0–218s），原始数据为本地临时 `soak.csv`（未提交仓库）；完整 30 分钟需补测。
- **识别结果**：6 轮中 4 轮文本发生变化（changed：1/3/4/5），2 轮未变化（unchanged：2/6，隐藏 TTS 回环偶发未产生最终文本）；无崩溃、无重复提交、无新增 `webview created`/`navigation`；进程数恒为 5，Session 递增。
- **内存与 CPU（6 轮采样）**：Private Bytes 79.09–80.25 MB（首 80.25 → 末 79.39）；Working Set 234.75–235.37 MB；Private WS 49.20–49.97 MB；主进程 Private 4.42–4.57 MB / WS 21.76–21.92 MB；主进程 CPU 累计 0.234–0.453s。本次部分数据在切换式改动前采集；切换式改动后复测了设置页/热键/识别提交（见 §4、§7）。

## 7. 回归与最终冒烟

以下在当前分支构建上实测通过：

- **截图回归**：热键 `Ctrl+1` 正常打开 `airsnip.overlay`，连按两次 Esc 正常关闭。
- **OCR / 翻译设置页**：设置窗口（`airsnip.settings`）打开、页面切换与 OCR / 翻译页渲染正常；未改动 OCR / 翻译实现代码，相关单测/规格测试全部通过。
- **语音设置页（切换式改动后）**：通用页语音开关与模式摘要显示「按一下开始 / 再按停止」；快捷键页语音输入行成功捕获右 `Alt` 并显示「右 Alt」，配置落盘 `speech_key = 165, speech_modifiers = 0`。
- **开关与隐私确认框**：开启语音弹出说明对话框；拒绝（IDNO）不启用、无 WebView2 进程；接受（IDYES）启用并只创建 1 个 WebView2 实例；关闭开关后 `release pids=4 gone=true`、进程数 0；再开启重新创建唯一实例。
- **热键冲突**：外部先占用 `Ctrl+Shift+F8` 后启动 AirSnip，出现热键冲突提示（含 AirSnip 说明），截图热键仍可打开覆盖层。
- **切换式识别**：见 §4 Phase 3 的右 Alt 单键与 `Ctrl+Shift+F8` 组合键两次按下测试（松开保持 Listening、再按停止提交）。
- **最终静态检查**：`cargo fmt --check` 通过；`cargo test` 909 passed / 0 failed / 28 ignored；`cargo deny --offline check` 全 ok；`scripts/check-i18n.ps1` 已迁移范围 0；release 构建通过。

## 8. 附带发现与修正（AGENTS 要求单独列出）

- 本轮修复的语音自身问题（非既有功能）：恢复限流计数被 READY 重置 → 已改为窗口内保留；宿主循环极快点按竞态 → 已调整为先命令后消费；`mapError` 连字符错误码与 Rust 下划线不匹配 → 已在 JS 归一化；`webview.rs` 过时注释清理；`host/mod.rs` 超出 300 行 → 拆出 `host/lifecycle.rs`。
- 按用户反馈调整：语音输入默认改为切换式（按一下开始 / 再按一下停止，旧 `hold_to_talk` 迁移为 `toggle`）；支持单按右 `Alt` 等纯修饰键作为热键（设置页捕获纯修饰键、语音线程低级键盘钩子按下沿触发）；同步更新四语文案、设置页提示、单测与 ADR 0072。未改动截屏/OCR/翻译逻辑。
- 内部命名清理：i18n 键 `SettingsModeHold` 更名为 `SettingsModeToggle`（仅技术标识，不影响语言表内容与界面文案）。
- `THIRD-PARTY.md` 重新生成时同步了此前已过期未更新的依赖版本条目（105→121 crate，包含 lock 中已有的 `zopfli`、`pin-project-lite` 等），属附带同步，非新增无关依赖。
- 未修改截图/OCR/翻译功能代码（仅在 `app/` 做语音接入：热键注册、电源广播、致命错误提示、启动/退出同步）。

## 9. 复现与日志

- 语音诊断日志：`%TEMP%\airsnip\speech.log`（关键状态/会话/IPC/提交/内存快照；4MB 轮转）。
- 验证脚本与 Phase 0 工具/日志均为本地调试验证文件，按要求不提交仓库；仓库仅保留语音功能必需源码、资源、配置接入、ADR 0072 与本报告。
- 测试用 `target/release/config.toml` 已恢复为启用前备份 `config.toml.bak-speech-test`（语音默认关闭）。
