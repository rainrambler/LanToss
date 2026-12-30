# App Store submission kit — LanToss

Ready-to-paste values for App Store Connect (macOS and iOS), plus review notes,
the Multicast Networking entitlement request, and an export-compliance draft.
Replace URLs only if the repository moves. Keep the privacy policy URLs public.

## Shared identity

| Field | Value |
| --- | --- |
| App name | `LanToss` |
| Bundle ID | `com.lantoss.app` |
| SKU suggestions | `lantoss-macos`, `lantoss-ios` |
| Primary category | Utilities |
| Secondary category | Productivity (optional) |
| Price | Your one-time paid tier (no subscriptions, no in-app purchases) |
| Privacy policy URL | `https://github.com/rainrambler/LanToss/blob/main/PRIVACY.md` or `https://rainrambler.github.io/LanToss/privacy.html` |
| Support URL | `https://github.com/rainrambler/LanToss/issues` |
| Marketing URL | `https://rainrambler.github.io/LanToss/` (or the GitHub repo) |
| App Privacy | **Data Not Collected**; tracking: **No** |
| Age rating | Complete the questionnaire; no ads, UGC, or purchases in the app (typically 4+) |
| App icon | `packaging/app-store/AppIcon-1024.png` (1024×1024, opaque) |

App Store Connect limits: name 30 chars, subtitle 30, promotional text 170,
keywords 100 (comma-separated, no spaces needed), description 4000.

---

## macOS listing

### English (U.S.)

**Name:** `LanToss`

**Subtitle:** `Private LAN file transfer`

**Promotional text:**

> Send files and folders directly between Macs and other devices on your Wi-Fi. No cloud, no accounts, no size limits, and post-quantum TLS 1.3 protection.

**Description:**

```text
LanToss moves files, folders, and text messages directly between devices on your local network — no cloud, no accounts, no size limits, and no internet connection required.

Every transfer uses post-quantum TLS 1.3: X25519MLKEM768 key exchange and ML-DSA-65 device certificates with mutual authentication. Devices pin each other's SHA-256 fingerprint on first contact, so transfers stay private even on shared Wi-Fi.

Highlights:
• Native Mac window plus the same local web UI and CLI
• Send files and whole folders, or paste a text message
• Discover nearby LanToss devices on the same Wi-Fi, or connect by IP address
• Stream large files without loading them into memory
• Confirm each incoming transfer; optionally trust devices for automatic receiving
• Live progress, speed, and remaining time
• Local transfer history stored only on this Mac
• Open-source under the MIT license, available in English, Deutsch, Español, Français, Italiano, and 中文

Your files never pass through a server. LanToss collects no telemetry and no personal data. Received files are saved to your Downloads/LanToss folder by default (or a folder you choose) and can be opened in Finder. Discovery can be affected by network isolation; manual IP connection always remains available and works on the same local network.

One-time purchase — no subscription and no in-app purchases.
```

**Keywords (≤100 chars):**

```text
LAN,file transfer,local network,peer to peer,P2P,AirDrop alternative,LocalSend,post-quantum,privacy
```

### 简体中文

**名称：** `LanToss`

**副标题：** `局域网私密快传`

**推广文本：**

> 在同一个 Wi-Fi 下直接收发文件和文件夹——无云端、无账号、无大小限制，后量子 TLS 1.3 保护每次传输。

**描述：**

```text
LanToss 在局域网设备之间直接传输文件、文件夹和文本消息——没有云端、没有账号、没有大小限制，也不需要互联网连接。

每次传输都使用后量子 TLS 1.3：X25519MLKEM768 密钥交换和 ML-DSA-65 设备证书，强制双向认证。首次连接时固定对端的 SHA-256 指纹，即使在共享 Wi-Fi 上也能保持传输私密。

主要功能：
• Mac 原生窗口，同时提供本地 Web 界面与命令行
• 发送文件、整个文件夹或粘贴文本消息
• 自动发现同一 Wi-Fi 下的 LanToss 设备，也可手动输入 IP 连接
• 流式发送大文件，无需整体载入内存
• 接收前确认；可将信任设备设为自动接收
• 实时显示进度、速度和剩余时间
• 传输历史仅保存在本机
• MIT 开源，支持 Deutsch、English、Español、Français、Italiano、中文

文件不会经过任何服务器。LanToss 不收集遥测或个人数据。接收的文件默认保存到「下载/LanToss」（也可选择其他文件夹），并可在 Finder 中打开。网络隔离可能影响自动发现；同一局域网内始终可以使用手动 IP 连接。

一次购买，无订阅、无内购。
```

