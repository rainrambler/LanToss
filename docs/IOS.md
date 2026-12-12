# iOS 客户端开发指南

> 目标：在 iOS 上提供与 Android 一致的 LanToss 体验——同一套 `lantoss/1` 协议、同一套
> 传输内核、同一套界面。
>
> 结论先说：**用「Rust 静态库 + Swift 壳 + WKWebView 复用现有 Web UI」**，可以复用约 95%
> 的现有代码；真正卡住 iOS 的不是代码，而是三个系统级约束：macOS 工具链、本地网络/组播
> 权限、以及 iOS 不允许后台常驻服务。

---

## 1. 现有代码在 iOS 上的可用性

| 模块 | iOS 可用性 | 说明 |
| --- | --- | --- |
| `src/http.rs`（hyper 服务） | ✅ 直接可用 | 监听 `0.0.0.0:53317` 与 `127.0.0.1:53318`，iOS 允许 |
| `src/tls.rs`（rcgen + rustls/aws-lc-rs） | ✅ 直接可用 | ML-DSA-65 后量子自签名证书写在沙盒里，不依赖钥匙串 |
| `src/client.rs` / `src/state.rs` / `src/util.rs` | ✅ 直接可用 | 纯 Rust，无平台依赖 |
| `src/web/*`（内嵌界面） | ✅ 直接可用 | WKWebView 指向 `http://127.0.0.1:<port>/` |
| `src/discovery.rs`（UDP 组播） | ⚠️ 受限 | 需要 `com.apple.developer.networking.multicast` 权限；拿不到就走 Bonjour |
| `src/android_jni.rs` | ❌ 替换 | 换成 `src/ios.rs` 的 C ABI |
| `src/native.rs`（eframe/egui） | ❌ 不参与 | 用 `--no-default-features` 编译，iOS 用 WebView |
| `src/main.rs`（CLI/桌面入口） | ❌ 不参与 | iOS 没有命令行入口，只编译 lib |

也就是说：**协议层、加密、传输、界面都不用重写**，只需要一层新的"壳"。

---

## 2. 目标架构

```
┌────────────────────────── iOS App（Swift）──────────────────────────┐
│  AppDelegate / SceneDelegate                                        │
│    ├─ LanTossRuntime：启动/停止内核，管理前后台                       │
│    ├─ LanTossDiscovery：NWBrowser/NSNetService（Bonjour）           │
│    └─ ViewController                                                │
│         └─ WKWebView  ──►  http://127.0.0.1:53318/  （现有 Web UI）  │
└───────────────────────────────┬─────────────────────────────────────┘
                                │ C ABI（staticlib liblantoss.a）
┌───────────────────────────────▼─────────────────────────────────────┐
│  Rust 内核（--no-default-features）                                  │
│    http.rs · tls.rs · state.rs · client.rs · web/                   │
│    discovery.rs（组播，或由 Swift 注入 Bonjour 结果）                 │
└─────────────────────────────────────────────────────────────────────┘
```

与 Android 的对应关系：

| Android | iOS |
| --- | --- |
| `android_jni.rs`（JNI） | `ios.rs`（`extern "C"`） |
| `MainActivity` + WebView | `ViewController` + WKWebView |
| `LanTossService`（前台服务） | 无对应物，改为「前台运行 + 短暂后台宽限」 |
| `LanTossRuntime`（单例） | `LanTossRuntime`（Swift 单例） |
| 组播 + Wi-Fi 锁 | 组播（需权限）或 Bonjour |

---

## 3. 三个硬约束（先看这里再决定要不要做）

### 3.1 必须有 macOS

iOS 应用只能在 macOS 上签名和安装：

- 一台 Mac（Apple Silicon 最佳，模拟器跑得动），装 Xcode 16+；
- 真机调试用免费 Apple ID 即可（7 天有效期）；
- 上架/TestFlight 需要 Apple Developer Program（99 USD/年）。

Windows 上可以写 Rust 代码、可以 `cargo check` 部分逻辑，但**无法编译或运行 iOS App**。

### 3.2 本地网络与组播权限

iOS 14 起有两层门槛：

1. **本地网络权限**（弹窗，用户可拒绝）
   - Info.plist 必须提供 `NSLocalNetworkUsageDescription`，否则系统直接拒绝访问局域网。
   - 首次访问局域网时系统弹窗，拒绝后只能靠用户去"设置 → LanToss → 本地网络"手动打开。
