# 第三方组件声明

AirSnip 自身以 **GPL-3.0-only** 发布。以下是随程序一同分发的第三方开源组件（共 229 个 crate，均由 crates.io 获取）。

所有组件均使用宽松许可证，与 GPL-3.0-only 兼容（无 GPL-2.0-only 等不兼容条款）。清单包含运行期与构建期依赖（如 `embed-resource`）。

自动校验：仓库根目录的 `deny.toml` + `cargo deny check`（许可证 / 安全公告 / 来源 / 重复版本），CI 与发布前均需通过。

## 按许可证分组

### (MIT OR Apache-2.0) AND IJG

- jpeg-encoder 0.7.1

### (MIT OR Apache-2.0) AND Unicode-3.0

- unicode-ident 1.0.27

### 0BSD OR MIT OR Apache-2.0

- adler2 2.0.1

### Apache-2.0

- cpal 0.18.2
- openssl 0.10.83
- zopfli 0.8.4

### Apache-2.0 OR MIT

- autocfg 1.5.2
- base64ct 1.8.3
- const-oid 0.9.6
- const-oid 0.10.3
- der 0.7.10
- ed25519 2.2.3
- equivalent 1.0.3
- fastrand 2.5.0
- idna_adapter 1.2.2
- indexmap 2.15.0
- pin-project-lite 0.2.19
- pkcs8 0.10.2
- signature 2.2.0
- simd_cesu8 1.2.1
- spki 0.7.3
- utf_types 1.0.0
- utf8_iter 1.1.0
- zeroize 1.9.2
- zeroize_derive 1.5.0

### Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT

- linux-raw-sys 0.12.1
- rustix 1.1.7
- wasi 0.11.1+wasi-snapshot-preview1

### Apache-2.0/MIT

- alsa 0.11.0

### BSD-2-Clause

- arrayref 0.3.9

### BSD-2-Clause OR MIT OR Apache-2.0

- mach2 0.6.0

### BSD-3-Clause

- curve25519-dalek 4.1.4
- ed25519-dalek 2.2.0
- subtle 2.6.1
- tiny-skia 0.12.0
- tiny-skia-path 0.12.0

### BSD-3-Clause OR MIT OR Apache-2.0

- num_enum 0.7.7
- num_enum_derive 0.7.7

### CC0-1.0 OR MIT-0 OR Apache-2.0

- constant_time_eq 0.6.2

### MIT

- alsa-sys 0.4.0
- block2 0.6.2
- bytes 1.12.2
- cfg_aliases 0.2.2
- data-encoding 2.12.0
- embed-resource 3.0.12
- generic-array 0.14.7
- libopus_sys 0.3.3
- nix 0.32.0
- objc2 0.6.5
- objc2-encode 4.1.0
- objc2-foundation 0.3.2
- openssl-sys 0.9.119
- schannel 0.1.31
- simd-adler32 0.3.10
- slab 0.4.12
- strict-num 0.1.1
- synstructure 0.14.0
- tokio 1.55.1
- vswhom 0.1.0
- vswhom-sys 0.1.3
- winnow 1.0.5
- winreg 0.56.0
- zip 9.10.1
- zmij 1.0.23

### MIT OR Apache-2.0

- adler32furious 0.1.2
- android_system_properties 0.1.7
- arrayvec 0.7.9
- base64 0.22.1
- bitflags 2.13.3
- block-buffer 0.10.4
- block-buffer 0.12.3
- bumpalo 3.20.4
- cc 1.16.0
- cfg-if 1.0.5
- chacha20 0.10.2
- cmake 0.1.58
- core-foundation 0.10.1
- core-foundation-sys 0.8.7
- cpufeatures 0.2.17
- cpufeatures 0.3.2
- crc32fast 1.5.6
- crossbeam-deque 0.8.8
- crossbeam-epoch 0.9.21
- crossbeam-utils 0.8.23
- crypto-common 0.1.7
- crypto-common 0.2.2
- dasp_sample 0.11.0
- digest 0.10.7
- digest 0.11.3
- displaydoc 0.2.7
- either 1.19.0
- errno 0.3.15
- fdeflate 0.3.7
- find-msvc-tools 0.1.18
- flate2 1.2.0
- form_urlencoded 1.2.3
- futures-core 0.3.34
- futures-task 0.3.34
- futures-util 0.3.34
- getrandom 0.2.17
- getrandom 0.4.4
- hashbrown 0.17.2
- http 1.6.0
- httparse 1.10.1
- hybrid-array 0.4.16
- idna 1.1.0
- image-webp 0.2.5
- itoa 1.0.19
- jni 0.22.5
- jni-macros 0.22.5
- jni-sys 0.4.1
- jni-sys 0.3.1
- jni-sys-macros 0.4.1
- jpeg-decoder 0.3.2
- js-sys 0.3.108
- libc 0.2.192
- log 0.4.35
- md-5 0.10.6
- native-tls 0.2.18
- ndk 0.9.0
- ndk-context 0.1.1
- ndk-sys 0.6.0+11769913
- num-derive 0.4.2
- num-traits 0.2.19
- once_cell 1.21.4
- openssl-macros 0.1.2
- openssl-probe 0.2.2
- percent-encoding 2.3.2
- pkg-config 0.3.34
- png 0.18.1
- proc-macro-crate 3.5.0
- proc-macro2 1.0.113
- quote 1.0.47
- rand 0.10.5
- rand_core 0.6.4
- rand_core 0.10.1
- rayon 1.12.0
- rayon-core 1.13.0
- rustc_version 0.4.1
- rustversion 1.0.23
- security-framework 3.7.0
- security-framework-sys 2.17.0
- semver 1.0.28
- serde 1.0.230
- serde_core 1.0.230
- serde_derive 1.0.230
- serde_json 1.0.157
- serde_spanned 1.1.3
- sha1 0.11.0
- sha2 0.10.9
- shlex 2.0.1
- simdutf8 0.1.5
- sirocco 0.4.3
- smallvec 1.16.8
- stable_deref_trait 1.2.1
- syn 2.0.119
- syn 3.0.12
- tempfile 3.27.0
- thiserror 2.0.27
- thiserror 1.0.69
- thiserror-impl 1.0.69
- thiserror-impl 2.0.27
- toml 1.2.3+spec-1.1.0
- toml_datetime 1.1.3+spec-1.1.0
- toml_edit 0.25.22+spec-1.1.0
- toml_parser 1.1.7+spec-1.1.0
- toml_writer 1.2.0+spec-1.1.0
- tungstenite 0.30.0
- typed-path 0.13.0
- typenum 1.20.1
- url 2.5.9
- wasm-bindgen 0.2.131
- wasm-bindgen-macro 0.2.131
- wasm-bindgen-macro-support 0.2.131
- wasm-bindgen-shared 0.2.131
- web-sys 0.3.108
- windows 0.62.2
- windows-collections 0.3.2
- windows-core 0.62.2
- windows-future 0.3.2
- windows-implement 0.60.2
- windows-interface 0.59.3
- windows-link 0.2.1
- windows-link 0.100.0
- windows-numerics 0.3.1
- windows-result 0.4.1
- windows-strings 0.5.1
- windows-sys 0.61.2
- windows-threading 0.2.1