**关键词（≤100 字符）：**

```text
局域网,文件传输,隔空投送,互传,点对点,P2P,后量子,隐私,跨平台
```

---

## iOS listing

### English (U.S.)

**Name:** `LanToss`

**Subtitle:** `Private LAN file transfer`

**Promotional text:**

> Send files and folders directly between your iPhone, iPad, and nearby devices on Wi-Fi. No cloud, no accounts, post-quantum TLS 1.3 protection.

**Description:**

```text
LanToss moves files, folders, and text messages directly between your iPhone or iPad and other LanToss devices on the same local network — no cloud, no accounts, no size limits, and no internet connection required.

Every transfer uses post-quantum TLS 1.3 with X25519MLKEM768 key exchange and ML-DSA-65 device certificates, mutually authenticated and pinned by SHA-256 fingerprint. Unlike cloud drives, your files travel only over your local network.

Highlights:
• Built-in local web interface with a phone- and tablet-friendly layout
• Send files or paste text messages; receive into the Files app under LanToss > Received
• Discover nearby LanToss devices with Bonjour on Wi-Fi, or connect by IP address
• Confirm incoming transfers and optionally auto-accept trusted devices
• Live progress, speed, and remaining time
• Local transfer history stored only on this device
• Open received files or export them from the native Files picker
• Open source (MIT), available in English, Deutsch, Español, Français, Italiano, and 中文

Please note: iOS does not allow apps to run a background file server. LanToss transfers files while the app is open in the foreground; after you switch away, iOS grants a short grace period (about 30 seconds) to finish an in-flight transfer. Keep LanToss open while sending or receiving. The app asks for Local Network access to discover devices and connect to peers; if you decline, you can enable it later in Settings > LanToss > Local Network. If automatic discovery is blocked on your network, use Add Device with the peer's IP address.

LanToss does not collect telemetry or personal data, and received files stay on your device. One-time purchase — no subscriptions and no in-app purchases.
```

**Keywords (≤100 chars):**

```text
LAN,file transfer,local network,P2P,AirDrop alternative,LocalSend,privacy,post-quantum,Wi-Fi
```

### 简体中文

**名称：** `LanToss`

**副标题：** `局域网私密快传`

**推广文本：**

> 在同一个 Wi-Fi 下，直接在 iPhone、iPad 与附近设备之间收发文件——无云端、无账号，后量子 TLS 1.3 保护。

**描述：**

```text
LanToss 在你的 iPhone 或 iPad 与同一局域网内的其他 LanToss 设备之间直接传输文件、文件夹和文本消息——没有云端、没有账号、没有大小限制，也不需要互联网连接。

每次传输都使用后量子 TLS 1.3：X25519MLKEM768 密钥交换、ML-DSA-65 设备证书、双向认证，并以 SHA-256 指纹固定身份。文件只经过本地网络，不会上传到云端。

主要功能：
• 内置适配手机和平板的本地 Web 界面
• 发送文件或粘贴文本；接收的文件保存在「文件」App 的 LanToss > Received
• 通过 Bonjour 发现同一 Wi-Fi 下的 LanToss 设备，也可手动输入 IP 连接
• 接收前确认；可将信任设备设为自动接收
• 实时显示进度、速度和剩余时间
• 本地传输历史仅保存在本机
• 在原生文件选择器中导出接收目录
• MIT 开源，支持 Deutsch、English、Español、Français、Italiano、中文

请注意：iOS 不允许应用在后台常驻运行文件服务。LanToss 仅在前台运行时收发文件；切到后台后，系统会提供约 30 秒宽限期完成正在进行的传输。传输时请保持应用打开。应用需要「本地网络」权限来发现设备并连接对端；如拒绝，可稍后在「设置 > LanToss > 本地网络」中开启。若所在网络拦截了自动发现，可通过「添加设备」输入对端 IP 地址连接。

LanToss 不收集遥测或个人数据，接收的文件只保存在本机。一次购买，无订阅、无内购。
```

