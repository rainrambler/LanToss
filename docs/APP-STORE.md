# 打包并提交到 Apple App Store（macOS 与 iOS）

本文说明如何把 LanToss 打包、签名并提交到 Mac App Store 与 iOS App Store。
对应的商店文案、审核备注、组播权限申请模板和加密合规说明在
[`packaging/app-store/STORE-LISTING.md`](../packaging/app-store/STORE-LISTING.md)。

> 当前仓库已经包含：macOS 沙盒 entitlements、隐私清单、macOS App Store 打包脚本、
> iOS Rust C ABI、Swift + WKWebView 壳、Xcode 工程和 iOS 静态库构建脚本。
> 本文中的 Xcode 构建、签名、上传仍需要你在装有完整 Xcode 的 Mac 上执行；本机没有
> iOS SDK、开发者证书和 provisioning profile，无法代替这些步骤。

## 0. 公共前提

| 项目 | 要求 |
| --- | --- |
| 硬件/系统 | macOS（Apple Silicon 推荐） |
| Xcode | Xcode 16+，`sudo xcode-select -s /Applications/Xcode.app/Contents/Developer` |
| Rust | 1.95+，带 `rustup` |
| CMake | 3.20+（`brew install cmake`），`aws-lc-sys` 需要它编译 C 源码 |
| 账号 | Apple Developer Program（99 USD/年） |
| Bundle ID | `com.lantoss.app`（macOS 与 iOS 使用同一个 Bundle ID） |
| 版本号 | `CFBundleShortVersionString` 来自 `Cargo.toml` 的 `version`（当前 `0.1.1`）；每次上传必须递增 `CFBundleVersion`/build number |

在 Apple Developer 后台（Certificates, Identifiers & Profiles）：

1. 在 **Identifiers** 中确认/创建 App ID `com.lantoss.app`。
2. 在 **Certificates** 中创建并安装：
   - App 签名证书：`Apple Distribution: ...`（旧界面可能叫
     `3rd Party Mac Developer Application: ...`）；
   - 安装包签名证书：`3rd Party Mac Developer Installer: ...`（或新界面的
     Mac Installer Distribution）。
3. 在 **Profiles** 中创建 Mac App Store 类型的 distribution profile
   （Distribution → Mac App Store / Mac App Store Connect，界面名称随 Apple
   后台版本略有差异），关联 `com.lantoss.app` 和上面的 App 证书，下载为
   `.provisionprofile`。
4. 用 `security find-identity -v -p codesigning` 查看本机可用的签名身份。

> 在 Xcode 中打开 `ios/LanToss.xcodeproj` 后，也可以在 Target → Signing &
> Capabilities 里选择 Team 并勾选 **Automatically manage signing**，由 Xcode
> 自动创建 iOS App Store provisioning profile。

---

## 1. macOS（Mac App Store）

### 1.1 沙盒与权限

macOS App Store 构建使用 `packaging/macos/AppStore.entitlements`：

| Entitlement | 用途 |
| --- | --- |
| `com.apple.security.app-sandbox` | Mac App Store 强制要求 |
| `com.apple.security.network.client` | 连接局域网内其他设备（TLS 传输、手动 IP） |
| `com.apple.security.network.server` | 监听 TCP `53317` 接收传输、监听 `127.0.0.1:53318` 本地 UI |
| `com.apple.security.files.downloads.read-write` | 默认保存到真实的 `~/Downloads/LanToss` |
| `com.apple.security.files.user-selected.read-write` | 用户选择的发送文件/文件夹与自定义接收目录 |
| `com.apple.security.files.bookmarks.app-scope` | 为自定义接收目录保存并恢复 security-scoped bookmark |

脚本签名时还会从 provisioning profile 读取并写入
`com.apple.application-identifier` 与 `com.apple.developer.team-identifier`
（否则 TestFlight/校验会报告 `ITMS-90886`）；这两个键不需要写进静态
entitlements 文件。

代码中做了两处沙盒适配：

