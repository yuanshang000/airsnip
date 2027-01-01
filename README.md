<div align="center">

# AirSnip（轻截）

### 轻量原生 Windows 截图、标注与 OCR 工具

**纯 CPU 渲染，绿色便携单文件；支持截图标注、二次编辑、长截图、贴图、OCR 识别、在线翻译与语音输入。**

<p align="center">
  <a href="https://github.com/yuanshang000/airsnip/releases"><img alt="Version" src="https://img.shields.io/github/v/release/yuanshang000/airsnip?label=version&color=blue"></a>
  <a href="https://github.com/yuanshang000/airsnip/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2B-lightgrey.svg"></a>
  <a href="https://github.com/yuanshang000/airsnip"><img alt="Repository" src="https://img.shields.io/badge/github-yuanshang000%2Fairsnip-181717"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg"></a>
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-dea584.svg">
</p>

**中文** · [English](README.en.md)

[下载与安装](#下载与安装) · [功能](#功能) · [快捷键](#快捷键) · [隐私与联网](#隐私与联网) · [常见问题](#常见问题) · [构建与开发](#构建与开发)

</div>

## 项目说明

本仓库是 [bd-dxg/airsnip](https://github.com/bd-dxg/airsnip) 的二次开发分支，当前维护者为 **源殇**（GitHub：[yuanshang000](https://github.com/yuanshang000)），仓库地址：<https://github.com/yuanshang000/airsnip>。

本项目遵循 **GPL-3.0-only** 许可证。原项目的作者、版权与历史贡献归原作者所有，二次开发部分及本分支的修改由当前维护者负责；完整署名与修改说明见 [NOTICE](NOTICE)。

## 功能

### 截图与标注
- `F1` 冻结屏幕并框选，支持八向缩放、方向键 1px 微调、`Shift` 5px 微调
- **窗口吸附**：无选区时悬停高亮窗口，单击整窗选中；滚轮逐层下钻控件级捕捉
- **11 个标注工具**：矩形、箭头（直线 / 曲线）、文本、高亮、高斯模糊、聚光灯、序号 / 徽标、直线、椭圆、手绘、水印
- 支持线型、渐变、圆角、填充；选中后可改颜色、线宽、字号、透明度等
- 100 步撤销 / 重做，`Del` / `Backspace` 只删除选中的标注
- `Ctrl` 拖动标注可复制副本；贴图二次编辑带屏幕左下角操作提示

### 输出与长截图
- `Enter` 复制到剪贴板，`Alt+S` 按路径模板快速保存，`Ctrl+S` 另存为（PNG / JPEG / WebP）
- `F3` 将选区或结果贴到屏幕，支持拖动、缩放、透明度、二次编辑
- `S` 手动滚动长截图，自动处理固定页眉页脚，失败可撤销最后一段

### OCR 识别与翻译
- 框选后工具栏提供「识别 / 翻译」入口，`T` 可触发 OCR
- 使用外部 **RapidOCRLite + PP-OCRv6** 组件在本地执行 OCR，主程序不静态内置模型
- 原文与译文在统一的无边框结果窗口中展示，支持编辑原文、重试、复制、目标语言切换、置顶、拖动与缩放
- 翻译为**可选功能**，默认仅发送 OCR 文本；支持 Google GTX、Bing、OpenAI 兼容接口、自定义 REST、Bilibili Index-Translate（无需 API Key，可测试连接）与豆包
- 豆包翻译免登录、免密钥，与语音识别渠道独立；支持 31 种目标语言（中文只列一个选项，不支持繁体目标），长文自动分段、全部成功后提交，失败不自动转发其他渠道；使用时文本发送到豆包在线服务
- 截图翻译可选「本地 OCR + 文本翻译」或「Index-Translate 原生图片翻译」：后者不调用本地 OCR，**每次上传截图前都会弹窗确认并显示目标地址**，取消或拒绝不会发送图片
- API Key 使用 Windows DPAPI 加密保存，不写入明文配置、不写日志

### 全局划词翻译
- 在任意应用中选中文本后，选区右下角会出现一个很小的粉色圆点（默认直径 10，可在设置中改大小与颜色）；**只有点击圆点**才会翻译，选中本身不会发送文本
- 点击后弹出类似沉浸式翻译的紧凑无边框悬浮卡片：圆角浅阴影、粉色翻译图标与当前引擎名、原文 / 译文分区、朗读与复制、固定、更多菜单（重新翻译 / 切换引擎 / 打开设置 / 关闭）与设置按钮
- 宽度 380 逻辑像素，高度随内容自动适应，最高不超过当前显示器工作区的 60%，超出后内容区滚动；翻译完成后自动重算尺寸并避开选中文本（优先下方，不足则上方 / 两侧，并夹进当前显示器工作区）
- 默认未固定：点击弹窗内部不关闭，点击外部（其他应用 / 桌面）或按 `Esc` 自动关闭；点击固定按钮后保持显示，取消固定恢复自动关闭；新划词会替换旧弹窗，始终只复用一个弹窗窗口
- 支持译文拖选与 `Ctrl+C`、Windows 内置 SAPI 朗读；复用现有 Provider（Google GTX / Bing / OpenAI 兼容 / 自定义 REST / Bilibili Index-Translate / 豆包）与配置，不新增 WebView2、不调用 OCR
- 支持拖动框选、双击选词与 `Shift+方向键` / `Ctrl+A` 兼容触发；右键、超时自动隐藏小圆点
- 兼容 Chrome / Edge / 记事本 / Office 以及 Electron / WebView 页面（如 Kettu）；排除进程不显示小圆点，密码框不采集；默认不读剪贴板，UIA 不支持的应用可在设置中显式开启「剪贴板兼容模式」
- 设置 →「划词翻译」可调开关、圆点大小 / 颜色、自动隐藏时间、文本长度限制、目标语言、结果置顶 / 自动复制与排除进程；配置项为 `[selection_translate]`

### 语音输入
- 纯 Rust 原生引擎：WASAPI 麦克风采集 + vivo / 豆包输入法在线语音识别（WebSocket），不再依赖 WebView2 / Web Speech API，也不常驻浏览器或音频设备
- 默认**按一下开始、再按一下停止**（切换式）
- 默认快捷键 `右 Alt`，可改为组合键或单个纯修饰键（例如右 `Alt`）
- 识别结果通过 `SendInput` 写入当前焦点应用；无可用焦点时可显示无焦点悬浮窗或复制到剪贴板
- 语音翻译在翻译 Provider 为 Google GTX 且请求失败时，自动改用 Bilibili Index-Translate 默认配置重试一次（不带 API Key）；其它 Provider 保持原样
- 设置 → 通用可手动选择识别渠道；旧配置继续使用 vivo。各渠道独立确认在线识别隐私说明，音频只发送至本轮选定渠道；失败后手动切换并重新录音，不自动回退
- 可选配置：`[speech] provider` 为 `vivo` / `doubao`，`input_device` 指定输入设备；`[speech.vivo]` 调整标点、中文数字转换与超时，`[speech.doubao]` 保存独立同意、随机匿名标识与超时。豆包 token 仅在进程内缓存，无需安装额外运行环境

### 设置与体验
- 自绘设置面板，支持浅色 / 深色主题、跟随系统、界面缩放
- 全部快捷键可改并检测冲突；支持键盘与鼠标侧键
- 工具栏逐项显隐；保存路径模板、实时预览、同名策略
- 界面语言：简体中文 / 繁體中文 / English / 日本語
- 便携配置：优先使用 exe 同目录的 `config.toml`，目录不可写时回退 `%APPDATA%\airsnip\config.toml`

## 隐私与联网

- **截图与标注全程本地完成**，不上传截图、无遥测。
- **自动更新检查**：按配置在启动后检查版本更新，可在设置 → 关于中关闭。
- **OCR**：组件下载由用户主动点击触发；安装后识别在本地运行，模型不联网上传图片。OCR 组件包不在本仓库内，需要单独安装。
- **翻译**：仅在用户主动触发翻译时发送文本；若使用 Index-Translate 原生图片翻译，每次上传截图前都会弹窗确认并明确显示目标地址，拒绝或取消不会发送图片。不同 Provider 的隐私策略请以对应服务为准。
- **划词翻译**：选中文本时不会自动发送；只有点击小圆点后才把选中文本发给所选翻译服务。密码框与排除进程不采集，默认不读写剪贴板；日志不记录选中文本或译文。
- **语音输入**：可选择 vivo 或豆包输入法在线识别服务。启用后需要联网，**音频会发送至用户选定的在线识别服务，并非离线或本地识别**；该功能默认关闭，各渠道首次使用需独立确认。日志不记录完整音频内容或识别文本。
- 截图、翻译 API Key 等敏感内容不会写入日志；长截图日志默认写入 `%TEMP%\airsnip\`，可随时删除。

## 下载与安装

### 下载

从 GitHub Releases 获取最新版本：

- 仓库：<https://github.com/yuanshang000/airsnip>
- Releases：<https://github.com/yuanshang000/airsnip/releases>
- Issues：<https://github.com/yuanshang000/airsnip/issues>

> 当前发布包未做代码签名，Windows SmartScreen 可能提示「已保护你的电脑」；选择「更多信息」→「仍要运行」即可。
>
> 自动更新依赖仓库发布流程中的 Ed25519 签名清单；如果你要发布自己的版本，请先用 `cargo run --example update-keygen` 生成自己的更新密钥，替换 `src/update/manifest.rs` 中的公钥，并在仓库 Secrets 配置 `UPDATE_KEY_HEX`。

### 系统要求

- Windows 10 及以上，64 位（x64）
- Windows 7 / 8 / 8.1 无法运行：程序静态导入了 Windows 10 之前不存在的系统 API（`WaitOnAddress`、`GetDpiForMonitor`、`GetDpiForWindow`）
- 语音输入需要可用的 Windows 麦克风（WASAPI）与网络连接，不再需要 WebView2 Runtime

### 安装与运行

1. 下载 `airsnip-v*-win-x64.zip` 并解压到任意目录
2. 双击 `airsnip.exe`：按当前账户最高可达权限运行（管理员账户触发 UAC，标准账户普通权限运行）
3. 启动后托盘常驻（无主窗口）：
   - `F1` 截图
   - `F3` 贴图
   - 左键托盘图标打开设置，右键打开菜单
4. 配置与组件默认跟随 exe 所在目录，删除 exe 即可卸载；自启通过任务计划管理

### OCR 组件

OCR 引擎（RapidOCRLite）与模型（PP-OCRv6 tiny）作为独立组件分发，不内置于本仓库。在「设置 → OCR识别 → 组件」中点击检查更新 / 下载并安装，即可从组件 Release 资产（`ocr-component-v5.0.0a18`）自动下载、验签并安装；也可手动放置到：

```text
<exe 所在目录>\components\ocr\<版本>\
  rapidocrlite.dll
  det.onnx
  rec.onnx
  dict.txt
```

并让同目录下的 `current` 文件内容为对应版本号。详见 `docs/adr/0069-ocr-and-translation.md` 与 `docs/adr/0070-ocr-component-manager.md`。

## 快速上手

1. 按 `F1`：屏幕冻结，拖动框选区域；松手后默认处于移动选区态
2. 点击工具栏工具或按数字键 `1`–`9` / `0` 切换标注工具，`W` 切换水印
3. `Enter` 复制，`Ctrl+S` 另存为，`Alt+S` 快速保存
4. 按 `F3` 贴图，按 `S` 开始长截图，按 `T` 进行 OCR 识别
5. 需要语音输入时，在设置中开启并同意隐私说明，然后按 `右 Alt` 开始 / 停止
6. 在任意应用选中文字，点击选区旁的粉色小圆点即可划词翻译（可在设置 →「划词翻译」中关闭或调整）

## 快捷键

截图覆盖层：

| 按键 | 动作 |
|---|---|
| `Enter` / `Ctrl+C` / 选区内双击 | 复制到剪贴板并退出（可在设置中改为贴到屏幕） |
| `Ctrl+S` | 另存为 |
| `Alt+S` | 快速保存 |
| `F3` | 贴到屏幕 |
| `S` | 长截图 |
| `F` | 全屏选择 |
| `R` | 复用上次区域 |
| `Shift+F1` | 再次截图 |
| `V` | 回到移动选区态 |
| `1`–`9`、`0` / `W` | 切换标注工具 / 水印 |
| `T` | OCR 识别（默认热键，可在设置中修改） |
| `Ctrl+Z` / `Ctrl+Y`、`Ctrl+Shift+Z` | 撤销 / 重做 |
| `Del` / `Backspace` | 删除选中的标注 |
| 方向键（`Shift` ×5） | 微调选中对象或选区 |
| `Shift` + 拖动 | 正方形 / 方向吸附 / 轴向锁定 / 等比缩放 |
| 滚轮 | 调整线宽 / 模糊强度 / 字号 |
| `Esc` | 取消当前操作 / 退出截图 |

全局热键默认 `F1` 截图、`F3` 贴图、`右 Alt` 语音输入，均可在设置面板修改。语音输入支持单个纯修饰键（如右 `Alt`）。

## 常见问题

<details>
<summary><strong>需要管理员权限吗？</strong></summary>

程序按当前账户最高可达权限运行。管理员账户首次运行会弹 UAC；标准账户以普通权限运行，无法截取以管理员身份运行的程序窗口。
</details>

<details>
<summary><strong>截图会上传吗？</strong></summary>

默认不会。截图、标注、长截图与本地 OCR 识别都在本机完成。只有你主动使用翻译时会发送 OCR 文本；若选择 Index-Translate 原生图片翻译，每次上传截图前都会弹窗确认并显示目标地址。语音输入需联网并会把音频发送到第三方在线识别服务。
</details>

<details>
<summary><strong>为什么 OCR 显示未安装或下载失败？</strong></summary>

OCR 组件需要单独安装，且按 exe 所在目录存放（便携模式）。请确认 `components\ocr\current` 指向的版本目录中包含 `rapidocrlite.dll`、`det.onnx`、`rec.onnx`、`dict.txt`。v1.3.1 起可在设置页在线下载安装；如网络受限，可手动放置组件文件或配置 `AIRSNIP_OCR_MANIFEST_URL` / `[ocr] manifest_url`。
</details>

<details>
<summary><strong>开启语音输入后内存变高？</strong></summary>

语音输入不再常驻 WebView2 进程组：默认关闭时完全不启动语音宿主；开启后空闲只保留极轻的宿主线程，不占用麦克风或网络，识别时才临时打开麦克风与 WebSocket 连接。实测数据见 `docs/reports/speech-vivo-memory-report.md`。
</details>

<details>
<summary><strong>Windows 7 / 8 能用吗？</strong></summary>

不能。程序静态导入了 Windows 10 才提供的系统 API（`WaitOnAddress`、`GetDpiForMonitor`、`GetDpiForWindow`），系统会在加载阶段拒绝运行。
</details>

<details>
<summary><strong>多显示器和混合 DPI？</strong></summary>

支持多显示器负坐标布局与 Per-Monitor V2 DPI 感知；混合 DPI 实机覆盖仍在完善中，遇到问题欢迎反馈。
</details>

<details>
<summary><strong>界面支持哪些语言？</strong></summary>

简体中文、繁體中文、English、日本語。默认跟随系统语言，也可以在设置 → 通用 → 语言中手动切换。
</details>

## 已知限制

- 不支持 Windows 7 / 8 / 8.1
- 独占全屏或 DRM 保护内容可能截到黑屏
- 背景半透明的窗口无法用于长截图拼接
- OCR / 翻译 / 语音输入依赖外部服务或组件，部分 Provider 需要网络
- 当前发布包未做 Authenticode 代码签名
- 多屏混合 DPI 场景尚缺实机验证

## 构建与开发

```powershell
cargo check                    # 编译检查
cargo run                      # 开发版（不主动提权）
cargo build --release          # 发布版
cargo test                     # 单元测试（--ignored 为需手动触发的集成测试）
cargo fmt --check              # 格式化检查
cargo deny check               # 依赖许可证 / 公告 / 来源检查
pwsh scripts/package.ps1       # 打包到 dist\
pwsh scripts/gen-latest-json.ps1 -Notes "更新说明"  # 生成并签名 latest.json
```

技术栈：Rust 1.98（edition 2024）、windows-rs 0.62、tiny-skia 0.12、DirectWrite、serde / toml、png / jpeg-encoder / image-webp、cpal 0.18（WASAPI）、tungstenite 0.30 + native-tls（WebSocket / Schannel）。MSVC 运行时静态链接，exe 不依赖 VC++ Redistributable。

详细文档：

- `screenshot-tool-PRD.md`：需求与技术方案
- `docs/adr/`：架构决策记录
- `docs/release-notes/`：发布说明
- `docs/reports/`：语音输入可行性验证与实现验证报告
- `AGENTS.md`：开发约定与模块说明
- `THIRD-PARTY.md`：第三方组件声明

## 许可与署名

本项目以 [GPL-3.0-only](LICENSE) 授权，源文件均带有 SPDX 标识。

- 原项目：AirSnip，<https://github.com/bd-dxg/airsnip>，版权归原作者及贡献者所有
- 本分支：<https://github.com/yuanshang000/airsnip>，维护者：源殇（yuanshang000）
- 修改说明与完整署名见 [NOTICE](NOTICE)

你可以依据 GPL-3.0 复制、修改和再分发本程序，但需要保留版权与许可证声明，并以相同许可证开源衍生作品。
