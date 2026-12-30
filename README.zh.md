<div align="center">

<img src="src/web/favicon.svg" width="76" alt="LanToss" />

# LanToss

**局域网里的点对点文件快传。没有云端、没有账号、没有大小限制。**

[![Rust](https://img.shields.io/badge/Rust-1.95%2B-0a0a0a?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-e5484d.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android%20%7C%20iOS-2b2b2f)](#平台支持)
[![Protocol](https://img.shields.io/badge/protocol-lantoss%2F1-55555c)](docs/PROTOCOL.md)
[![Post-quantum](https://img.shields.io/badge/post--quantum-ML--KEM--768%20%2B%20ML--DSA--65-e5484d)](docs/POST-QUANTUM.md)

[English](README.md) · **简体中文**

</div>

LanToss 是一个用 Rust 编写的跨平台局域网文件传输工具，**默认启用后量子密码学**。它参考了 [LANDrop](https://landrop.app/) 与 [LocalSend](https://localsend.org/) 的产品思路，但使用自己的传输协议：

- 同一局域网内通过 UDP 组播自动发现设备；
- 每次传输都由**后量子 TLS 1.3** 保护：**X25519MLKEM768** 混合密钥交换（ML-KEM-768 + X25519）与 **ML-DSA-65** 自签名设备证书，强制双向认证（mTLS），并以 SHA-256 指纹固定身份，**没有经典算法回退**；
- 文件从桌面原生窗口、浏览器、命令行或 Android APP 流式传输到对方磁盘；
- 桌面端、Web 端和 Android 端共享同一套 Rust 传输内核。

> 协议为 LanToss 自己的 `lantoss/1`，**不与 LocalSend / LANDrop 互通**。

## 特性

| 能力 | 说明 |
| --- | --- |
| 后量子安全 | 仅 TLS 1.3 + X25519MLKEM768 密钥交换 + ML-DSA-65 双向认证 + 256 位记录加密，无经典算法回退 |
| 桌面原生界面 | eframe/egui，系统文件/文件夹选择框，支持拖拽与文本发送 |
| Android APP | 原生前台服务 + JNI 运行 Rust 内核，系统文件选择器与手机适配界面 |
| 自动发现 | UDP 组播 `239.255.77.77:53317`，每 2 秒广播一次 |
| 手动添加 | 自动发现被防火墙拦截时，直接输入 `IP[:端口]` |
| 文件 / 文件夹 | 保留相对目录结构；Android 端支持多选文件 |
| 文本消息 | 粘贴一段文字直接发过去，对方可查看全文并一键复制（同时存成 `.txt`） |
| 流式传输 | 边读边发，边收边写 `.lantoss-part`，完成后原子重命名 |
| 接收确认 | 对方确认后开始传输；可信任设备并自动接收 |
| 实时进度 | 原生界面共享状态，Web 端通过 SSE 推送，显示速度与剩余时间 |
| 身份指纹 | 首次连接固定证书指纹，指纹变化直接拒绝 |
| 无云端 | 文件只在两台设备之间传输 |
| CLI 发送 | `lantoss send` 可以从终端发送文件或目录 |
| 本地历史 | 最近 100 条完成/失败记录，仅保存在本机 |

## 截图

| 桌面端 | Android |
| --- | --- |
| ![桌面端](docs/native-ui.png) | ![Android](docs/android-ui.png) |

<p align="center">
  <img src="docs/native-incoming.png" width="720" alt="接收确认" />
</p>

## 平台支持

| 平台 | 状态 | 说明 |
| --- | --- | --- |
| Windows 10/11 | ✅ 已实测 | 原生 egui + Web + CLI |
| macOS | ✅ 已实测 | 原生 egui + Web + CLI |
| Linux | ⚠️ 代码路径相同，未在 CI 验证 | 需要 OpenGL / GTK 等桌面依赖 |
| Android 8.0+ | ✅ 已实测 | arm64-v8a / x86_64 APK |
| iOS 16+ | 🚧 Swift 壳与 Xcode 工程已实现，待 Xcode 构建/签名 | Rust 静态库 + Swift 壳 + WKWebView，见 [docs/APP-STORE.md](docs/APP-STORE.md) 与 [docs/IOS.md](docs/IOS.md) |

Rust **1.95+**，edition 2024。桌面原生界面需要可用的 OpenGL 驱动；后量子 TLS 依赖 CMake 3.20+ 与 C 工具链（`aws-lc-sys`）。

## 快速开始

### 从源码运行桌面端

```bash
git clone https://github.com/rainrambler/LanToss.git
cd LanToss
cargo build --release
./target/release/lantoss
```

Windows：

```powershell
cargo build --release
.\target\release\lantoss.exe
```

Windows 发布版以 GUI 子系统构建：双击 `lantoss.exe` 只会打开原生窗口，不会附带命令行窗口；`assets/lantoss.ico` 会嵌入 exe，作为资源管理器、任务栏和窗口图标。从终端启动时程序会自动附加到该终端，启动信息、日志与 CLI 输出照常可见（`cargo build` 的调试版保留控制台，便于开发调试）。

打包发布产物（输出 `dist/LanToss-windows-x64.exe`，`-Zip` 额外生成 zip 并打印校验和）：

```powershell
.\scripts\build-windows.ps1
.\scripts\build-windows.ps1 -Zip
```

打包 Microsoft Store 使用的 MSIX（输出 `dist/LanToss-1.0.0.0-x64.msix`）：

```powershell
.\scripts\build-msix.ps1
```

打包、本地测试与 Partner Center 提交步骤见 [docs/MICROSOFT-STORE.md](docs/MICROSOFT-STORE.md)。Microsoft Store 版本采用一次性付费模式；源码与 GitHub Release 构建仍按 MIT 许可提供。

推送 `v*` 标签会触发 `.github/workflows/release.yml`，自动构建 Windows / Android / macOS 三端产物并创建 GitHub Release。

macOS 可以打包成标准的 `.app`（需要 Xcode Command Line Tools，`xcode-select --install`）：

```bash
./scripts/build-macos.sh             # 当前架构
./scripts/build-macos.sh --universal # Apple Silicon + Intel 通用包
open dist/LanToss.app
```

脚本编译 release 版，生成带 `Info.plist`、`assets/lantoss.icns` 图标和 ad-hoc 签名的
`dist/LanToss.app`；`--no-sign` 跳过签名，`--sign "Developer ID Application: ..."`
改用开发者证书。首次启动时 macOS 会询问「本地网络」权限，允许后才能在局域网内自动发现设备。

### App Store（macOS 与 iOS）

Mac App Store 版本使用 App Sandbox entitlements（`packaging/macos/`）、隐私清单
（`packaging/app-store/PrivacyInfo.xcprivacy`）和嵌入的 provisioning profile，并生成
签名 `.pkg`：

```bash
./scripts/build-macos-appstore.sh \
  --team-id TEAMID \
  --identity "Apple Distribution: Name (TEAMID)" \
  --installer-identity "3rd Party Mac Developer Installer: Name (TEAMID)" \
  --profile path/to/LanToss_Mac_App_Store.provisionprofile \
  --build-number 1
```

iOS 16+ 的 Swift + WKWebView 壳位于 `ios/`。先运行 `./ios/build-rust.sh` 生成
`LanToss.xcframework`，再用 Xcode 16+ 打开 `ios/LanToss.xcodeproj` 运行、归档和上传。
完整签名、沙盒/组播权限、App Review 备注、隐私与出口合规、截图规格和可直接粘贴的
商店文案见 [docs/APP-STORE.md](docs/APP-STORE.md) 与
[packaging/app-store/STORE-LISTING.md](packaging/app-store/STORE-LISTING.md)。

默认启动原生 egui 窗口，同时启动本机 Web/API 服务：

```text
LanToss 已启动
─────────────────────────────────────────
本机      My-Laptop  (192.168.1.23)
界面      http://127.0.0.1:53318
传输      https://192.168.1.23:53317
保存到    C:\Users\me\Downloads\LanToss
配置      C:\Users\me\AppData\Roaming\LanToss
指纹      A1B2:C3D4:...:9F00
─────────────────────────────────────────
```

在另一台设备上启动 LanToss，选择接收方、选择文件并发送；对方确认后开始传输。

### 常用启动方式

```bash
lantoss                 # 原生窗口（默认）
lantoss --web           # 浏览器界面并自动打开
lantoss --web --no-open # 只启动服务，不打开浏览器
lantoss --native        # 显式要求原生窗口
```

构建不含 egui 的轻量版本：

```bash
cargo build --release --no-default-features
```

### 界面语言

界面文案来自 `assets/i18n/*.json`（设计见 `docs/I18N.md`），默认语言为英文，支持 Deutsch / English / Español / Français / Italiano / 中文：

- **Web**：打开「设置 → 界面语言」选择语言，选择保存在浏览器中；Web 界面六种语言均已完整翻译（原生界面文案仍为中文与英文，缺失时回退英文）；
- **Android**：右上角语言选择器切换；
- **桌面原生窗口**：打开「设置 → 语言」，在 Deutsch / English / Español / Français / Italiano / 中文 中选择，写入配置文件；原生界面目前提供中文与英文两种完整文案。

新安装的设备默认使用英文；已选择中文的旧配置不受影响。

### Android

从 GitHub Releases 下载 `LanToss-android.apk`，或自行构建：

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
.\android\build.ps1
```

安装：

```powershell
adb install -r .\dist\LanToss-android.apk
```

Android 端能力：

- 与桌面/其它手机自动发现，或手动输入 IP；
- 系统文件选择器多选文件，接收/发送都使用同一套 mTLS 协议；
- 前台服务 + 通知，切到后台仍保持接收服务；
- Wi-Fi 组播锁，提升 UDP 发现成功率；
- 手机适配的响应式界面。

接收文件保存在手机公共“下载”目录，每次传输一个子文件夹，名字是
`<发送方>-<日期>-<时间>`：

```text
/storage/emulated/0/Download/iPhone-20261102-183045/
```

Android 11 起写入公共目录需要授予“所有文件访问权限”，首次启动会提示一次；
未授权时自动退回应用专属目录 `Android/data/com.lantoss.app/files/Download/`（卸载即删除）。
界面右上角的文件夹按钮可以直接打开保存目录。

当前 Android 端暂不支持选择整个文件夹。

## 命令行发送

接收端仍需运行 LanToss，并在界面上确认接收。

```bash
# 发送一个目录
lantoss send --to 192.168.1.23 ./photos

# 指定非默认端口和附言
lantoss send --to 192.168.1.23:54317 --message "项目资料" ./docs ./README.md

# 等待确认最多 120 秒（默认 600 秒）
lantoss send --to 192.168.1.23 --wait 120 ./big.iso
```

全局参数放在 `send` 之前：

```bash
lantoss --alias "会议室电脑" --config-dir ./config send --to 192.168.1.23 ./slides
```

## 后量子密码学

LanToss 不等「Q 日」到来。每条对等连接都**默认使用后量子密码学**——无需开启任何开关，也没有经典算法可以降级：

| 层次 | 算法 | 标准 / 说明 |
| --- | --- | --- |
| 传输协议 | 仅 TLS 1.3 | RFC 8446；编译期移除 TLS 1.2 并在配置时直接拒绝 |
| 密钥交换 | X25519MLKEM768 | FIPS 203 ML-KEM-768 与 X25519 混合，且仅提供这一个分组 |
| 设备身份 | ML-DSA-65 | FIPS 204；每台设备自签名证书，双向强制 mTLS |
| 记录加密 | AES-256-GCM、ChaCha20-Poly1305 | 仅 256 位密钥，不提供 AES-128 |
| 身份固定 | SHA-256 指纹（TOFU） | 首次连接即固定；指纹一旦变化直接拒绝 |

混合密钥交换是刻意设计：即使 ML-KEM-768 被攻破，经典 X25519 部分仍保护握手；即使 X25519 被 Shor 算法攻破，ML-KEM 部分仍保护握手。`rustls` 的密码学提供者只声明上述算法，直接拒绝 ECDSA / RSA / Ed25519 证书、经典密钥交换和 TLS 1.2，对方无法协商到更弱的套件。

为什么重要：今天录下的文件传输，未来可能被有实用规模的量子计算机解密——即「先收集，后解密」。LanToss 现在就堵上了这个窗口，同时不依赖账号、遥测或任何云端服务。

设计、迁移与验证覆盖见 [docs/POST-QUANTUM.md](docs/POST-QUANTUM.md)。

## 安全模型

- **后量子双向 TLS**：每个实例生成自己的 ML-DSA-65 自签名证书，客户端证书是强制要求；
- **抗量子密钥交换**：仅使用 TLS 1.3 与 X25519MLKEM768（ML-KEM-768 + X25519），不启用 TLS 1.2 或纯椭圆曲线/RSA 密钥交换；
- **指纹固定（TOFU）**：首次连接记录证书 SHA-256 指纹，后续指纹变化直接拒绝；
- **路径安全**：拒绝绝对路径、`..`、盘符和危险文件名，只允许写入本次会话目录；
- **本地界面保护**：UI 只监听 `127.0.0.1`，`/api/*` 需要启动时随机生成的 `X-LanToss-Token`；
- **不经过云端**：没有账号、遥测或第三方服务器。

更完整的协议设计见 [docs/PROTOCOL.md](docs/PROTOCOL.md)，后量子迁移细节见
[docs/POST-QUANTUM.md](docs/POST-QUANTUM.md)。

## 架构

```text
┌──────────────────────────── 发送端 ────────────────────────────┐
│  eframe/egui 原生窗口 ─┐                                       │
│  Browser（可选，:53318）├──► AppState ── 流式读取文件 ──► TLS   │
│  CLI / Android JNI ────┘                                       │
└───────────────────────────────┬────────────────────────────────┘
                                │ HTTPS + mTLS
┌───────────────────────────────▼────────────────────────────────┐
│  接收端 Rust 服务 ── 校验 token ── 边收边写 .lantoss-part       │
│                              └── SHA-256 ── 原子重命名          │
└────────────────────────────────────────────────────────────────┘
```

- 设备发现：UDP 组播，端口 `53317`；
- 传输 API：TCP + TLS，端口 `53317`；
- 本地 UI：HTTP，仅绑定 `127.0.0.1:53318`；
- Android：Kotlin 前台服务 + WebView 界面 + JNI 调用 Rust 内核。

详见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 开发

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

桌面双实例端到端测试：

```powershell
.\scripts\e2e.ps1
```

Android 构建依赖 Android SDK 36、NDK 28、JDK 17+ 和 Rust Android targets。详见 [android/build-rust.ps1](android/build-rust.ps1) 与 [android/build.ps1](android/build.ps1)。

### 目录结构

```text
src/
  main.rs          CLI、启动流程、平台分发
  native.rs        eframe/egui 桌面界面
  macos.rs         macOS AppKit 辅助（Finder 打开、沙盒路径/bookmark）
  android_jni.rs   Android JNI 入口
  ios.rs           iOS Swift 壳使用的 C ABI
  http.rs          面向设备与本地 UI 的 HTTP 服务
  client.rs        mTLS HTTP 客户端
  state.rs         设备、任务、历史、信任状态
  discovery.rs     UDP 组播发现
  tls.rs           自签名证书与证书固定
  config.rs        配置、身份、路径回退
  scan.rs          文件/目录扫描
  i18n.rs          多语言目录运行时（assets/i18n/*.json，build.rs 生成）
  web/             无框架内嵌 Web UI
android/           Gradle 工程与 Kotlin/Java 外壳
ios/               Xcode 工程与 Swift/WKWebView 外壳
packaging/         App Store entitlements、隐私清单与商店资料
docs/              截图与设计文档
scripts/           E2E、防火墙辅助脚本
tests/             集成测试
website/           英文版官网（静态站点，可用 GitHub Pages 部署）
```

## 故障排查

- 无法发现 / 手动连接返回 `os error 10013`
- 速度慢（200 KB/s ~ 1 MB/s）
- LocalSend 端口冲突
- Android 文件保存在哪里

以上问题及处理方法见 [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md)。

## Contributing

欢迎提交 Issue 和 Pull Request。开始之前请阅读 [CONTRIBUTING.md](CONTRIBUTING.md) 和 [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md)。

安全问题请不要公开提交 Issue，按 [SECURITY.md](SECURITY.md) 的方式私下报告。

## License

[MIT](LICENSE) © 2026 LanToss contributors

## Acknowledgements

- 产品思路参考 [LANDrop](https://landrop.app/) 与 [LocalSend](https://localsend.org/)；
- 桌面界面基于 [egui](https://github.com/emilk/egui) / [eframe](https://github.com/emilk/egui/tree/master/crates/eframe)；
- TLS、HTTP 与异步运行时分别使用 [rustls](https://github.com/rustls/rustls)（[aws-lc-rs](https://github.com/aws/aws-lc-rs) 提供 ML-KEM/ML-DSA）、[hyper](https://hyper.rs/) 和 [Tokio](https://tokio.rs/)。