- `src/macos.rs` 在沙盒内通过 `getpwuid` 获取真实用户主目录，默认保存目录仍为
  `~/Downloads/LanToss`（不是容器内的 `Data/Downloads`）；
- 用户通过文件选择器改过保存目录后，配置目录会保存 security-scoped bookmark，
  下次启动时恢复访问权限；默认目录和容器内目录不依赖 bookmark。

**组播发现**需要额外的受限 entitlement
`com.apple.developer.networking.multicast`。该权限不能自助开启，需要向 Apple
提交申请（见下文第 4 节），审批后在 App ID 中启用并重新生成 provisioning
profile，再用 `--multicast` 选项打包：

- 未获得权限时使用 `packaging/macos/AppStore.entitlements`：UDP 组播会降级为
  warning，手动输入 `IP[:端口]` 仍可正常传输；审核时按实际情况说明。
- 获得权限后使用 `packaging/macos/AppStore-multicast.entitlements`，脚本会校验
  profile 中确实包含该 entitlement，否则直接报错。

### 1.2 构建与打包

要求已安装 `aarch64-apple-darwin` 与 `x86_64-apple-darwin` 两个 Rust target
（Mac App Store 提交通用二进制）：

```bash
rustup target add aarch64-apple-darwin x86_64-apple-darwin
```

执行打包（示例，把占位值替换成你的 Team ID、证书名和 profile 路径）：

```bash
export TEAM_ID=ABCDE12345
export APP_SIGN_IDENTITY="Apple Distribution: Your Name (ABCDE12345)"
export INSTALLER_IDENTITY="3rd Party Mac Developer Installer: Your Name (ABCDE12345)"
export PROVISIONING_PROFILE="$HOME/Downloads/LanToss_Mac_App_Store.provisionprofile"

./scripts/build-macos-appstore.sh --build-number 1
```

也可以全部通过选项传入：

```bash
./scripts/build-macos-appstore.sh \
  --team-id ABCDE12345 \
  --identity "Apple Distribution: Your Name (ABCDE12345)" \
  --installer-identity "3rd Party Mac Developer Installer: Your Name (ABCDE12345)" \
  --profile "$HOME/Downloads/LanToss_Mac_App_Store.provisionprofile" \
  --build-number 1
```

获得组播权限后加 `--multicast`。脚本会：

1. 调用 `scripts/build-macos.sh --universal --no-sign` 构建通用 `.app`，并用
   `LANTOSS_BUILD_VERSION` 写入 `CFBundleVersion`；
2. 校验 Info.plist 的 Bundle ID，复制 `packaging/app-store/PrivacyInfo.xcprivacy`
   到 `Contents/Resources/`；
3. 校验 provisioning profile 的 `application-identifier`、Team ID、不是开发
   profile（`get-task-allow=false`），以及（启用 `--multicast` 时）组播权限；
4. 嵌入 `Contents/embedded.provisionprofile`，把 profile 中的
   application/team identifier 合并进临时 entitlements，再用 App 证书、
   `--options runtime`、`--timestamp` 签名并校验签名后的 entitlements；
5. 用 `productbuild --component ... /Applications` 和 Installer 证书生成
   `dist/LanToss-<version>-<build>-appstore.pkg`。

只验证打包流程但不想签名时可用 `--no-sign` 生成未签名 `.pkg`。**未签名包不能上传
App Store Connect**。

输出包可用以下命令检查：

```bash
pkgutil --check-signature dist/LanToss-0.1.1-1-appstore.pkg
codesign --verify --deep --strict --verbose=2 dist/... # 如需检查解包后的 app
```

### 1.3 上传与提交

1. 在 App Store Connect 创建/选择 macOS App 记录（Bundle ID `com.lantoss.app`，
   SKU 可填 `lantoss-macos`）。
2. 用 **Transporter** 上传 `dist/LanToss-<version>-<build>-appstore.pkg`，或在
   Xcode Organizer 中通过 **Distribute App → App Store Connect** 上传；等待
   App Store Connect 处理完成（Processing → Ready to Submit）。