2. **组播权限**（需要向 Apple 申请）
   - 现有协议用 `239.255.77.77:53317` 组播发现，iOS 上收发组播需要
     `com.apple.developer.networking.multicast` entitlement。
   - 这个 entitlement **不能自助开启**，要向 Apple 提交申请表说明用途，通常几天到几周。
   - 拿不到时，`join_multicast_v4` 会失败——现有代码已经能优雅降级（`discovery::spawn`
     返回 `None`，只打一条警告，手动添加 IP 仍然可用）。

**推荐策略**：

- 第一阶段：直接复用组播代码 + 申请 entitlement，同时保留"手动输入 IP"作为兜底
  （现有 UI 已支持）。
- 如果 entitlement 迟迟不批，改用 **Bonjour**：Swift 用 `NWBrowser` 浏览 `_lantoss._tcp`，
  用 `NSNetService` 广播自己的 alias/指纹/端口（TXT 记录），再把发现的设备通过新的 FFI
  函数注入 Rust 状态。协议里的 TCP/TLS 部分完全不变，只是发现通道换了。

> Bonjour 方案需要给 `src/ios.rs` 增加一个 `lantoss_ios_note_peer(...)`，内部调用
> `AppState::note_discovered(date, ip)`。这是方案里唯一需要给"发现"加的新接口。

### 3.3 iOS 不允许后台常驻

Android 用前台服务把 Rust 服务常驻后台；iOS **没有等价能力**（`audio`、`location` 等后台
模式与文件传输无关，滥用会被拒审）。

现实做法：

- 应用在前台时正常收发；
- 进入后台时用 `beginBackgroundTask(withName:)` 争取约 30 秒，把正在进行的传输收尾；
- 回到前台重新启动内核（如果之前已停止）；
- 通知里提示"请保持 LanToss 在前台"，不要承诺后台接收。

这是产品层面的取舍，需要写进 iOS 版的说明和 UI 提示。

### 3.4 其他平台差异

| 事项 | 处理方式 |
| --- | --- |
| App Transport Security | WebView 访问 `http://127.0.0.1`，加 `NSAppTransportSecurity → NSAllowsLocalNetworking = true` |
| 文件保存位置 | 存到应用沙盒 `Documents/`，同时开启 `UIFileSharingEnabled` + `LSSupportsOpeningDocumentsInPlace`，用户在"文件"App 里就能看到 |
| 文件选择 | 直接用 WebView 的 `<input type="file">`，WebKit 会把文件复制到临时目录并交给 JS，无需处理 security-scoped URL |
| 选择文件夹 | iOS 的 `<input webkitdirectory>` 不可用，UI 里隐藏"选择文件夹"（与 Android 相同的处理） |
| 打开保存目录 | 顶栏按钮改成调用 `UIDocumentPickerViewController` 或直接提示去"文件"App |
| 设备类型 | `Settings.device_type` 传 `"phone"` / `"tablet"`，UI 会显示对应图标 |
| 设备别名 | 用 `UIDevice.current.name` |

---

## 4. 里程碑

| 阶段 | 目标 | 主要工作 | 验收 | 预估 |
| --- | --- | --- | --- | --- |
| M0 | 环境 | Mac + Xcode；`rustup target add aarch64-apple-ios aarch64-apple-ios-sim`；确认 `cargo build --no-default-features` 能过 | 模拟器里跑一个空白 App | 0.5 天 |
| M1 | 内核编译 | `crate-type` 加 `staticlib`；新增 `src/ios.rs`；`lib.rs` 加 `#[cfg(target_os = "ios")]` | `liblantoss.a` 产出，Xcode 链接通过 | 2–3 天 |
| M2 | 壳 + WebView | Swift 壳启动内核并加载 `127.0.0.1:53318`；处理前后台 | 界面上能看到本机信息 | 1–2 天 |
| M3 | 收发打通 | 与桌面端互传文件；文件落在 `Documents/` | 双向传输成功 | 2–3 天 |
| M4 | 发现 | 组播（申请 entitlement）或 Bonjour 桥接 | 自动发现另一台设备 | 2–5 天 |
| M5 | 体验 | 前后台切换、上传中断、通知、错误提示、移动端 UI 微调（隐藏文件夹按钮） | 手动回归通过 | 2–3 天 |
| M6 | 发布 | 签名、TestFlight、审核材料（本地网络用途说明） | TestFlight 可分发给外部测试 | 2–5 天 |

**总计：约 2–3 周**（熟悉 iOS 的开发者），其中 entitlement 审批时间不可控。

---

## 5. 代码改动清单

### 5.1 构建产物类型

iOS 不允许从任意路径加载动态库，所以不能像 Android 那样产出 `.so`，要用**静态库**并把
代码直接链进 App 可执行文件。`Cargo.toml` 不需要改（保持默认的 rlib），在构建时指定
`--crate-type staticlib` 即可——和 Android 现在传 `--crate-type cdylib` 是同一个思路：

