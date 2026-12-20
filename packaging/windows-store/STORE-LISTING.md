# Microsoft Store submission kit — LanToss

Ready-to-paste values for Partner Center. Replace URLs only if the repository
moves.

## Product identity (already in AppxManifest.xml)

| Field | Value |
| --- | --- |
| Package/Identity/Name | `VeriToken.LanToss` |
| Package/Identity/Publisher | `CN=6A789E0F-E2A4-4AA3-BF18-D79400E7AEA4` |
| Package/Properties/PublisherDisplayName | `VeriToken` |
| Package/Properties/DisplayName | `LanToss` (must match the reserved app name) |
| Package/Identity/Version | `1.0.0.0` first submission; increment for updates |
| Architecture | `x64` |

## Suggested settings

- **Pricing:** One-time paid app. Select a paid base price tier in Partner Center
  (do not select Free); this is not a subscription and there are no in-app
  add-ons or purchases.
- **Free trial:** None by default. If a trial is offered later, configure it in
  Partner Center and implement the trial restrictions in the app first.
- **Payout and tax profile:** Complete Partner Center's payout and tax profile
  before publishing a paid app.
- **Markets:** All markets (or your preferred selection)
- **Category:** Utilities & tools
- **Age rating:** Complete the questionnaire; the app contains no user-generated
  content, ads, in-app purchases, or objectionable material (typically 3+ /
  Everyone). The paid download itself is handled by the Store.
- **Privacy policy URL:**
  `https://github.com/rainrambler/LanToss/blob/main/PRIVACY.md`
  (or `https://rainrambler.github.io/LanToss/privacy.html` after enabling GitHub
  Pages for `/website`)
- **Website:** `https://github.com/rainrambler/LanToss`
- **Support / contact:** `https://github.com/rainrambler/LanToss/issues`
- **Store logo (300×300):** `packaging/windows-store/Listing/AppTileIcon300x300.png`
- **Screenshots (Desktop, 1680×980, 6 per language):**
  `packaging/windows-store/Screenshots/en-US/` for the English listing and
  `packaging/windows-store/Screenshots/zh-CN/` for the Simplified Chinese listing.
  Each set contains: `01-devices-and-send.png`, `02-incoming-request.png`,
  `03-live-transfer.png`, `04-recent-history.png`, `05-settings.png`,
  `06-add-device.png`. All are 1680×980 (above the 1366×768 minimum) and use
  synthetic device names, IP addresses, file names, and `C:\Users\Public\LanToss\...`
  paths — no real device names, LAN IPs, or personal paths. The 1200 px wide
  `website/assets/*.png` images are below the minimum and must not be uploaded.

## Listing — English (United States)

**Short description / summary (up to 270 characters):**

> Fast, private file transfer over your local network. No cloud, no accounts,
> no size limits, and no internet required.

**Description:**

```text
LanToss transfers files and folders directly between devices on your local network — no cloud, no accounts, no size limits, and no internet connection required.

Every transfer is protected end to end with post-quantum TLS 1.3: X25519MLKEM768 key exchange and ML-DSA-65 device certificates with mutual authentication. Devices pin each other's SHA-256 fingerprint on first contact, so your transfers stay private even on shared Wi-Fi.

Key features:
• Discover nearby devices automatically with UDP multicast, or connect by IP address when discovery is blocked
• Send files, whole folders, and text messages with drag and drop
• Stream large files without loading them into memory
• Confirm before receiving; optionally auto-accept devices you trust
• Track live progress, speed, and remaining time
• Keep a local history of recent transfers
• Native desktop window with system file pickers and a system tray icon
• Lightweight, open source (MIT), and available in Deutsch, English, Español, Français, Italiano, and 中文

Your files never pass through a server. LanToss does not collect telemetry or personal data and does not require an account. One-time purchase — no subscription and no in-app purchases.
```

**App features (up to 20):**

```text
Post-quantum encrypted LAN transfers
No cloud, no accounts, no telemetry
Automatic device discovery and manual IP connect
Send files, folders, and text messages
Drag and drop and system file pickers
Live speed and progress display
Trusted device fingerprint pinning
Local transfer history
Open source (MIT)
```