3. 填写隐私政策 URL、分级、类别（Utilities）、价格与可用地区。
4. 上传 macOS 截图，粘贴 `packaging/app-store/STORE-LISTING.md` 的文案和审核备注。
5. 若使用组播 entitlement，在审核备注中说明用途并附上审批信息；如果未使用，
   明确说明手动 IP 连接可用。
6. 提交审核。

App Store 的 macOS 版本如果设为付费应用，购买、退款、税费由 Apple 处理；应用内
没有订阅、内购或广告。隐私政策需覆盖 App Store 版本（仓库的 `PRIVACY.md` 与
`website/privacy.html` 已更新）。

---

## 2. iOS（iOS 16+）

### 2.1 组成

| 文件 | 作用 |
| --- | --- |
| `src/ios.rs` | Rust C ABI：`lantoss_ios_start/stop/note_peer/local_info/free_string` |
| `ios/build-rust.sh` | 交叉编译 `liblantoss.a` 并生成 `ios/Frameworks/LanToss.xcframework` |
| `ios/LanToss.xcodeproj` | Xcode 工程（显式文件引用，Build Rust core 阶段自动调用脚本） |
| `ios/LanToss/LanTossApp.swift` | `@main` AppDelegate，配置 SceneDelegate |
| `ios/LanToss/LanTossRuntime.swift` | 管理 Rust 内核单例，创建 `Documents/Received` 与 `Application Support/LanToss` |
| `ios/LanToss/LanTossBonjour.swift` | 发布/浏览 `_lantoss._tcp` Bonjour 服务，把发现的设备注入 Rust |
| `ios/LanToss/WebViewController.swift` | `WKWebView` 加载 `http://127.0.0.1:53318/`，注入移动端 JS，原生文件导出 |
| `ios/LanToss/SceneDelegate.swift` | 前台运行时启动、进入后台时申请约 30 秒宽限并收尾 |
| `ios/LanToss/Config/Info.plist` | 本地网络、Bonjour、ATS、文件共享、场景配置 |
| `ios/LanToss/Config/LanToss.entitlements` | 默认 iOS entitlements（不含受限组播） |
| `ios/LanToss/Config/LanToss+Multicast.entitlements` | 获得 Apple 组播权限后改用 |
| `ios/LanToss/Assets.xcassets/AppIcon.appiconset/icon-1024.png` | 1024×1024 不透明 iOS 图标 |
| `packaging/app-store/PrivacyInfo.xcprivacy` | 隐私清单，被 Xcode 工程自动加入 Resources |

工作方式：

- Rust 静态库通过 `--no-default-features --crate-type staticlib` 编译，不引入
  eframe/rfd；内嵌 Web 资源直接编进静态库并由 Rust HTTP 服务提供给 `WKWebView`；
- 启动时 Swift 把 `Documents/Received`、`Library/Application Support/LanToss`、
  `UIDevice.current.name`、`phone`/`tablet` 传入 `lantoss_ios_start`；API 端口
  `53317`，UI 端口 `53318`；
- 发现默认使用 Bonjour（`NetServiceBrowser` + `NetService`，TXT 记录包含
  `id/alias/type/fp/port/proto/ver`），通过 `lantoss_ios_note_peer` 注入 Rust；
  Rust 仍会尝试组播，没有组播 entitlement 时自动降级；手动 IP 兜底始终可用；
- iOS 不允许后台常驻：应用进入后台时用 `beginBackgroundTask` 申请约 30 秒收尾，
  到期后停止内核；回到前台自动重启。首次启动会弹出原生提示说明必须保持前台；
- 隐藏「选择文件夹」和「完成后打开文件夹」设置；拦截界面中的「打开文件夹」点击
  （并覆盖 `window.openFolder` 作为兜底），改为原生
  `UIDocumentPickerViewController` 导出 `Documents/Received`；