```bash
cargo rustc --release --lib --target aarch64-apple-ios \
      --no-default-features --crate-type staticlib
# 产物：target/aarch64-apple-ios/release/liblantoss.a
```

> 已验证：这套命令在桌面平台同样能产出静态库（Windows 上是 `lantoss.lib`），说明
> "不启用 native 特性 + staticlib" 的组合本身没有问题，iOS 上只差 Apple SDK 和目标三元组。

### 5.2 `src/ios.rs`（新增，C ABI）

```rust
//! iOS FFI：Swift 壳通过 C ABI 启动/停止 Rust 内核。

use std::ffi::{CStr, CString};
use std::net::IpAddr;
use std::os::raw::{c_char, c_int};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::runtime::Runtime;

use crate::config::AppPaths;
use crate::http::{self, ServerHandle, ServerOptions};
use crate::tls::CertMaterial;

struct IosServer {
    handle: ServerHandle,
    runtime: Runtime,
    ui_port: u16,
}

fn server_cell() -> &'static Mutex<Option<IosServer>> {
    static SERVER: OnceLock<Mutex<Option<IosServer>>> = OnceLock::new();
    SERVER.get_or_init(|| Mutex::new(None))
}

/// 启动内核，返回 UI 端口；失败返回 -1，错误写入 `out_err`（调用方需提供
/// 至少 512 字节缓冲）。
#[no_mangle]
pub unsafe extern "C" fn lantoss_ios_start(
    config_dir: *const c_char,
    download_dir: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    api_port: u16,
    ui_port: u16,
    out_err: *mut c_char,
    out_err_len: usize,
) -> c_int {
    // 结构与 android_jni.rs 一致：Paths → Settings（读 settings.json）
    // → CertMaterial → Runtime → http::start
}

#[no_mangle]
pub extern "C" fn lantoss_ios_stop() {
    // 停运行时、释放端口
}

/// Bonjour 发现结果注入（无组播 entitlement 时使用）。
#[no_mangle]
pub unsafe extern "C" fn lantoss_ios_note_peer(
    id: *const c_char,
    alias: *const c_char,
    device_type: *const c_char,
    fingerprint: *const c_char,
    port: u16,
    ip: *const c_char,
) -> bool {
    false // 解析后调用 state.note_discovered(...)
}
```

要点：

- `Settings` 复用 `AppPaths::load_android_settings()` 那套逻辑——建议把它重命名为
  `load_mobile_settings()`，iOS 传自己的保存目录。
- 本地 IP 探测：把 `android_jni.rs::detect_local_ip` 抽到 `src/mobile.rs`，两边共用。
- 全部 `unsafe extern "C"` 函数都要 `catch_unwind`，否则 Rust panic 会直接终止 App。

### 5.3 `src/lib.rs`

```rust
#[cfg(target_os = "android")]
pub mod android_jni;
#[cfg(target_os = "ios")]
pub mod ios;
```

### 5.4 Swift 壳（`ios/Sources/`）

```swift
final class LanTossRuntime {
    static let shared = LanTossRuntime()
    private(set) var uiPort: Int32 = -1

    func startIfNeeded() -> Int32 {
        if uiPort > 0 { return uiPort }
        let fm = FileManager.default
        let documents = fm.urls(for: .documentDirectory, in: .userDomainMask)[0]
        let config = documents.appendingPathComponent("config", isDirectory: true)
        try? fm.createDirectory(at: config, withIntermediateDirectories: true)

        let alias = UIDevice.current.name
        var err = [CChar](repeating: 0, count: 512)
        let port = config.path.withCString { c in
            documents.path.withCString { d in
                alias.withCString { a in
                    "phone".withCString { t in
                        lantoss_ios_start(c, d, a, t, 53317, 53318, &err, 512)
                    }
                }
            }
        }
        uiPort = port
        return port
    }

    func stop() {
        guard uiPort > 0 else { return }
        lantoss_ios_stop()
        uiPort = -1
    }
}
```

`ViewController` 里用 `WKWebView` 加载 `http://127.0.0.1:\(port)/`，并复用 Android 的
`MOBILE_JS` 思路隐藏"选择文件夹"按钮。

### 5.5 `Info.plist` 关键项

```xml
<key>NSLocalNetworkUsageDescription</key>
<string>LanToss 需要访问本地网络，用于发现并传输文件到同一 Wi-Fi 下的设备。</string>
<key>NSBonjourServices</key>
<array>
  <string>_lantoss._tcp</string>
</array>
<key>NSAppTransportSecurity</key>
<dict>
  <key>NSAllowsLocalNetworking</key>
  <true/>
</dict>
<key>UIFileSharingEnabled</key>
<true/>
<key>LSSupportsOpeningDocumentsInPlace</key>
<true/>
```

