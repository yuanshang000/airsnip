# 豆包 ASR 与文本翻译归档

- 日期：2027-01-01。
- 用户在收到本地测试包和验证报告后，明确要求将本轮改动存档并上传 GitHub 的 master 分支；本次按该要求直接提交现有 master，不另建功能分支或 PR。
- 归档范围：可手动选择的豆包 ASR（ADR 0081）、独立豆包文本翻译（ADR 0082）、四语设置与入口、配置兼容、离线和获授权的真实接口测试、依赖许可及本地打包支持。
- 验收状态：上传归档不代表所有人工验收已通过。真实语音、多 VAD 段、Windows 桌面三类翻译入口、保存重启及 GUI 待机资源仍以两份验证报告中的待验收清单为准。

## 验证依据

- ASR：`docs/reports/speech-doubao-verification.md`。真实连接测试仅发送程序生成的静音，不替代实际语音验收。
- 翻译：`docs/reports/doubao-translate-verification.md`。获单独授权的合成短句与长文真实接口检查通过，限流与部分异常仅由离线模拟覆盖。
- 本地全量离线测试、编译、格式和四语扫描通过。依赖检查基于已有 RustSec 数据库通过；最近一次在线刷新失败的限制已记录。

## 本地归档产物

- 联合测试包：`dist/airsnip-v1.3.4-win-x64-doubao-translate.zip`。
- 启动文件：`dist/airsnip-v1.3.4-win-x64-doubao-translate/airsnip.exe`。
- ZIP SHA-256：`5fe2283d3423e3ab4c4bdec8131055e86d22eb26c3ba0420e73f17787f483165`。
- EXE SHA-256：`c79344ddb3672bf0993fbc852542387585ac5f34465e9d820f2b549d6b5e4129`。
- 测试包有效至 2027-01-11；打包产物按仓库规则保留在被忽略的 dist 目录，不纳入 Git 源码提交。本次不创建 Release、不推送发布标签，也不上传自动更新清单。