- 接收文件落在 `Documents/Received`，开启 `UIFileSharingEnabled` 和
  `LSSupportsOpeningDocumentsInPlace`，可在「文件 → 我的 iPhone/iPad → LanToss」查看。

### 2.2 构建 Rust 静态库

首次需要安装 iOS Rust targets（脚本也会尝试自动 `rustup target add`）：

```bash
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
```

然后：

```bash
./ios/build-rust.sh              # 真机 arm64 + 模拟器 arm64/x86_64
./ios/build-rust.sh device       # 仅真机（归档前可手动验证）
./ios/build-rust.sh simulator    # 仅模拟器
```

脚本会：

1. 检查完整 Xcode（`xcrun --sdk iphoneos --show-sdk-path`）、CMake、Rust；
2. 以 `IPHONEOS_DEPLOYMENT_TARGET=16.0`、对应 `SDKROOT` 运行
   `cargo rustc --release --locked --lib --no-default-features --target <target> --crate-type staticlib`；
3. 用 `lipo` 合并模拟器架构，再用 `xcodebuild -create-xcframework` 生成
   `ios/Frameworks/LanToss.xcframework`（已加入 `.gitignore`，不要提交）。
4. Xcode 的 **Build Rust core** 阶段会以 `--xcode` 调用同一脚本，按
   `PLATFORM_NAME`/`ARCHS` 只构建当前平台。

> `aws-lc-sys` 会通过 CMake 交叉编译 AWS-LC 的 C/汇编代码；如果首次构建报找不到
> `cmake`、`ninja` 或 `-lc++`，先确认已装 `cmake`，并确认 Xcode 命令行工具指向
> 完整 Xcode（`xcode-select -p` 输出 `/Applications/Xcode.app/Contents/Developer`）。

### 2.3 打开工程、配置签名与构建

1. 先运行一次 `./ios/build-rust.sh`（或直接打开工程，让 Build Rust core 阶段创建
   `LanToss.xcframework`；先运行脚本可避免 Xcode 首次解析工程时显示红色引用）。
2. `open ios/LanToss.xcodeproj`。
3. 选中 **LanToss** Target → **Signing & Capabilities**：
   - 勾选 **Automatically manage signing**，选择你的 Team；
   - 确认 Bundle Identifier 为 `com.lantoss.app`；
   - 部署目标为 iOS 16.0，设备族包含 iPhone 与 iPad。
4. 确认 `LanToss/Config/Info.plist` 已包含本地网络与 Bonjour 用途：
   `NSLocalNetworkUsageDescription`、`NSBonjourServices`、`NSAppTransportSecurity → NSAllowsLocalNetworking`、
   `UIFileSharingEnabled`、`LSSupportsOpeningDocumentsInPlace`。
5. 在模拟器或真机运行；首次启动允许「本地网络」权限。真机测试时需要另一台
   LanToss 设备（Mac/Windows/Android/另一台 iPhone）在同一 Wi-Fi。
6. 归档上传：Product → Archive → Distribute App → App Store Connect（或
   TestFlight）。也可用命令行生成归档后导出（先复制
   `ios/ExportOptions.plist.example` 为 `ios/ExportOptions.plist` 并替换
   `YOUR_TEAM_ID`）：

```bash
xcodebuild -project ios/LanToss.xcodeproj \
  -scheme LanToss -configuration Release \
  -destination 'generic/platform=iOS' \
  -archivePath build/LanToss.xcarchive archive

xcodebuild -exportArchive \
  -archivePath build/LanToss.xcarchive \
  -exportOptionsPlist ios/ExportOptions.plist \
  -exportPath build/ios-export
```

`build/` 与 `ios/Frameworks/` 已在 `.gitignore` 中。若使用命令行上传，推荐在
Xcode Organizer 或 Transporter 中操作，避免在仓库里保存 App Store Connect API
密钥。

### 2.4 组播 entitlement（可选）

未获得 `com.apple.developer.networking.multicast` 时，iOS 使用 Bonjour 发现，
**不需要**在 entitlements 中声明任何受限权限（默认的
`LanToss.entitlements` 是空字典）。如果申请获批：

