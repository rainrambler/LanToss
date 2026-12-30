# LanToss Privacy Policy / 隐私政策

**Effective date / 生效日期:** 2026-12-29  
**Developer / 开发者:** VeriToken  
**App / 应用:** LanToss (Microsoft Store package `VeriToken.LanToss`; macOS / iOS App Store bundle `com.lantoss.app`)

## English

LanToss is a peer-to-peer local-network file transfer tool. We designed it so that
your files and usage stay on your own devices.

### Data we collect

- The LanToss app does **not** collect, receive, sell, rent, or share any personal data.
- There are **no** user accounts, cloud uploads, telemetry, analytics, advertising,
  or crash-reporting services.
- Files you send are transferred directly between devices on your local network.
  They are never routed through, stored on, or visible to our servers.
- The developer has no access to your files, device names, configuration, or
  transfer history.

### Data stored on your device

LanToss stores the following locally on your device only:

- settings such as your device display name, ports, save folder, and language;
- a locally generated device identity and TLS certificate, plus the fingerprints
  of peers you have chosen to trust;
- a local history of recent transfers and manually added devices;
- a security-scoped bookmark on macOS when you choose a custom save folder;
- files you receive, saved to the folder you configured (on iOS, the app's
  `Documents/Received` folder, visible in the Files app as LanToss).

This information stays on your device and can be removed by uninstalling LanToss
or deleting its local data.

### Network activity

- LanToss uses UDP multicast on the local network (when permitted), Bonjour on
  iOS (`_lantoss._tcp`), and/or manual IP addresses to discover other LanToss
  devices, and opens TCP/TLS connections directly to peers on the local network.
- The post-quantum TLS handshake and all file data stay on the local network; no
  cloud relay or developer-operated server is involved.
- LanToss opens a local web interface bound to `127.0.0.1`, protected by a
  per-launch token.
- LanToss does not connect to any developer-operated or third-party internet
  service, and it does not transmit data for advertising or analytics.
- Microsoft Store may collect crash or diagnostic information according to your
  Windows diagnostic data settings, and Apple may collect crash or diagnostic
  information according to your Apple device analytics settings. That data is
  handled by Microsoft or Apple, not us.
- On iOS, LanToss runs only while the app is in the foreground (plus a short
  system background grace period to finish an in-flight transfer); it does not
  run a background server.

### Purchases and payments

- LanToss for Windows is sold through Microsoft Store as a one-time paid app.
  Purchase, payment processing, refunds, and applicable taxes are handled by
  Microsoft, not by the developer.
- When LanToss is distributed through the Apple App Store (macOS or iOS),
  purchase, payment processing, refunds, and applicable taxes are handled by
  Apple, not by the developer.
- We do not receive or store your payment card details, billing address, or other
  payment credentials. Microsoft or Apple may provide us with order, sales, and
  payout reports as needed for accounting and tax compliance; they handle that
  data under their own privacy statements.
- The LanToss app contains no subscriptions, in-app purchases, or advertising.

### Permissions

- **Windows package:** declares local-network capabilities so it can discover and
  transfer files on your LAN. It also uses full-trust desktop execution to provide
  its native window, system file/folder pickers, tray icon, and file access.
- **macOS (App Store):** runs in the App Sandbox with network client/server
  access, read/write access to user-selected files and the Downloads folder,
  app-scoped bookmarks for a custom save folder, and optionally Apple's
  Multicast Networking entitlement for LAN discovery. It also asks for Local
  Network access when required by macOS.
- **iOS:** asks for Local Network access (including Bonjour `_lantoss._tcp`) to
  discover devices and transfer files. Photo-library access is requested only
  when you choose photos through the system file picker; LanToss does not scan
  your library. Received files are stored in the app's Documents/Received folder
  and exposed through the Files app so you can view or export them.

### Children's privacy

LanToss does not knowingly collect personal information from anyone, including
children.

### Changes to this policy

If this policy changes, we will update this page with a new effective date.
Because LanToss does not collect contact information, material changes will be
announced in the project repository.

### Contact

Questions about this policy can be posted at
<https://github.com/rainrambler/LanToss/issues>.

## 简体中文