### MIT OR Apache-2.0 OR BSD-1-Clause

- fiat-crypto 0.2.9

### MIT OR Apache-2.0 OR LGPL-2.1-or-later

- r-efi 7.2.0

### MIT OR Zlib OR Apache-2.0

- miniz_oxide 0.9.1
- miniz_oxide 0.8.9

### MIT/Apache-2.0

- coreaudio-rs 0.14.2
- curve25519-dalek-derive 0.1.1
- foreign-types 0.3.2
- foreign-types-shared 0.1.1
- opus2 0.4.0
- quick-error 2.0.1
- vcpkg 0.2.15
- version_check 0.9.5

### Unicode-3.0

- icu_collections 2.4.0
- icu_locale_core 2.4.0
- icu_normalizer 2.4.0
- icu_normalizer_data 2.4.0
- icu_properties 2.4.0
- icu_properties_data 2.4.0
- icu_provider 2.4.0
- litemap 0.8.3
- potential_utf 0.1.6
- tinystr 0.8.5
- writeable 0.6.4
- yoke 0.8.4
- yoke-derive 0.8.4
- zerofrom 0.1.8
- zerofrom-derive 0.1.8
- zerotrie 0.2.5
- zerovec 0.11.9
- zerovec-derive 0.11.7

### Unlicense OR MIT

- byteorder-lite 0.1.0
- memchr 2.8.4

### Zlib

- zlib-rs 0.6.10

### Zlib OR Apache-2.0 OR MIT

- bytemuck 1.25.2
- dispatch2 0.3.1
- objc2-audio-toolbox 0.3.2
- objc2-avf-audio 0.3.2
- objc2-core-audio 0.3.2
- objc2-core-audio-types 0.3.2
- objc2-core-foundation 0.3.2

## 许可证全文

- MIT: https://opensource.org/license/mit
- Apache-2.0: https://www.apache.org/licenses/LICENSE-2.0
- BSD-3-Clause: https://opensource.org/license/bsd-3-clause
- BSD-2-Clause: https://opensource.org/license/bsd-2-clause
- Zlib: https://opensource.org/license/zlib
- 0BSD: https://opensource.org/license/0bsd
- Unlicense: https://unlicense.org/
- Unicode-3.0: https://www.unicode.org/license.txt
- IJG: https://www.ijg.org/
- ISC: https://opensource.org/license/isc-license-txt
## 图标与美术资源

界面图标位于 `assets/icons/ui/`，统一取自 **Material Symbols**（Apache-2.0）；应用图标与 README 头图为项目自绘。两类资源均与 GPL-3.0-only 兼容。

### Material Symbols（Apache-2.0）

- 来源：https://github.com/google/material-design-icons（`symbols/web/*/materialsymbolsoutlined`）
- 许可证：Apache-2.0，https://www.apache.org/licenses/LICENSE-2.0
- 使用范围：`assets/icons/ui/` 下全部 31 个 SVG（`toolbar/*` / `status/*` / `panel/*`）。仅去掉 `width`/`height`、给 `<path>` 补 `fill="currentColor"`，图形未做其他修改。

### 本项目自绘

- 范围：应用图标 `assets/icons/app.ico` / `logo.svg` / `logo-small.svg` / `logo-512.png`。
- 许可：与项目本体一致，GPL-3.0-only。

## 原生 libopus（BSD-3-Clause）

语音识别豆包渠道通过 opus2 / libopus_sys 静态链接 libopus；以下保留随原生库分发的完整声明（来源：libopus COPYING，仓库副本 licenses/libopus-COPYING.txt）。

Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/

