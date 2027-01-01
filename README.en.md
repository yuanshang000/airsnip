<div align="center">

# AirSnip

### Lightweight native Windows screenshot, annotation and OCR tool

**Pure CPU rendering, portable single executable; screenshot annotation, re-editing, long screenshots, pin-to-screen, OCR, online translation and voice input.**

<p align="center">
  <a href="https://github.com/yuanshang000/airsnip/releases"><img alt="Version" src="https://img.shields.io/github/v/release/yuanshang000/airsnip?label=version&color=blue"></a>
  <a href="https://github.com/yuanshang000/airsnip/releases"><img alt="Platform" src="https://img.shields.io/badge/platform-Windows%2010%2B-lightgrey.svg"></a>
  <a href="https://github.com/yuanshang000/airsnip"><img alt="Repository" src="https://img.shields.io/badge/github-yuanshang000%2Fairsnip-181717"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-GPL--3.0--only-blue.svg"></a>
  <img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-dea584.svg">
</p>

[中文](README.md) · **English**

[Download & Install](#download--install) · [Features](#features) · [Shortcuts](#shortcuts) · [Privacy & Network](#privacy--network) · [FAQ](#faq) · [Build & Development](#build--development)

</div>

## About this fork

This repository is a fork of [bd-dxg/airsnip](https://github.com/bd-dxg/airsnip), maintained by **源殇** (GitHub: [yuanshang000](https://github.com/yuanshang000)). Repository: <https://github.com/yuanshang000/airsnip>.

This project is licensed under **GPL-3.0-only**. Copyright and credit for the original project and its contributors remain with their respective authors; modifications in this branch are the responsibility of the current maintainer. See [NOTICE](NOTICE) for full attribution and modification notes.

## Features

### Capture & annotation
- `F1` freezes the screen and starts a selection; eight-way resizing, arrow-key 1 px nudges, `Shift` 5 px steps
- **Window snapping**: hover highlights a window and click selects the whole window; scroll to drill down to UI controls
- **11 annotation tools**: rectangle, arrow (straight / curved), text, highlight, Gaussian blur, spotlight, number / badge, line, ellipse, freehand, watermark
- Line styles, gradients, rounded corners and fills; change color, width, font size and opacity of selected objects
- 100-step undo / redo; `Del` / `Backspace` deletes only the selected annotation
- `Ctrl` + drag duplicates annotations; pin re-editing shows on-screen hints at the bottom-left

### Output & long screenshots
- `Enter` copies to the clipboard; `Alt+S` quick-saves using the path template; `Ctrl+S` saves as (PNG / JPEG / WebP)
- `F3` pins a selection or result to the screen with move, resize, opacity and re-editing
- `S` starts a manual-scroll long screenshot with fixed header/footer handling and last-segment undo on failure

### OCR & translation
- Toolbar offers **OCR** and **Translate** actions after selection; `T` triggers OCR by default
- OCR runs locally through an external **RapidOCRLite + PP-OCRv6** component; models are not statically bundled into the executable
- Source text and translation appear in a shared borderless result window with source editing, retry, copy, target-language switching, always-on-top, dragging and resizing
- Translation is **optional** and only sends OCR text when you explicitly trigger it; supports Google GTX, Bing, OpenAI-compatible endpoints, custom REST providers, Bilibili Index-Translate (no API key required, with connection test), and Doubao
- Doubao text translation needs no login or key and is independent of the ASR provider. It offers 31 target languages (one Chinese option; Traditional Chinese targets are unsupported), splits long text automatically, and returns a result only when every batch succeeds. Text is sent to Doubao online; failures do not forward it to another provider.
- Screenshot translation offers "local OCR + text translation" or "Index-Translate native image translation": the latter skips local OCR and **shows a confirmation dialog with the target URL before every image upload**; cancelling or declining sends nothing
- API keys are encrypted with Windows DPAPI, never stored in plain text in config and never logged

### Voice input
- Native Rust engine: WASAPI microphone capture + selectable vivo / Doubao IME online speech recognition over WebSocket; no WebView2 / Web Speech API and no resident browser or audio device
- **Toggle mode by default** (press once to start, press again to stop)
- Default hotkey `Right Alt`; can be changed to a key combination or a single pure modifier such as right `Alt`
- Recognized text is injected into the focused app via `SendInput`; when no focus is available it can show a no-focus floating window or copy to the clipboard
- Speech translation falls back to Bilibili Index-Translate with default settings (no API key) when Google GTX is the selected provider and the request fails; other providers are unchanged
- Settings → General selects the recognition provider; existing configurations keep vivo. Each provider requires separate privacy consent, and audio is sent only to the provider selected at the start of that round. On failure, switch manually and record again; there is no automatic ASR fallback
- Optional config: `[speech] provider` selects `vivo` / `doubao`, and `input_device` selects the input device. `[speech.vivo]` tunes punctuation, Chinese digit conversion and timeouts; `[speech.doubao]` stores separate consent, a random anonymous identity and timeouts. Doubao tokens stay in process memory; no extra runtime installation is needed

### Settings & polish
- Custom-drawn settings window with light / dark / system theme and UI scaling
- All shortcuts are rebindable with conflict detection; keyboard and mouse side buttons supported
- Per-item toolbar visibility; save path template with live preview and overwrite policy
- UI languages: Simplified Chinese, Traditional Chinese, English, Japanese
- Portable config: uses `config.toml` next to the executable when writable, otherwise falls back to `%APPDATA%\airsnip\config.toml`

## Privacy & network

- **Screenshots and annotation are processed entirely locally**; no screenshots are uploaded and there is no telemetry.
- **Update checks**: the app can check for updates on startup according to settings; disable under Settings → About.
- **OCR**: component downloads are user-initiated; once installed, recognition runs locally without uploading images. The OCR component package is not included in this repository and must be installed separately.
- **Translation**: text is sent only when you explicitly translate; if you use Index-Translate native image translation, a confirmation dialog showing the target URL appears before every screenshot upload, and declining or cancelling sends nothing; check each provider's privacy policy.
- **Voice input**: offers vivo or Doubao IME online recognition. It requires network access and **audio is sent to the selected online recognition service — it is not offline or local recognition**. The feature is off by default and requires separate consent for each provider. Logs never include full audio or recognized text.
- Screenshots and translation API keys are never written to logs; long-screenshot logs go to `%TEMP%\airsnip\` by default and can be deleted at any time.

## Download & install

### Download

Get the latest release from GitHub Releases:

- Repository: <https://github.com/yuanshang000/airsnip>
- Releases: <https://github.com/yuanshang000/airsnip/releases>
- Issues: <https://github.com/yuanshang000/airsnip/issues>

> Release builds are currently unsigned, so Windows SmartScreen may show "Windows protected your PC"; choose "More info" → "Run anyway".
>
> Auto-update relies on an Ed25519-signed manifest published by the release workflow. If you publish your own builds, generate your own update key with `cargo run --example update-keygen`, replace the public key in `src/update/manifest.rs`, and configure the `UPDATE_KEY_HEX` repository secret.

### System requirements

- Windows 10 or later, 64-bit (x64)
- Windows 7 / 8 / 8.1 are not supported: the executable statically imports Windows 10+ APIs (`WaitOnAddress`, `GetDpiForMonitor`, `GetDpiForWindow`)
- Voice input requires a working Windows microphone (WASAPI) and network access; the WebView2 Runtime is no longer required

### Install & run

1. Download `airsnip-v*-win-x64.zip` and extract it anywhere
2. Run `airsnip.exe`: it starts with the highest available privilege for the current account (UAC prompt for administrators, normal privileges for standard users)
3. It stays in the notification area without a main window:
   - `F1` screenshot
   - `F3` pin
   - Left-click the tray icon for Settings, right-click for the menu
4. Config and components live next to the executable by default; delete the folder to uninstall. Autostart is managed via Task Scheduler.

### OCR component

The OCR engine (RapidOCRLite) and models (PP-OCRv6 tiny) are distributed as a separate component, not bundled in this repository. In **Settings → OCR → Components**, click check updates / download and install to fetch, verify and install it from the component release assets (`ocr-component-v5.0.0a18`), or place it manually:

```text
<exe directory>\components\ocr\<version>\
  rapidocrlite.dll
  det.onnx
  rec.onnx
  dict.txt
```

and make the contents of the sibling `current` file equal to the version folder name. See `docs/adr/0069-ocr-and-translation.md` and `docs/adr/0070-ocr-component-manager.md`.

## Quick start

1. Press `F1`: the screen freezes; drag to select an area. After release the selection is in move mode.
2. Pick a tool from the toolbar or press `1`–`9` / `0`; press `W` for the watermark tool.
3. `Enter` copies, `Ctrl+S` saves as, `Alt+S` quick-saves.
4. `F3` pins, `S` starts a long screenshot, `T` runs OCR.
5. To use voice input, enable it in Settings and accept the privacy notice, then press `Right Alt` to start/stop.

## Shortcuts

In the capture overlay:

| Key | Action |
|---|---|
| `Enter` / `Ctrl+C` / double-click inside selection | Copy to clipboard and exit (can be changed to pin in Settings) |
| `Ctrl+S` | Save as |
| `Alt+S` | Quick save |
| `F3` | Pin to screen |
| `S` | Long screenshot |
| `F` | Select full screen |
| `R` | Reuse last region |
| `Shift+F1` | Capture again |
| `V` | Return to move-selection mode |
| `1`–`9`, `0` / `W` | Switch annotation tool / watermark |
| `T` | OCR (default hotkey, configurable) |
| `Ctrl+Z` / `Ctrl+Y`, `Ctrl+Shift+Z` | Undo / redo |
| `Del` / `Backspace` | Delete selected annotation |
| Arrow keys (`Shift` ×5) | Nudge selected object or selection |
| `Shift` + drag | Square / direction snap / axis lock / proportional resize |
| Mouse wheel | Adjust line width / blur strength / font size |
| `Esc` | Cancel current action / exit capture |

Global hotkeys default to `F1` capture, `F3` pin and `Right Alt` voice input, all configurable in Settings. Voice input accepts a single pure modifier such as right `Alt`.

## FAQ

<details>
<summary><strong>Does it need administrator privileges?</strong></summary>

The app runs with the highest available privilege for the current account. Administrators see a UAC prompt on first launch; standard users run with normal privileges and cannot capture windows of elevated applications.
</details>

<details>
<summary><strong>Are screenshots uploaded?</strong></summary>

Not by default. Capture, annotation, long screenshots and local OCR run on your machine. Only OCR text is sent when you explicitly use translation; if you choose Index-Translate native image translation, every screenshot upload requires confirmation with the target URL shown. Voice input requires network access and sends audio to a third-party online recognition service.
</details>

<details>
<summary><strong>Why does OCR show "not installed" or fail to download?</strong></summary>

The OCR component must be installed separately and is stored per executable directory (portable mode). Verify that the version folder pointed to by `components\ocr\current` contains `rapidocrlite.dll`, `det.onnx`, `rec.onnx` and `dict.txt`. If the built-in manifest URL is unavailable, place the component files manually or configure `AIRSNIP_OCR_MANIFEST_URL` / `[ocr] manifest_url`.
</details>

<details>
<summary><strong>Memory grows after enabling voice input?</strong></summary>

Voice input no longer keeps a WebView2 process group resident: when disabled, the speech host is not started at all; when enabled, idle only keeps a very light host thread with no microphone or network usage, and opens the microphone and WebSocket only while recognizing. See `docs/reports/speech-vivo-memory-report.md` for measurements.
</details>

<details>
<summary><strong>Does it run on Windows 7 / 8?</strong></summary>

No. The executable statically imports Windows 10 APIs (`WaitOnAddress`, `GetDpiForMonitor`, `GetDpiForWindow`), which the loader rejects on older systems.
</details>

<details>
<summary><strong>Multiple monitors and mixed DPI?</strong></summary>

Negative-coordinate multi-monitor layouts and Per-Monitor V2 DPI awareness are supported; real-device mixed-DPI coverage is still being improved, and feedback is welcome.
</details>

<details>
<summary><strong>Which UI languages are available?</strong></summary>

Simplified Chinese, Traditional Chinese, English and Japanese. The default follows the system language; change it under Settings → General → Language.
</details>

## Known limitations

- Windows 7 / 8 / 8.1 are not supported
- Exclusive fullscreen or DRM-protected content may capture as black
- Windows with translucent backgrounds cannot be stitched in long screenshots
- OCR / translation / voice input depend on external components or services; some providers require network access
- Release builds are currently not Authenticode-signed
- Multi-monitor mixed-DPI scenarios lack real-device verification

## Build & development

```powershell
cargo check                    # compile check
cargo run                      # development build (does not self-elevate)
cargo build --release          # release build
cargo test                     # unit tests (--ignored = manual integration tests)
cargo fmt --check              # formatting check
cargo deny check               # dependency license / advisory / source checks
pwsh scripts/package.ps1       # package into dist\
pwsh scripts/gen-latest-json.ps1 -Notes "release notes"  # build and sign latest.json
```

Tech stack: Rust 1.98 (edition 2024), windows-rs 0.62, tiny-skia 0.12, DirectWrite, serde / toml, png / jpeg-encoder / image-webp, cpal 0.18 (WASAPI), tungstenite 0.30 + native-tls (WebSocket / Schannel). The MSVC runtime is statically linked, so the executable does not need the VC++ Redistributable.

Further docs:

- `screenshot-tool-PRD.md` — requirements and technical design
- `docs/adr/` — architecture decision records
- `docs/release-notes/` — release notes
- `docs/reports/` — speech feasibility and implementation verification reports
- `AGENTS.md` — development conventions and module layout
- `THIRD-PARTY.md` — third-party notices

## License & attribution

Licensed under [GPL-3.0-only](LICENSE). All source files carry SPDX identifiers.

- Original project: AirSnip, <https://github.com/bd-dxg/airsnip>; copyright belongs to the original author and contributors
- This fork: <https://github.com/yuanshang000/airsnip>; maintained by 源殇 (yuanshang000)
- Modification notes and full attribution: [NOTICE](NOTICE)

Under GPL-3.0 you may copy, modify and redistribute this program, provided copyright and license notices are preserved and derivative works are released under the same license.