LanToss 是一款点对点局域网文件传输工具。我们的设计目标是让您的文件和使用信息
始终留在您自己的设备上。

### 我们收集的信息

- LanToss 应用本身**不收集、不接收、不出售、不出租、不共享**任何个人数据。
- 没有用户账户、云端上传、遥测、统计分析、广告或崩溃上报服务。
- 您发送的文件只在局域网内的设备之间直接传输，不会经过、存储于或暴露给我们的
  服务器。
- 开发者无法访问您的文件、设备名称、配置或传输历史。

### 存储在您设备上的信息

LanToss 仅在本地保存以下内容：

- 设备显示名称、端口、保存目录、界面语言等设置；
- 本地生成的设备标识和 TLS 证书，以及您选择信任的对端设备指纹；
- 最近的传输记录和手动添加的设备；
- 在 macOS 上选择自定义保存目录时保存的 security-scoped bookmark；
- 您接收的文件（保存在您设置的目录中；iOS 上保存在应用的
  `Documents/Received`，在「文件」App 中显示为 LanToss）。

这些信息只保存在您的设备上；卸载 LanToss 或删除其本地数据即可移除。

### 网络活动

- LanToss 在允许的情况下使用局域网 UDP 组播、在 iOS 上使用 Bonjour
  （`_lantoss._tcp`）和/或手动输入的 IP 地址发现其他 LanToss 设备，并直接与
  局域网内的对端建立 TCP/TLS 连接。
- 后量子 TLS 握手和所有文件数据都只经过局域网，不涉及云中继或开发者运营的
  服务器。
- LanToss 在 `127.0.0.1` 上提供仅限本机访问的网页界面，并由每次启动随机生成的
  令牌保护。
- LanToss 不连接任何由开发者或第三方运营的互联网服务，也不会为了广告或统计
  传输数据。
- Microsoft Store 可能会根据您的 Windows 诊断数据设置收集崩溃或诊断信息，
  Apple 可能会根据您的 Apple 设备分析设置收集崩溃或诊断信息；这些数据分别由
  Microsoft 或 Apple 处理，而非我们。
- 在 iOS 上，LanToss 仅在前台运行（以及系统提供的短暂后台宽限期以完成正在进行
  的传输），不在后台常驻文件服务。

### 付费与购买

- Windows 版 LanToss 通过 Microsoft Store 以一次性付费方式销售。购买、支付处理、
  退款及相关税费均由 Microsoft 处理，而非开发者。
- 通过 Apple App Store（macOS 或 iOS）分发时，购买、支付处理、退款及相关税费
  均由 Apple 处理，而非开发者。
- 我们不会接收或存储您的支付卡信息、账单地址或其他支付凭据。Microsoft 或 Apple
  可能根据会计和税务合规需要向我们提供订单、销售和付款报表；它们依据各自的隐私
  声明处理这些数据。
- LanToss 应用不包含订阅、应用内购买或广告。

### 权限说明

- **Windows 应用包：**声明本地网络能力，用于在局域网内发现设备和传输文件。应用
  以完全信任桌面程序方式运行，以便提供原生窗口、系统文件/文件夹选择器、托盘图标
  和文件访问能力。
- **macOS（App Store）：**在 App Sandbox 中运行，使用网络客户端/服务器权限、
  用户选择文件和「下载」文件夹的读写权限、为自定义保存目录保存的 app-scoped
  bookmark，并可选使用 Apple 的 Multicast Networking 权限进行局域网发现；macOS
  要求时还会询问「本地网络」访问权限。
- **iOS：**为发现设备和传输文件，会请求「本地网络」权限（包括 Bonjour
  `_lantoss._tcp`）。仅当您通过系统文件选择器选取照片时才请求照片图库权限；
  LanToss 不会扫描您的图库。接收的文件保存在应用的 `Documents/Received` 目录，
  并通过「文件」App 提供查看或导出。

### 儿童隐私

LanToss 不会有意收集任何人（包括儿童）的个人信息。

### 政策变更

如果本政策发生变化，我们会更新本页面并修改生效日期。由于 LanToss 不收集
联系方式，重大变更将在项目仓库中公告。

### 联系方式

如对本政策有疑问，请前往
<https://github.com/rainrambler/LanToss/issues> 留言。
