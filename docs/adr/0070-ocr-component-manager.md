# ADR 0070：OCR 组件清单与安全安装

## 状态

已采纳，作为 ADR 0069 Phase 2 的基础实现。

## 决策

- OCR 组件独立于主程序，清单使用独立 Ed25519 公钥和固定规范化载荷签名。
- 客户端先验签，再验证组件名、版本、SHA-256、Apache-2.0 模型许可及禁止 lite / Indra 的白名单。
- Zip 解包拒绝绝对路径、父目录、盘符/ADS、符号链接、文件数量和总大小超限。
- 安装先写入同级临时目录，校验并解包成功后原子切换版本目录与 `current` 指针；失败不改变当前版本。
- DLL、模型、许可证和组件私钥不进入主程序仓库，真实来源、哈希和许可证原件在组件证据收口后登记。

## 实现状态

`src/component/` 已提供清单结构、验签/白名单、安全 Zip 解包、HTTPS 流式下载（允许 HTTPS 重定向、禁止降到 HTTP、大小上限、可取消）、版本目录原子安装 / 回滚与失败恢复 API；`production()` 与设置面板组件管理页接入，与 `OcrService` 共享忙标志，打开设置只读本地状态与落盘许可证信息，所有联网操作仅在用户点击后后台执行。验收材料固定使用 `RapidOCRLite-SDK-win_amd64-5.0.0a18.zip` 内的 `include/rapidocrlite/rapidocrlite.h`（SHA-256 `c951b88c47dff0dd3537edcfb24baddd3eea05453f4617445a29aea85b3abd1`）作为 ABI 权威；同 tag 的独立 raw GitHub 头文件哈希不同，不参与验证。正式发布公钥、组件 Release 分发与密钥轮换见 ADR 0077；OCR 组件仍不打包进主程序，按需从独立 Release 资产下载。