**Keywords:**

```text
LAN, file transfer, local network, peer to peer, P2P, AirDrop alternative, LocalSend alternative, post-quantum, privacy, Wi-Fi transfer
```

## Listing — 简体中文

**简短说明：**

> 局域网内的点对点文件快传。无云端、无账号、无大小限制，无需互联网。

**详细说明：**

```text
LanToss 在局域网设备之间直接传输文件和文件夹——没有云端、没有账号、没有大小限制，也不需要互联网连接。

每次传输都由后量子 TLS 1.3 端到端保护：X25519MLKEM768 密钥交换与 ML-DSA-65 设备证书，强制双向认证。设备首次连接时会固定对端的 SHA-256 指纹，即使在共享 Wi-Fi 上也能保持传输私密。

主要功能：
• 通过 UDP 组播自动发现附近设备；发现被拦截时可手动输入 IP 连接
• 支持文件、整个文件夹和文本消息，支持拖拽
• 流式传输大文件，无需整体载入内存
• 接收前确认；可将信任的设备设为自动接收
• 实时显示进度、速度和剩余时间
• 仅保存在本机的近期传输历史
• 原生桌面窗口、系统文件选择器和系统托盘图标
• 轻量、开源（MIT），支持 Deutsch、English、Español、Français、Italiano、中文

您的文件不会经过任何服务器。LanToss 不收集遥测或个人数据，也不需要注册账号。一次付费购买，无订阅、无内购。
```

## Notes for certification

```text
LanToss is a peer-to-peer LAN file transfer utility with a native desktop UI. It does not require an account and collects no telemetry or personal data.

Network use:
- UDP multicast (239.255.77.77:53317) is used only to discover other LanToss devices on the local network.
- TCP 53317 is used for encrypted, mutually authenticated peer-to-peer transfers directly between LAN devices.
- An HTTP UI/API is bound to 127.0.0.1:53318 only, protected by a random per-launch token.
- The app does not connect to any developer-operated or third-party internet service.

No test account is required. LanToss is a one-time paid app with no in-app purchases, subscriptions, or trial restrictions; purchase and licensing are handled by the Microsoft Store. To test: launch the app, open the native window, and optionally start a second instance or another LanToss device on the same LAN to discover and send/receive a file. If discovery is blocked by the test network, use the manual IP connect option (both devices run the app). Received files are saved to the user's Downloads\LanToss folder by default. Windows Firewall may prompt for network access on first launch; allow private networks for LAN discovery and transfers.

The app uses the runFullTrust capability because it is a Win32 desktop application built with egui/OpenGL that needs native windowing, system file/folder pickers, system tray integration, and direct file system access for sending and saving user-selected files.
```

## Restricted capability justification

If Partner Center asks about `runFullTrust`:

```text
LanToss is a Win32 desktop application built with Rust and egui/OpenGL, packaged as MSIX. Full-trust desktop execution is required to create its native window, show system file/folder pickers, use the Windows system tray, access the local configuration and certificate stores, and stream user-selected files directly to and from disk. It does not install drivers, services, or auto-start entries, and it does not modify system settings.
```

If asked why network server capabilities are needed:

```text
LanToss listens for incoming peer-to-peer connections on the local network (TCP 53317) and uses UDP multicast for device discovery. It also runs a localhost-only UI on 127.0.0.1:53318. All traffic stays between devices on the user's LAN; no cloud service is involved.
```

## Update checklist (later releases)

1. Increase `Version` in `packaging/windows-store/AppxManifest.xml` or pass
   `-Version` to `scripts/build-msix.ps1` (four parts, first part ≥ 1, fourth
   part 0, strictly higher than the previously published package).
2. Run `.\scripts\build-msix.ps1 -Version <new-version>`.
3. Upload the new `.msix` in Partner Center (or use the Store Submission API).
   The Microsoft Store Developer CLI currently supports update operations for
   free products only, so paid products should be updated through Partner
   Center unless Microsoft adds paid-product support.
4. Keep the paid base price and market overrides unchanged unless you intend
   to change the price; pricing is managed on the submission's Pricing and
   availability page.
