# iOS 客户端开发指南

> 目标：在 iOS 上提供与 Android 一致的 LanToss 体验——同一套 `lantoss/1` 协议、同一套
> 传输内核、同一套界面。
>
> 结论先说：**用「Rust 静态库 + Swift 壳 + WKWebView 复用现有 Web UI」**，可以复用约 95%
> 的现有代码；真正卡住 iOS 的不是代码，而是三个系统级约束：macOS 工具链、本地网络/组播
> 权限、以及 iOS 不允许后台常驻服务。
>
> **实现状态：** 仓库已加入 `src/ios.rs` C ABI、`ios/LanToss/` Swift 壳与 Xcode 工程、
> `ios/build-rust.sh` 和上架指南 [`docs/APP-STORE.md`](APP-STORE.md)。Bonjour 发现使用
> `NetServiceBrowser`/`NetService`（`_lantoss._tcp`）并通过 `lantoss_ios_note_peer` 注入
> Rust。当前开发环境没有完整 Xcode 与 iOS SDK，因此尚未在本机构建 xcframework 或运行
> 模拟器/真机测试；详细签名、归档和审核步骤见 `docs/APP-STORE.md`。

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
│    ├─ LanTossBonjour：NetServiceBrowser/NetService（Bonjour）       │
│    └─ WebViewController                                             │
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
| `MainActivity` + WebView | `SceneDelegate` / `WebViewController` + WKWebView |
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

**当前实现策略**：

- Swift 用 `NetServiceBrowser` 浏览 `_lantoss._tcp`，用 `NetService` 广播自己的
  alias/指纹/端口（TXT 记录），再把发现的设备通过 `lantoss_ios_note_peer(...)` 注入
  Rust 状态；协议里的 TCP/TLS 部分完全不变，只是发现通道换了。
- Rust 仍会尝试 UDP 组播（申请到 `com.apple.developer.networking.multicast` 后可启用），
  没有权限时 `discovery::spawn` 友好降级；「手动输入 IP」始终作为兜底（现有 UI 已支持）。
- 组播 entitlement 配置见 `ios/LanToss/Config/LanToss+Multicast.entitlements`，默认
  `LanToss.entitlements` 不申请任何受限权限。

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

### 5.2 `src/ios.rs`（已实现，C ABI）

导出的 C 函数（声明见 `ios/LanToss/Config/LanToss-Bridging-Header.h`）：

```c
int32_t lantoss_ios_start(const char *config_dir,
                          const char *download_dir,
                          const char *alias,
                          const char *device_type,
                          uint16_t api_port,
                          uint16_t ui_port,
                          char *out_err,
                          size_t out_err_len);
void    lantoss_ios_stop(void);
bool    lantoss_ios_note_peer(const char *id,
                              const char *alias,
                              const char *device_type,
                              const char *fingerprint,
                              uint16_t port,
                              const char *ip);
char   *lantoss_ios_local_info(void);
void    lantoss_ios_free_string(char *ptr);
```

要点：

- `Settings` 复用 `AppPaths::load_mobile_settings()`（`load_android_settings()` 保留兼容
  Android），iOS 强制传入 `"phone"`/`"tablet"`、`Documents/Received` 与端口。
- `lantoss_ios_note_peer` 构造 `DeviceInfo` 并调用 `AppState::note_discovered`；
  Bonjour 的 TXT 记录和 IP 地址在 Swift 侧解析后传入。
- `lantoss_ios_local_info` 返回 JSON 字符串供 Swift 发布 Bonjour TXT 记录，调用方
  必须用 `lantoss_ios_free_string` 释放。
- 全部 `unsafe extern "C"` 函数都用 `catch_unwind` 包裹，panic 不会终止 App；参数
  非法时返回 `-1`/`false` 并写 `out_err`。
- 单元测试在 host 上以 `cargo test --no-default-features ios::` 运行，覆盖启动、
  信息读取、非法 Bonjour 记录拒绝、停止和空指针参数。