**关键词（≤100 字符）：**

```text
局域网,文件传输,隔空投送,互传,点对点,P2P,隐私,后量子,Wi-Fi
```

---

## What's New (first release)

```text
First App Store release of LanToss: direct, post-quantum encrypted LAN file transfer with no cloud, no accounts, and no telemetry.
```

```text
LanToss 首个 App Store 版本：无云端、无账号、无遥测的局域网点对点后量子加密文件传输。
```

---

## App Review notes (paste into App Review Information)

```text
LanToss is a peer-to-peer local-network file transfer utility. It has no accounts, no login, no cloud service, and no developer-operated server. All files move directly between two devices on the same Wi-Fi/LAN.

No test account is required.

Network use:
- TCP 53317 is used for encrypted, mutually authenticated peer-to-peer transfers between LanToss devices on the local network (post-quantum TLS 1.3: X25519MLKEM768 + ML-DSA-65, fingerprints pinned on first trust).
- UDP 53317 multicast (239.255.77.77) is used only for local device discovery when the Multicast Networking entitlement is available. On iOS, Bonjour (_lantoss._tcp) is also used for discovery. Neither discovery method contacts the internet.
- A localhost HTTP UI/API is bound to 127.0.0.1:53318 (protected by a random per-launch token) and is displayed in the app's WebView on iOS; the macOS app uses a native egui window and the same localhost service.
- No developer-operated or third-party internet service is contacted.

Reviewing the transfer flow:
1. Install LanToss on two devices on the same Wi-Fi network (for example a Mac and an iPhone, or two Macs; two instances can also be launched on one Mac with different config/download directories via the CLI for desktop-to-desktop testing).
2. On first launch, allow Local Network access when iOS/macOS prompts.
3. One device should appear under nearby devices via Bonjour/multicast; if the review network blocks discovery, use "Add device" and enter the other device's LAN IP address (port 53317).
4. Pick the peer, choose a small test file, and send. On the receiver, accept the incoming request; the file is saved under Downloads/LanToss on macOS, or Files > LanToss > Received on iOS. Verify the file opens/export.

iOS foreground limitation (also shown in the app's first-launch notice):
- iOS does not allow a background file server. Transfers run while the app is in the foreground. When the app moves to the background, it requests the system's short background grace period (about 30 seconds) to finish an active transfer and then stops its local service; it restarts automatically on returning to the foreground. The app does not claim background receiving.

Files and permissions:
- Received files are stored on-device only. iOS exposes Documents/Received through the Files app (UIFileSharingEnabled / LSSupportsOpeningDocumentsInPlace).
- The photo-library usage string is only for choosing photos through the system file picker in the local UI; LanToss does not scan or upload the photo library.
- macOS App Store build runs in the App Sandbox with network client/server, user-selected file read/write, app-scoped bookmarks, and Downloads read/write entitlements. It writes only to its container, ~/Downloads/LanToss, or a folder the user selects.

Privacy:
- No analytics, ads, tracking, crash reporting, or data collection. App Privacy: Data Not Collected.
- Privacy policy: https://github.com/rainrambler/LanToss/blob/main/PRIVACY.md
```

### Minimum Functionality (Guideline 4.2) note — iOS

Add this if App Review questions the WKWebView presentation:

```text
LanToss for iOS is not a wrapper around a remote website or a static web page. The app bundles its entire UI and a native Rust transfer engine inside the app binary: mutual TLS 1.3 with post-quantum X25519MLKEM768 key exchange and ML-DSA-65 certificates, certificate fingerprint pinning, streaming file I/O, Bonjour publishing/browsing, and native Files-app integration. The WebView only renders the bundled local UI served from 127.0.0.1; it has no internet access requirement. Native Swift code manages the transfer engine lifecycle, Bonjour discovery, local-network permissions, background grace-period shutdown, file export with UIDocumentPickerViewController, and foreground limitations. The app performs substantial native functionality (encrypted LAN transport and device discovery) that cannot be replicated by a website in Safari.
```