1. 在 App ID 中启用 Multicast Networking，重新生成 iOS App Store profile；
2. 在 Xcode Target → Build Settings 把 `CODE_SIGN_ENTITLEMENTS` 改为
   `LanToss/Config/LanToss+Multicast.entitlements`；
3. 确认 provisioning profile 包含该能力后重新归档。

### 2.5 iOS 审核注意事项

- **4.2 Minimum Functionality**：另一个风险点是 WKWebView 壳。本项目不是加载远程
  网站，而是内置 Rust 传输内核、后量子 mTLS、Bonjour 发现、原生文件导出和本地
  文件共享；审核备注中应明确说明这些原生能力（模板见 `STORE-LISTING.md`）。如果
  审核仍以 4.2 拒绝，考虑增加原生文件管理/历史页，或先用 macOS/Android/Windows
  版本上架，再迭代 iOS。
- **本地网络权限**：第一次访问局域网会弹窗；拒绝后设备无法自动发现，也无法连接
  局域网对端，需提示用户去 设置 → LanToss → 本地网络 开启。审核备注中说明测试
  时需允许该权限。
- **后台限制**：不要在描述或截图中承诺后台/锁屏接收；首次启动原生提示和文案都要
  写明「保持应用在前台」。
- **文件访问**：接收文件在「文件」App 的 LanToss 文件夹可见；未申请照片库写权限，
  `NSPhotoLibraryUsageDescription` 仅用于 WebView 文件选择器访问照片（如实际测试
  发现系统不需要可移除，但保留可避免选择照片时崩溃）。
- **隐私**：App Store Connect 的 App Privacy 选择 **Data Not Collected**，不跟踪、
  无广告、无账号；确保隐私政策 URL 可公网访问（`PRIVACY.md` 或 GitHub Pages 的
  `website/privacy.html`）。

---

## 3. 隐私清单与导出合规

### 3.1 PrivacyInfo.xcprivacy

`packaging/app-store/PrivacyInfo.xcprivacy` 同时被 macOS 脚本复制进
`Contents/Resources/`，并被 iOS 工程加入 Resources：

- `NSPrivacyTracking = false`，无跟踪域；
- `NSPrivacyCollectedDataTypes` 为空（不收集数据）；
- 声明了 `UserDefaults`（`CA92.1`）和文件时间戳（`C617.1` 容器内文件、`3B52.1`
  用户授权文件/目录）两类常用 API 原因。
  如果后续引入新的第三方 SDK 或访问其他 Required Reason API，需要同步更新清单并
  在 App Store Connect 重新上传。

### 3.2 加密合规（出口合规问卷）

LanToss 每次传输都使用 TLS 1.3、X25519MLKEM768 混合密钥交换和 ML-DSA-65 设备
签名；这些不是系统自带的 HTTPS，而是自实现/开源的传输协议。**不要在没有确认
豁免资格时直接把 `ITSAppUsesNonExemptEncryption` 设为 `NO`。** 在 App Store
Connect 的 **App Encryption Documentation / Export Compliance** 中：

- 选择「Yes, the app uses encryption」；
- 说明使用场景是局域网点对点文件传输，算法为 TLS 1.3 / X25519MLKEM768 /
  ML-DSA-65，代码开源（MIT），不包含专有加密实现；
- 根据所在地和 Apple 的当前指引判断是否属于 mass-market / public-domain
  豁免，并按要求提交年度自分类报告或出口文档；若不确定，咨询合规顾问。
  `STORE-LISTING.md` 提供了可直接参考的英文说明草稿。

---

## 4. 组播 entitlement 申请（macOS / iOS 通用）

如果希望恢复 UDP 组播自动发现（`239.255.77.77:53317`），向 Apple 提交
**Multicast Networking Entitlement Request**（Apple Developer 网站的表单，入口
通常为 `https://developer.apple.com/contact/request/networking-multicast/`）。
需要提供：

