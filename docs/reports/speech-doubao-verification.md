# 豆包 ASR 本地交付与验证记录

- 日期：2027-01-01。需求基线：`docs/requirements/doubao-asr/requirements.md`，用户已确认 0.1 全文。
- 实现依据：ADR 0081；工作区基于 master / cd97c1c，未提交、未推送、未创建额外分支。
- 状态：本地实现、离线回归和真实静音协议测试通过；真实语音及 Windows 桌面端到端验收待用户完成。
- 实测编译器：rustc 1.92.0 (ded5c06cf 2025-12-08)，Windows x64 / MSVC。项目指南标注的目标 Rust 版本不等于本机实际安装版本。

## 1. 已接入的行为

语音设置提供 vivo / 豆包输入法手动选择，原配置缺少或损坏的渠道值局部回落 vivo，不重置其他设置。保留 `[speech]` 与 `[speech.vivo]`；新增 `[speech] provider` 和 `[speech.doubao]` 的独立 consent、随机 did、token/连接/收尾超时。token 不写 TOML，只在进程内按有效期保守复用，没有空闲刷新任务。

两个渠道共用麦克风、快捷键、预览、焦点提交、结果窗和主动语音翻译。每轮快照固定渠道、超时、预览、提交和翻译目标；本轮中修改设置只影响下一轮。各渠道独立同意，拒绝时不创建采集或请求；ASR 失败不自动换渠道或跨渠道重传。配置保存仍沿用项目已有接口，本文不声称新增了保存失败提示。

豆包采用方案 B 原生 WinHTTP / Schannel WebSocket，启用系统证书校验。libopus 静态编码 16 kHz / mono / PCM16LE → 40 ms、16 kbps CBR 裸 Opus；包不足 80 字节补零，超长报错。停止先关闭采集，排空有界队列、补齐 PCM 尾部并补偿编码器 lookahead，再发 FinishSession；取消不提交文字。不存在 Python / ffmpeg / Android / SAMICore / WebView2 运行时依赖。

## 2. 自动与离线验证

| 检查 | 结果及范围 |
| --- | --- |
| `cargo check --offline` | 通过，含静态原生 Opus 构建 |
| `cargo test --offline -- --quiet` | 正常桌面权限下通过：1016 passed、0 failed、33 ignored |
| `cargo fmt --check` | 通过 |
| `scripts/check-i18n.ps1` | 已迁移范围硬编码为 0；四语新增文案均已接入 |
| `cargo deny check` | 通过：advisories / bans / licenses / sources；通过本机代理刷新公告后复核 |
| `scripts/gen-third-party.ps1` | 已重生成第三方声明，并附原生 libopus 完整 BSD 许可 |
| `git diff --check` | 通过；PRD 有既有 CRLF→LF 提醒，不影响内容 |
| 源文件规模 | 新增 / 修改的生产源码不超过 300 行，测试块除外 |

首次在受限沙箱运行全量回归时，抓屏 BitBlt 和 DPAPI 的 5 项测试失败；未修改这些既有功能，在正常桌面权限重跑全部通过。ignored 的真实麦克风、vivo、OCR/翻译及其他集成测试不等于已通过。

新增离线覆盖：旧配置与损坏字段、独立同意、随机标识、token 大小写及业务错误脱敏、缓存时钟/过期边界、二进制编解码及长度限制、80 字节原生 Opus 解码和尾帧补偿、累计预览与最终标记、后续 interim 使旧分段终稿失效、静音心跳及空收尾、四语四档缩放下两下拉的标签/控件与固定窗口边界。

## 3. 真实服务：仅程序生成的静音

显式运行 ignored 测试 `real_service_accepts_native_opus_and_finish_sequence`，环境变量 `AIRSNIP_DOUBAO_TEST_SILENCE=1`。只发送 25 帧全零 PCM 加编码尾部补偿，不打开麦克风、不读取用户录音、不发送识别文字。该测试与离线回归分开。

验证结果：匿名 token 获取成功；PC 直连 WebSocket 的 TaskStarted、SessionStarted、结果、SessionFinished 均为 20000000，task_id 一致；服务接受本机构建的原生 80 字节 Opus 包及 FinishSession。最近一次静音停止至结束为 73 ms，取消清理 40 ms，80 ms 人工超时后的清理为 104 ms；这些是当前网络的一次观察，不是延迟保证，也不是有语音的首字 / 终稿延迟。

真实数据修正了两个不能靠参考文档猜测的行为：

1. 响应字段 2 每条消息会变化，不能按固定 session_id 过滤；以独占连接 + task_id 和宿主本地会话号隔离。
2. 心跳包含 `results:null`，需忽略；静音收尾包含 `results:[]` 和数值 `extra.lastpkt_latency`，随后 SessionFinished。仅在整轮无文字并见到该空收尾与结束事件时报告无语音，不生成可提交的最终文字。

## 4. 内存、线程与子进程

以下是上节独立 debug 测试进程的原始字节值，来自 GetProcessMemoryInfo、GetProcessHandleCount、ToolHelp 和线程描述。**不是桌面主程序，更没有包含真实 WASAPI 采集**，不能据此宣称已满足私有工作集 ≤15 MB。