### 5.3 `src/lib.rs`

```rust
#[cfg(target_os = "android")]
pub mod android_jni;
// The FFI module is plain std/tokio code, so compile it for host tests too:
#[cfg(any(target_os = "ios", test))]
pub mod ios;
#[cfg(target_os = "macos")]
pub mod macos;
```

### 5.4 Swift 壳（`ios/LanToss/`）

实际文件：

- `LanTossApp.swift`：`@main` AppDelegate 与 Scene 配置；
- `SceneDelegate.swift`：前台启动、进入后台申请约 30 秒宽限并在到期回调中停止内核；
- `LanTossRuntime.swift`：持有 Rust 内核，配置目录为
  `Library/Application Support/LanToss`，接收目录为 `Documents/Received`；
- `LanTossBonjour.swift`：用 `NetServiceBrowser` / `NetService` 发布并浏览
  `_lantoss._tcp`，TXT 记录含 `id/alias/type/fp/port/proto/ver`，解析 IPv4 地址后调用
  `lantoss_ios_note_peer`；
- `WebViewController.swift`：用 `WKWebView` 加载 `http://127.0.0.1:\(port)/`，注入 JS
  隐藏选择文件夹按钮、锁定下载目录输入框、隐藏“完成后打开文件夹”，并把
  对文件操作的「打开文件夹」点击做捕获拦截（并覆盖 `window.openFolder` 兜底），改为
  原生 `UIDocumentPickerViewController` 导出 `Documents/Received`；同时实现
  `WKUIDelegate` 的 alert/confirm 弹窗和首次启动的
  前台运行提示。

配置与权限文件在 `ios/LanToss/Config/`，图标在
`ios/LanToss/Assets.xcassets/AppIcon.appiconset/`。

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

脚本已实现，支持真机 `aarch64-apple-ios`、模拟器 `aarch64-apple-ios-sim` 与
`x86_64-apple-ios`，会：

```bash
./ios/build-rust.sh            # 真机 + 模拟器（生成 ios/Frameworks/LanToss.xcframework）
./ios/build-rust.sh device     # 仅真机
./ios/build-rust.sh simulator  # 仅模拟器
```

- 用 `cargo rustc --release --locked --lib --no-default-features --target ... --crate-type staticlib`
  构建静态库；
- 设置 `IPHONEOS_DEPLOYMENT_TARGET=16.0`、`CMAKE_OSX_DEPLOYMENT_TARGET=16.0` 与对应
  `SDKROOT`（iphoneos / iphonesimulator）；
- 用 `lipo` 合并模拟器架构，再调用 `xcodebuild -create-xcframework`；
- Xcode 工程的 **Build Rust core** 阶段以 `ios/build-rust.sh --xcode` 调用它，根据
  `PLATFORM_NAME`/`ARCHS` 只构建所需平台。

Xcode 工程已显式链接 `LanToss.xcframework`，并在 Build Settings 中链接
`Security.framework`、`CoreFoundation.framework` 与 `-lc++`。`aws-lc-sys` 通过 CMake
交叉编译，构建机需安装 CMake 并选中完整 Xcode SDK。`ios/Frameworks/` 与
`ios/build/` 已在 `.gitignore` 中忽略，不提交构建产物。

---

## 6. 文件放在哪、怎么让用户找到

- 接收目录：`Documents/Received`（Rust 直接写沙盒，无需权限）。
  - 开 `UIFileSharingEnabled` 后，用户能在"文件 → 我的 iPhone → LanToss"里直接看到；
  - 顶栏原生按钮与界面里的“打开文件夹”通过 `UIDocumentPickerViewController` 导出
    `Documents/Received`。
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
| 组播 entitlement 被拒/超时 | 自动发现不可用 | Bonjour 方案（`NetServiceBrowser` + TXT 记录），协议不变 |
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