- App 名称、Bundle ID `com.lantoss.app`、Team ID；
- 平台（macOS 和/或 iOS，可分别申请）；
- 用途说明：局域网设备发现，仅发送/接收 LanToss 协议广播，不扫描端口、不采集
  用户数据；
- 为什么 Bonjour 不能完全替代：协议已有 UDP 组播发现，与桌面/Android 版本保持
  互操作，且需要发现同一局域网内的 LanToss 设备（含不支持 Bonjour 的 Windows/
  Linux 端）；
- 附上项目地址、`docs/PROTOCOL.md` 或协议说明、测试步骤。

`STORE-LISTING.md` 中有英文申请说明模板。审批周期由 Apple 决定，未获批期间继续
使用 Bonjour（iOS）与手动 IP 兜底（macOS/iOS）。

---

## 5. 截图与素材

`scripts/make-icon.py` 会生成：

- `assets/lantoss.icns` / `assets/lantoss.ico`（桌面应用图标）；
- `ios/LanToss/Assets.xcassets/AppIcon.appiconset/icon-1024.png`（iOS 图标）；
- `packaging/app-store/AppIcon-1024.png`（App Store Connect 1024×1024 图标，
  不带 alpha 通道）。

修改图标设计后重新运行 `python3 scripts/make-icon.py`。

截图不能直接复用 `packaging/windows-store/Screenshots/`（比例和分辨率不符合 Apple
要求），需要从 macOS 原生窗口与 iOS 模拟器/真机重新截取并脱敏（使用合成设备名、
IP、文件名，避免真实个人信息）：

- **macOS**：App Store Connect 接受 16:10 的桌面截图，常用 1280×800、1440×900、
  2560×1600、2880×1800；至少提供 1 张，建议 3–5 张（主界面、接收确认、传输进度、
  设置/指纹）。
- **iPhone**：必须提供 6.9 英寸（或 6.7 英寸）截图，竖屏常用 1320×2868 或
  1290×2796；建议 3–5 张。
- **iPad**：如果支持 iPad（本工程 `TARGETED_DEVICE_FAMILY = "1,2"`），需提供
  12.9/13 英寸 iPad 截图（如 2048×2732 / 2064×2752），建议 3–5 张。
- 应用预览视频可选；如录制，只展示实际功能，不展示未实现的后台接收。

---

## 6. 提交前检查清单

macOS：

- [ ] `Cargo.toml` 版本号已更新，`--build-number` 严格大于上次上传的 build。
- [ ] `security find-identity -v -p codesigning` 能看到 App 与 Installer 证书。
- [ ] 使用 Mac App Store distribution profile，App ID 为 `com.lantoss.app`。
- [ ] 未申请组播时不要传 `--multicast`；申请通过后再切换 entitlements。
- [ ] `pkgutil --check-signature` 通过；Transporter 校验通过。
- [ ] 在沙盒中手动验证：默认保存到 `~/Downloads/LanToss`、发送/接收、自定义目录
      重启后仍可写入、打开文件夹、本地网络权限拒绝/允许两种路径。
- [ ] 隐私政策 URL 可访问，App Privacy 无数据收集、无跟踪。
- [ ] 出口合规问卷已按实际加密使用情况回答。

iOS：

- [ ] `./ios/build-rust.sh` 成功生成 `LanToss.xcframework`。
- [ ] Xcode 自动签名/归档通过；Archive 中没有缺失的 `PrivacyInfo.xcprivacy`。
- [ ] 默认 entitlements 不含受限权限；如启用组播，profile 已包含该能力。
- [ ] 模拟器与真机验证：首次本地网络提示、前台传输、切后台提示与恢复、文件出现在
      「文件」App、导出 Received、手动 IP。
- [ ] App Store Connect App Privacy 选择 Data Not Collected；隐私政策 URL 可访问。
- [ ] 审核备注包含前台限制、本地网络用途、Bonjour/组播说明和测试步骤。
- [ ] 4.2 Minimum Functionality 说明已写入审核备注。
