# ADR 0081：可手动选择的豆包输入法 ASR 渠道

- 状态：已接受（用户确认需求 0.1，2027-01-01）
- 关联：ADR 0080、ADR 0047、ASR-CH-001～010；完整验收见 `docs/requirements/doubao-asr/requirements.md`。

## 决策

1. `[speech] provider` 为 vivo/doubao，缺失/未知/类型错误回落 vivo；保留旧 consent 与 vivo 配置，豆包 consent/did/超时独立保存且逐字段容错。
2. 设置只更新下一轮；宿主保存本轮配置快照，工作线程按快照路由，不跨渠道重发。禁用仍取消全部资源。
3. 豆包只实现用户提供 `pc_asr.py` 的方案 B：匿名 token → StartTask/StartSession → TaskRequest 裸 Opus → FinishSession。不引入 SDK/Android/外部进程。兼容协议字段不表述为 Windows 真实设备信息，did 为本地随机值。
4. Opus 使用 `opus2` 0.4（MIT/Apache-2.0）与 `libopus_sys` 0.3（MIT、bundled/static）。原生 libopus 为 BSD-3-Clause，均与 GPL-3.0-only 兼容，完整原生库声明随 THIRD-PARTY.md 打包。仅会话内创建编码器，16 kHz mono、VoIP、16 kbps CBR、40 ms，输出固定 80 字节，不截断超长包；尾帧补静音，再发送一个静音帧冲刷编码器前瞻延迟。静态 MSVC CRT 保持不变。初选 audiopus_sys 因 RUSTSEC-2026-0150 停止维护公告已移除，不豁免该公告。
5. token 原样透传，仅进程内缓存；读取 exp 仅用于保守刷新调度，不作鉴权或验签替代；剩余 >600 秒才复用，异常时不缓存。无空闲定时任务。
6. 请求/响应均有界；错误只保留本地摘要和数字码，第三方错误文本不可出日志或 UI。独立同意是 token/连接/录音的前置条件。
7. 最终文本需明确最终标记，结束需 SessionFinished；不得把 interim 当终稿。多 VAD 段语义没有足够来源证据时失败关闭，不静默覆盖或猜测拼接，记录真实验证结论后再扩展。
8. 只在识别期间创建可取消且带截止时间的网络、采集与编码资源；停止后先释放采集并发送尾音，再结束会话，取消不提交。

## 验证与后果

增加静态 libopus 包体，必须构建实测；空闲与活动内存、残留线程/进程不能靠代码推断。
真实服务可用性和多段累计规则必须独立验收；参考脚本跑通过不代表本项目已验收。
保留 vivo 作为用户手动选择的渠道，失败不自动回退。

2027-01-01 真实全零静音验证发现：来源材料命名为 session_id 的响应字段 2 在 TaskStarted、SessionStarted、每个结果和 SessionFinished 间均变化，不能作为整轮固定标识。客户端以本轮独占 WebSocket + 固定 task_id 归属响应，以宿主本地会话号拒绝旧回调；字段 2 只作为响应标识解析，不因变化丢弃有效结果。该核实不改变一轮一连接、一 task_id 的约束。

同日静音验证观察到：心跳 JSON 为 results:null，必须忽略；静音收尾为 results:[] 且 extra.lastpkt_latency 为数字，随后 SessionFinished。两者均没有可提交的终稿。仅当已见该空收尾、整轮无文字且收到 SessionFinished 时提示无语音；已有 interim 却无明确终稿仍失败，不把心跳、空数组或单独结束事件伪造成最终文字。
