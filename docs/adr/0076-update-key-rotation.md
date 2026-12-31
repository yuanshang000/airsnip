# ADR 0076：更新签名密钥轮换（v1.3.0）

- 状态：已执行
- 日期：2026-12-31
- 相关：ADR 0018（自动更新）、ADR 0075（Index-Translate）

## 背景

v1.3.0 发布前检查发现，GitHub 仓库 `yuanshang000/airsnip` 没有任何 Actions Secrets，
本机也不存在与旧 `UPDATE_PUBKEY_HEX`（`690b09dd...`）匹配的更新签名私钥，且 v1.2.3 Release
没有上传任何安装包资产。`release.yml` 在生成 `latest.json` 前会强制校验 `UPDATE_KEY_HEX`，
缺失会直接失败。

## 决策

1. 使用仓库工具 `cargo run --example update-keygen` 生成新的 Ed25519 更新签名密钥对；
   私钥仅写入本机 `%USERPROFILE%\.airsnip\update.key` 并保存到 GitHub Actions Secret
   `UPDATE_KEY_HEX`，绝不入库、不进日志、不外传。
2. 将 `src/update/manifest.rs` 的 `UPDATE_PUBKEY_HEX` 更新为新公钥
   `4593638eb11cf69955f7834beb9855252e71365892978b56538b68624dc0e0c9`。
3. v1.3.0 起由 CI 使用新密钥签名 `latest.json`；后续版本沿用同一密钥，除非再次明确轮换。

## 后果

- 持有旧公钥的客户端（若存在）无法验证 v1.3.0 及之后的自动更新清单；v1.2.3 Release 没有
  安装包资产，实际影响可忽略。
- 维护者必须妥善备份 `%USERPROFILE%\.airsnip\update.key` 与 `UPDATE_KEY_HEX`；丢失后只能再次轮换公钥。