如果申请到组播权限，再添加 entitlement 文件：

```xml
<key>com.apple.developer.networking.multicast</key>
<true/>
```

### 5.6 构建脚本（`ios/build-rust.sh`）

```bash
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

rustup target add aarch64-apple-ios aarch64-apple-ios-sim 2>/dev/null || true

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
  cargo rustc --release --lib --no-default-features \
        --target "$target" --crate-type staticlib
done

mkdir -p ios/Frameworks
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/liblantoss.a \
  -library target/aarch64-apple-ios-sim/release/liblantoss.a \
  -output ios/Frameworks/LanToss.xcframework
```

Xcode 侧：把 `LanToss.xcframework` 拖进 target，并在 Build Settings 里补链接
`Security.framework`（系统随机数）。`aws-lc-sys` 通过 CMake 交叉编译，构建机需安装
CMake 并选中对应的 iOS SDK；若链接报未定义符号，再补 `-lc++`、`-framework CoreFoundation`。

---

## 6. 文件放在哪、怎么让用户找到

- 接收目录：`Documents/`（Rust 直接写沙盒，无需权限）。
  - 开 `UIFileSharingEnabled` 后，用户能在"文件 → 我的 iPhone → LanToss"里直接看到；
  - 也可以在接收完成后弹 `UIActivityViewController` 分享。
- 发送：WebView 的 `<input type="file">` 由 WebKit 处理，选中的文件会被复制到临时目录，
  JS 通过 `fetch` 上传到本地服务——**不需要**碰 security-scoped URL。
- 大文件注意：WebKit 复制会有一次额外磁盘写入，几十 GB 的视频不划算；后续可以考虑
  原生文件选择 + 直接按路径流式发送（需要 Rust 侧接受"只读路径"输入）。

---

## 7. 测试计划

| 场景 | 方法 |
| --- | --- |
| 内核逻辑 | 复用现有 `cargo test`（在 Mac 上跑，`--no-default-features`） |
| 传输互通 | iOS ↔ Windows/macOS 桌面端互发，验证 mTLS 指纹固定 |
| 无组播环境 | 关闭 entitlement 编译，确认手动 IP 可用、UI 有提示 |
| 前后台 | 传输中切后台/回前台，确认不会静默失败 |
| 拒绝本地网络权限 | 确认有明确提示，且不会崩溃 |
| 大文件/多选 | 1 GB 单文件、200 个小文件 |

模拟器可以跑通界面与传输，但**模拟器共享 Mac 的网络**，组播/Bonjour 行为与真机不同，
最终必须真机验证。

---

## 8. 发布与审核

- 本地网络用途要在审核备注里写清楚（"局域网内点对点文件传输，无云端"）。
- 若目标是 App Store，注意 4.2 条（Minimum Functionality）：纯 WebView 壳有被拒风险，
  需要强调本地网络 + 加密传输 + 文件管理是原生能力。
- 组播 entitlement 申请表单需要说明：用于局域网设备发现（类似 LocalSend/LANDrop），
  建议附上协议文档 `docs/PROTOCOL.md`。
- 分发路径：TestFlight（内测）→ App Store；企业内部分发需要企业账号。

---

## 9. 风险登记

| 风险 | 影响 | 缓解 |
| --- | --- | --- |
| 组播 entitlement 被拒/超时 | 自动发现不可用 | Bonjour 方案（`NWBrowser` + TXT 记录），协议不变 |
| 后台无法常驻 | 锁屏/切后台收不到文件 | UI 明示需前台；后台宽限 30 秒收尾 |
| App Store 4.2 拒审 | 无法上架 | 强化原生能力说明；必要时增加原生文件管理页 |
| 大文件经 WebKit 复制 | 速度与磁盘占用翻倍 | 后续做原生选择器 + 路径直传 |
| 证书/指纹首次信任流程在手机上体验差 | 用户困惑 | 复用现有指纹展示组件，移动端加简短说明 |

---

## 10. 最小可行路径（如果只想先跑起来）

1. 在 Mac 上 `cargo rustc --no-default-features --target aarch64-apple-ios --crate-type staticlib`；
2. 新建单页 App，把静态库链进去，Swift 调 `lantoss_ios_start`；
3. WKWebView 打开 `http://127.0.0.1:53318/`；
4. 用"手动添加 IP"跟桌面端互传，**先不碰组播和 Bonjour**。

这条路径大约 3–5 天能跑通收发，之后再补发现、前后台和发布。
