# 0072 · 常驻式语音输入（WebView2 单实例 + Web Speech API）

- 状态：技术栈部分已被 ADR 0080 取代（交互、热键、结果窗与提交行为继续有效；WebView2 / Web Speech 已移除）
- 日期：2026-12-31
- 关联：Phase 0 报告 `docs/reports/speech-webview2-feasibility.md`、ADR 0069（外部组件与在线翻译边界）、ADR 0080（原生 WASAPI + vivo 在线 ASR）

## 背景

需要为 AirSnip 增加全局语音输入：用户按一下快捷键开始说话，再按一下停止，并把识别出的最终文本输入到当前焦点应用（切换式，非按住说话）。
Phase 0 已验证 Windows 上 WebView2 + Web Speech API（`webkitSpeechRecognition`）可识别中文，但存在：
需要联网、首次麦克风权限需要宿主显式处理、初始化阶段控制器不可见会静默失败、常驻 WebView2 内存约 150 MB。

## 决策

1. **技术栈锁定**：Rust 原生（不引入 Tauri/Electron），直接使用官方 `webview2-com 0.39.1`
   静态加载 `WebView2LoaderStatic`；识别只走 Web Speech API，不引入 Whisper 等其他引擎。
2. **常驻但识别不常驻**：语音功能开启后，进程内保留**唯一** WebView2 Environment / Controller / 页面，
   页面只加载一次（本地受信任资源 `https://airsnip.speech.local/`），其中**只创建一次**并复用
   `SpeechRecognition` 对象。麦克风只在用户按一下快捷键触发 START 后才开始采集，再按一下发送 STOP 后停止。
3. **状态机**：`Disabled → Initializing → Ready → Starting → Listening → Stopping`，
   异常进入 `Recovering → Ready / Failed`。只有 `Ready` 接受开始；每轮识别分配递增 Session ID，
   过期 Session 消息一律丢弃；`Starting/Listening/Stopping/Recovering` 拒绝新任务。
4. **IPC**：WebMessage JSON；规范消息 `READY / START / STOP / INTERIM / FINAL / ERROR / END`，
   额外增加宿主→页面 `START / STOP` 与页面→宿主内部事件 `STARTED`（用于 `Starting → Listening`）。
   严格校验类型、Session ID、序号单调、文本长度（1..=10000）与方向；未知类型、重复、过期消息拒绝。
   预览 INTERIM 只进浮窗；FINAL 按序号累积，会话结束时只提交一次。
5. **快捷键（切换式，支持单键）**：默认右 `Alt`（`VK_RMENU = 0xA5`，`speech_modifiers = 0`），可在快捷键页修改；
   v1 为切换式模式（按一下开始、再按一下停止，`mode = "toggle"`；旧配置 `hold_to_talk` 迁移为 `toggle`，
   旧默认 `Ctrl+Shift+F8` 迁移为右 `Alt`），并允许把单个纯修饰键（如右 `Alt`）或组合键设为热键。
   - **非纯修饰键**：沿用主程序 `RegisterHotKey` 占位与既有冲突检测/提示；`WM_HOTKEY` 按下沿触发切换。
   - **纯修饰键**：`RegisterHotKey` 无法表示「单按修饰键」；改为语音线程安装 `WH_KEYBOARD_LL`
     低级键盘钩子，只观察目标键的**按下沿**触发切换（用原子标志忽略自动重复，不吞键、不改输入），
     不依赖按住/松开时长。设置页对语音输入行允许捕获纯修饰键：键按下先暂存、松开时提交；
     期间若按了非修饰键则按组合键提交，组合键捕获不受影响。
   - 状态机仍是八态；切换入口复用既有 `hotkey_down`（Ready 开始）/ `hotkey_up`（Starting/Listening 停止）。
     休眠唤醒时放弃当前轮并回到 Ready。
6. **隐藏启动问题（Phase 0 发现）**：语音线程创建 16×16 的隐藏宿主窗口（`airsnip.speech.host`），
   **全程不调用 `ShowWindow`**，控制器保持 `IsVisible(true)`，页面加载并收到 `READY` 后即进入 Ready；
   实测隐藏宿主窗口本身不造成可见干扰，而隐藏控制器或先显示再 `SW_HIDE` 都会导致识别静默失败。
   空闲时无麦克风采集、无定时器轮询。
7. **文本提交**：热键按下时记录前台输入上下文（HWND/PID/类名）；提交前校验窗口仍存在、
   同进程且仍是前台，排除了 AirSnip 自身（尤其 WebView2 宿主）后，用 `SendInput` Unicode 在当前光标处输入，
   不改剪贴板、不移动光标、不抢焦点。上下文失效或原本无焦点时，若开启「无焦点悬浮窗口」则显示原生自绘结果窗
   （可复制/关闭，AirSnip 自身主题），否则复制到剪贴板并提示。
8. **独立许可与隐私**：开启语音输入前必须弹出说明并取得用户确认（联网、音频会发送至第三方在线识别服务、
   并非离线、仅在按一下快捷键开始识别期间采集、再按一下停止、可随时关闭），确认结果写入配置。WebView2 `PermissionRequested`
   只允许受信任本地源使用麦克风，其它权限一律拒绝；麦克风/网络/服务错误都有明确提示，不静默失败、不自动重试。
9. **异常恢复**：`ProcessFailed` 或超时进入 `Recovering`：关闭并释放旧 Controller，确认旧 WebView2
   进程组退出后重新创建 Environment + Controller + 页面，等待页面 READY 回到 Ready；恢复期间拒绝新请求，
   失败进入 `Failed` 并提示。退出时关闭 Controller、确认进程组退出并终止残留，再结束宿主线程。
10. **资源观测**：宿主在关键状态切换时对 WebView2 整个进程组记录 Private Bytes 与 Working Set（分列），
    写轻量日志（`%TEMP%\airsnip\speech.log`），不做常驻高频轮询。

## 与既有性能红线的冲突与处理建议

`AGENTS.md` 原性能红线为「待机 CPU 0%、待机内存（Private Working Set）≤ 15 MB」。本功能在
**启用后**按规格要求常驻 WebView2，Phase 0 实测进程组常驻约 147 MB（Private），空闲时因 WebView2
自身渲染进程仍有非零 CPU，无法同时满足原红线。

建议并采用的处理：

- **默认关闭**：`[speech] enabled = false`，未主动开启时完全不初始化 WebView2，原红线对所有默认用户保持不变；
- 用户主动开启并同意隐私说明后，语音运行期间的资源目标按本规格为 WebView2 进程组 **≤ 200 MB**
  （目标值，实测记录），原 15 MB / 0% 红线仅适用于未启用语音时的 AirSnip 主进程；
- 实测（关闭 GPU 进程、音频服务并入浏览器进程后）：Private Bytes 约 73–81 MB（满足 ≤ 200 MB）；
  Private Working Set 约 50–55 MB；按进程求和的 Working Set 约 205–236 MB（略超 200 MB 目标，原因是
  Chromium 共享 DLL/代码页在每个进程的工作集中重复计入，并非私有占用）；
- 设置面板/文档/报告中明确说明该差异；不通过销毁单例掩盖内存超限。

## 后果

- 新增依赖 `webview2-com 0.39.1`（MIT/Apache-2.0，与 GPL-3.0-only 兼容），仅在语音模块与
  本地静态资源中使用；主程序无新增 UI 框架或脚本运行时。
- 语音相关代码集中在 `src/speech/` 与 `src/resources/speech/`，不重构现有截图/OCR/翻译模块。
- 需要 WebView2 Runtime（Win11 自带；缺失时显式报错）。