| 阶段 | Private Bytes | Working Set | 总线程 | AirSnip 自建线程 | 子进程 | 句柄 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 建连前 | 1908736 | 8749056 | 5 | 0 | 0 | 117 |
| 已建连、编码期间 | 3244032 | 15650816 | 11 | 2 | 0 | 285 |
| 正常结束立即清理后 | 3010560 | 16191488 | 10 | 0 | 0 | 278 |
| 取消清理后 | 3186688 | 16281600 | 10 | 0 | 0 | 263 |
| 超时清理后 | 3182592 | 16355328 | 10 | 0 | 0 | 264 |

AirSnip 两条会话辅助线程（取消监视和响应读取）均已退出，全程没有子进程。总线程和句柄没有回到初始值，包含 WinHTTP / Windows 运行时保留的资源；本次未作长期衰减观察，不能把它们表述为全部释放或已证明没有泄漏。Working Set 是总工作集，不能当作私有工作集；未使用返回值为 0 的 EX2 私有工作集计数冒充实测。

完整 GUI 的待机 CPU、Private Bytes、Working Set、Private Working Set，以及真实采集后长时间静置的线程 / 句柄变化仍待测量。当前旧实例运行于 `target/release/airsnip.exe`，为避免停止用户程序，新的本地测试包使用独立 target 目录。

## 5. 依赖与部署

新增 base64 0.22.1（MIT / Apache-2.0，读取 JWT exp 用于缓存期限）、opus2 0.4.0（MIT / Apache-2.0，Cargo 中别名 opus，bundled/static）及 libopus_sys 0.3.3（MIT；内嵌 libopus 为 BSD-3-Clause）。均与 GPL-3.0-only 兼容；许可证见 THIRD-PARTY.md 与 `licenses/libopus-COPYING.txt`。

初期试验的 opus / audiopus_sys 组合因 RUSTSEC-2026-0150 被依赖检查拦截，已移除，未用于交付。`.cargo/config.toml` 的 `+crt-static` 保持不变；打包脚本继续检查 PE 导入表，确认没有动态 VC 运行时依赖。

构建命令：

```powershell
pwsh -NoProfile -File scripts/package.ps1 -Suffix doubao-asr -TargetDir target/doubao-asr
```

`-TargetDir` 为本次新增的可选构建目录，默认行为仍为 target；用于绕开正在运行的旧版 release 文件占用。测试包沿用 ADR 0065：打包日 2027-01-01，到期日 2027-01-11，到期次日起弹窗后退出，不删除配置。没有发布 GitHub Release、生成更新清单或推送代码。

本地交付：

| 产物 | 字节 | 与现有 v1.3.4 本地包比较 |
| --- | ---: | ---: |
| `dist/airsnip-v1.3.4-win-x64-doubao-asr/airsnip.exe` | 3897856（3.72 MiB） | 原 exe 3256320，增加 641536 |
| `dist/airsnip-v1.3.4-win-x64-doubao-asr.zip` | 1870027（1.78 MiB） | 原 zip 1618683，增加 251344 |

差值包含新功能、依赖与测试包标识，不是单独 Opus 库大小。exe 低于打包脚本 5 MiB 上限，图标检查通过；PE 导入表只有 Windows 系统 DLL，无动态 VC / Opus DLL 依赖。

- exe SHA-256：`5b7e6c810b9b70e94122da90b0b80a51023c5950e02a766c34c770c63f09fa25`。
- zip SHA-256：`193a8315aed888ac9d8b15a891ab642d16149dbec00fcb8ee797b6b9f0b2f4e0`。

## 6. 人工验收清单与已知限制

- [ ] 退出当前旧版，启动独立测试包；设置 → 通用选择豆包，验证首次确认、拒绝后不录音和不建连。
- [ ] vivo → 豆包 → vivo 三轮；按右 Alt 开始 / 停止，检查当前轮不随设置变更切换。
- [ ] 用户主动说中文、中英混说、短促尾音，检查预览、标点、最终输入及仅提交一次，记录首字和真实语音收尾延迟。
- [ ] 说一句、停顿、继续说，验证多 VAD 段不会丢字或重复；连续长语音与服务端提前结束另行记录。
- [ ] 自动提交关闭、无焦点结果窗、主动语音翻译；翻译失败不重复提交。
- [ ] 四语界面、静音、离线、取消、设备拔出、token 失败和停止超时；失败后需要手动换渠道重新录音。
- [ ] 实际 GUI 的完整待机 / 识别 / 清理内存及 CPU，所有相关进程与残留线程 / 句柄。

**多 VAD 段的真实非静音协议仍未确认。** 当前接受累计扩展或重复的明确最终快照；若后续 final 不包含已确认前文则明确报分段错误，不猜测拼接、静默覆盖或提交部分结果。后续出现不同 interim 时立即废弃旧 final，缺少新最终标记则失败。该保守行为不等于 ASR-CH-007 的多段验收已通过。

当前没有用户主动提供并允许上传的真实语音样本，也没有操作用户麦克风完成实测。提交前必须由用户运行、确认效果；本记录不能替代端到端验收。
