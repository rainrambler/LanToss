# LanToss Privacy Policy / 隐私政策

**Effective date / 生效日期:** 2026-12-20  
**Developer / 开发者:** VeriToken  
**App / 应用:** LanToss (Microsoft Store package `VeriToken.LanToss`)

## English

LanToss is a peer-to-peer local-network file transfer tool. We designed it so that
your files and usage stay on your own devices.

### Data we collect

- We do **not** collect, receive, sell, rent, or share any personal data.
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
- files you receive, saved to the folder you configured.

This information stays on your device and can be removed by uninstalling LanToss
or deleting its local data.

### Network activity

- LanToss uses UDP multicast on the local network to discover other LanToss
  devices and opens TCP/TLS connections directly to peers on the local network
  (or to an address you enter manually).
- LanToss opens a local web interface bound to `127.0.0.1`.
- LanToss does not connect to any developer-operated or third-party internet
  service, and it does not transmit data for advertising or analytics.
- Microsoft Store may collect crash or diagnostic information according to your
  Windows diagnostic data settings. That data is handled by Microsoft, not us.

### Permissions

The Windows package declares local-network capabilities so it can discover and
transfer files on your LAN. It also uses full-trust desktop execution to provide
its native window, system file/folder pickers, tray icon, and file access.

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

- 我们**不收集、不接收、不出售、不出租、不共享**任何个人数据。
- 没有用户账户、云端上传、遥测、统计分析、广告或崩溃上报服务。
- 您发送的文件只在局域网内的设备之间直接传输，不会经过、存储于或暴露给我们的
  服务器。
- 开发者无法访问您的文件、设备名称、配置或传输历史。

### 存储在您设备上的信息

LanToss 仅在本地保存以下内容：

- 设备显示名称、端口、保存目录、界面语言等设置；
- 本地生成的设备标识和 TLS 证书，以及您选择信任的对端设备指纹；
- 最近的传输记录和手动添加的设备；
- 您接收的文件（保存在您设置的目录中）。

这些信息只保存在您的设备上；卸载 LanToss 或删除其本地数据即可移除。

### 网络活动

- LanToss 使用局域网 UDP 组播发现其他 LanToss 设备，并直接与局域网内的对端
  （或您手动输入的地址）建立 TCP/TLS 连接。
- LanToss 在 `127.0.0.1` 上提供仅限本机访问的网页界面。
- LanToss 不连接任何由开发者或第三方运营的互联网服务，也不会为了广告或统计
  传输数据。
- Microsoft Store 可能会根据您的 Windows 诊断数据设置收集崩溃或诊断信息，该
  数据由 Microsoft 处理，而非我们。

### 权限说明

Windows 应用包声明本地网络能力，用于在局域网内发现设备和传输文件。应用以
完全信任桌面程序方式运行，以便提供原生窗口、系统文件/文件夹选择器、托盘图标
和文件访问能力。

### 儿童隐私

LanToss 不会有意收集任何人（包括儿童）的个人信息。

### 政策变更

如果本政策发生变化，我们会更新本页面并修改生效日期。由于 LanToss 不收集
联系方式，重大变更将在项目仓库中公告。

### 联系方式

如对本政策有疑问，请前往
<https://github.com/rainrambler/LanToss/issues> 留言。
