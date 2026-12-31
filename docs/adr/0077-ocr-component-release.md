# ADR 0077：OCR 组件正式分发与签名公钥轮换

- 状态：已执行
- 日期：2026-12-31
- 相关：ADR 0069（OCR 与翻译）、ADR 0070（OCR 组件清单与安全安装）

## 背景

v1.3.0 发布后设置页「下载 OCR 组件」不可用，有两个原因：

1. 主程序 Release 只打包 exe / README / LICENSE / THIRD-PARTY，没有上传 OCR 组件包与
   `ocr-manifest.json`；内置地址还指向 `releases/latest/download/ocr-manifest.json`，返回 404。
2. GitHub Release 资产下载会 302 跳转到 `objects.githubusercontent.com`，而
   `src/component/http_client.rs` 使用 `WINHTTP_OPTION_REDIRECT_POLICY_NEVER` 禁止重定向，
   即使上传了清单和组件包也无法下载。
3. 内置 `OCR_COMPONENT_PUBKEY_HEX` 仍是验收测试公钥（`7f772f...`），私钥不在手边；
   按 ADR 0070「正式发布前建议重新生成独立生产密钥并轮换公钥」生成正式密钥。

## 决策

1. **组件独立 Release**：在仓库创建预发布 `ocr-component-v5.0.0a18`（标 `prerelease`，不参与
   GitHub `latest` 判定，不会影响应用自动更新），上传两个资产：
   - `airsnip-ocr-5.0.0a18.zip`：根目录包含 `rapidocrlite.dll`、`det.onnx`、`rec.onnx`、
     `dict.txt` 以及 RapidOCRLite / PaddleOCR / 模型许可证与 `SOURCES_AND_LICENSES.md`；
   - `ocr-manifest.json`：`format=1`、`component=ocr`、`version=5.0.0a18`、`engine=RapidOCR`，
     模型条目 `ppocrv6-det` / `ppocrv6-rec` / `ppocrv6-dict`（`Apache-2.0`，含实际 SHA-256），
     `package_url` 指向该组件 Release 的 zip 资产，并附带 Ed25519 签名。
2. **固定清单地址**：`OcrSettings::manifest_url()` 默认地址改为
   `https://github.com/yuanshang000/airsnip/releases/download/ocr-component-v5.0.0a18/ocr-manifest.json`，
   后续应用版本发布不依赖把组件二进制再打进每个应用 Release；用户仍可通过
   `AIRSNIP_OCR_MANIFEST_URL` 或 `[ocr] manifest_url` 覆盖。
3. **允许 HTTPS 重定向**：组件 HTTP 客户端改用
   `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP`，允许 GitHub 的 HTTPS 302 跳转，
   仍禁止 HTTPS 降级到 HTTP；清单验签、包 SHA-256 校验、安全解包与大小上限不变。
4. **密钥轮换**：生成新的 OCR 组件 Ed25519 密钥对，私钥保存在本机
   `%USERPROFILE%\.airsnip\ocr-component.key` 与 GitHub Actions Secret `OCR_COMPONENT_KEY_HEX`，
   绝不入库 / 日志 / 外传；`OCR_COMPONENT_PUBKEY_HEX` 更新为新公钥
   `782276fe824603b14aaea55ae58cb2053a042aa64024a3117225b66950b4674a`。

## 后果

- v1.3.1 起，用户无需手动复制组件目录：设置 → OCR 识别 → 组件 → 检查更新 / 下载并安装即可。
- 组件仍不打包进主程序 zip，OCR 引擎只在首次识别时动态加载，保持按需下载、按需加载的约束。
- 旧版客户端（内置旧验收公钥）无法验证新清单，需要升级到 v1.3.1；v1.3.0 到 v1.3.1 的自动更新仍使用 ADR 0076 的更新签名公钥，不受影响。
- 维护者必须备份 `ocr-component.key` 与 `OCR_COMPONENT_KEY_HEX`；后续更新 OCR 组件版本时沿用该公钥，另建
  组件 Release 并更新 `manifest_url()` 中的固定标签。