---

## Multicast Networking entitlement request (template)

Use Apple's Multicast Networking Entitlement request form and select macOS
and/or iOS. Do not request the entitlement until you are ready to submit (or
have a concrete review reason); if it is denied or delayed, ship with Bonjour +
manual IP fallback.

```text
App: LanToss
Bundle ID: com.lantoss.app
Team ID: <YOUR_TEAM_ID>
Platform(s): iOS and macOS

LanToss is an open-source peer-to-peer file transfer app for local networks. We request the Multicast Networking entitlement so LanToss can use UDP multicast (group 239.255.77.77, port 53317, TTL 1) to discover other LanToss devices on the same LAN.

Why multicast is needed:
- The existing LanToss protocol on Windows, macOS, Linux, and Android uses UDP multicast beacons (every 2 seconds) to advertise the device alias and protocol endpoint on the local subnet.
- Receiving and sending these beacons lets the iPhone/Mac list nearby LanToss devices regardless of platform and keeps the same discovery behavior as the other versions of the app. Bonjour is not available on all peer platforms (for example the Windows and Linux builds), so without multicast the Mac/iOS app cannot automatically discover those peers; users must enter an IP address manually.

How the entitlement will be used:
- Only to send and receive LanToss protocol discovery packets on the local network.
- No port scanning, no device fingerprinting beyond the app's own protocol packet (device ID, display name, type, protocol version, port, public certificate fingerprint), no collection of user data, no internet traffic.
- The packet contains only the minimum information needed to initiate a mutual-TLS connection to the app's own transfer port (53317).
- Multicast packets stay on the local subnet (TTL=1); no data is sent to our servers or any third party.

Testing and documentation:
- Source code: https://github.com/rainrambler/LanToss
- Protocol: https://github.com/rainrambler/LanToss/blob/main/docs/PROTOCOL.md
- The app degrades gracefully when multicast is unavailable and offers Bonjour (iOS) and manual IP connection.

Signed,
<Your Name / Company>
```

---

## Export compliance (draft answer)

Answer the App Store Connect encryption questions based on your own legal
review; this is a technical description, not legal advice. Do **not** set
`ITSAppUsesNonExemptEncryption` to `NO` unless you have confirmed the exemption.

```text
LanToss uses encryption for peer-to-peer file transfer authentication and confidentiality on the local network.

Algorithms:
- TLS 1.3 protocol with X25519MLKEM768 hybrid key exchange (ML-KEM-768 + X25519)
- ML-DSA-65 post-quantum digital signatures for device certificates and mutual authentication
- AES-256-GCM / ChaCha20-Poly1305 record protection as provided by rustls/aws-lc-rs
- SHA-256 for certificate fingerprint pinning

The implementation uses the open-source rustls and AWS-LC libraries under the MIT/ISC/Apache-2.0 licenses. It does not implement proprietary or undisclosed cryptography. Encryption is used only for the app's local-network transfer feature, not for VPN, disk encryption, DRM, or any separate cryptographic product. The app does not require internet access and does not connect to developer-operated servers.

Export classification / exemption: <complete according to your jurisdiction and Apple's current encryption export guidance; attach a self-classification report if required>.
```

---

## Update checklist

1. Bump `version` in `Cargo.toml` for `CFBundleShortVersionString` (marketing version),
   and pass a strictly higher `--build-number` for macOS / `CURRENT_PROJECT_VERSION`
   for iOS. App Store Connect rejects duplicate build numbers.
2. For macOS: rerun `scripts/build-macos-appstore.sh` with the same distribution
   profile and installer identity; upload the new `.pkg` with Transporter.
3. For iOS: update `MARKETING_VERSION` / `CURRENT_PROJECT_VERSION` in Xcode target
   settings (or pass `MARKETING_VERSION` / `CURRENT_PROJECT_VERSION` on the
   `xcodebuild` command line), rebuild the Rust xcframework, archive, and upload.
4. Update "What's New", screenshots if the UI changed, and keep the privacy policy
   and `PrivacyInfo.xcprivacy` current if network/file APIs change.
