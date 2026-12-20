# 打包并提交到 Microsoft Store

本文说明如何把 LanToss 的 Windows 桌面版打包成 MSIX 并提交到 Microsoft Store。
项目已经包含清单、Store 图标资源和构建脚本，通常只需一条命令生成安装包。

## 1. 身份信息与前提

Partner Center 中该产品的身份信息已经写入
`packaging/windows-store/AppxManifest.xml`：

| 字段 | 值 |
| --- | --- |
| `Package/Identity/Name` | `VeriToken.LanToss` |
| `Package/Identity/Publisher` | `CN=6A789E0F-E2A4-4AA3-BF18-D79400E7AEA4` |
| `Package/Properties/PublisherDisplayName` | `VeriToken` |
| `Package/Properties/DisplayName` | `LanToss`（需与 Partner Center 中预留的应用名称一致） |
| 架构 | `x64` |
| 首次提交版本 | `1.0.0.0` |

> **注意版本号**：Microsoft Store 要求版本号为四段 `Major.Minor.Build.Revision`，每段
> 0–65535，**第一段不能为 0，第四段必须为 0**。Cargo 版本 `0.1.1` 不能直接用作包版本，
> 因此首次提交使用 `1.0.0.0`，以后每次更新递增（例如 `1.0.1.0`、`1.1.0.0`）。

个人开发者账户 `xinway@msn.com` 可以正常创建提交，但要注意：

- **本应用采用一次性付费模式**：Partner Center 中应选择付费价格档位，而不是
  `Free`。购买、许可证、退款和税费由 Microsoft Store 处理；应用内没有许可证
  校验、订阅或内购功能。
- **付费前必须完成收款和税务资料**：在 Partner Center 的
  **Payout and tax profile** 中完成税务资料、银行/收款账户设置并等待验证。还请
  在 Partner Center 核实个人开发者账户在当前地区/业务模式下是否具备销售付费应用
  的资格；如属商业经营性质，Microsoft 可能要求 Company 开发者账户。
- **已有免费用户（如先免费上架后再改付费）**：已获取的用户通常会保留已获得的
  许可证，新用户按新价格购买；具体以 Partner Center 在调价提交时的提示和条款
  为准。首次提交直接设为付费最简单。
- **首次发布必须在 Partner Center 网页端完成**：Microsoft Store Developer CLI
  （`msstore`）不能创建首次提交，且它使用 Microsoft Entra ID 凭据而不是个人
  Microsoft 账户（MSA）。另外，目前 CLI 的更新操作只支持免费产品，付费产品应
  继续通过 Partner Center 网页端（或 Store Submission API）发布更新。
- 需要有效的开发者账户、已经预留应用名称 `LanToss`，并完成账户验证。
- Desktop Bridge / Win32 MSIX 应用即使不收集任何数据，也必须在 Partner Center
  填写**隐私政策 URL**。仓库已提供 `PRIVACY.md` 和 `website/privacy.html`。
- 提交的 MSIX **不需要**用受信任 CA 的代码签名证书签名：Microsoft Store 会在认证
  通过后自动重新签名。本地侧载测试时再用自签名证书即可。

> **关于开源与免费构建**：项目仍以 MIT 许可开源，GitHub Releases 的便携版与源码
> 构建仍可免费获取；`website/index.html`、`README.md` 和 `README.zh.md` 已注明
> Microsoft Store 版本为一次性付费。如果希望付费版避免与免费构建直接竞争，可以
> 停止在 GitHub Releases 发布 Windows 二进制，但已发布版本仍受 MIT 许可约束。

## 2. 构建 MSIX 包

要求：

- Rust 1.95+（`cargo`）
- Windows 10/11 SDK（提供 `makeappx.exe`，位于
  `C:\Program Files (x86)\Windows Kits\10\bin\<版本>\x64\`）
- 仅在本地测试签名时需要 `signtool.exe` 和 PowerShell 的 `New-SelfSignedCertificate`

在仓库根目录执行：

```powershell
.\scripts\build-msix.ps1
```

脚本会：

1. 运行 `cargo build --release --locked`；
2. 把 `target\release\lantoss.exe`、清单和 Store 图标放入
   `target\msix\stage`；
3. 用 `makeappx pack /h SHA256` 生成
   `dist\LanToss-1.0.0.0-x64.msix`；
4. 输出文件大小和 SHA-256。

指定新版本（用于后续更新）：

```powershell
.\scripts\build-msix.ps1 -Version 1.0.1.0
```

如果已经构建过 release 可执行文件，可跳过 Cargo 编译：

```powershell
.\scripts\build-msix.ps1 -Version 1.0.0.0 -SkipBuild
```

重新生成 Store 图标（仅在修改 `scripts/make-icon.py` 后需要）：

```powershell
python .\scripts\make-store-assets.py
```

相关文件：

| 文件 | 用途 |
| --- | --- |
| `packaging/windows-store/AppxManifest.xml` | MSIX 清单：身份、`runFullTrust`、网络能力、图标 |
| `packaging/windows-store/Assets/*.png` | 包内磁贴、StoreLogo、启动画面 PNG |
| `packaging/windows-store/Listing/AppTileIcon300x300.png` | Partner Center 商店列表用 300×300 图标 |
| `packaging/windows-store/STORE-LISTING.md` | 可直接粘贴到 Partner Center 的中英文文案和认证说明 |
| `packaging/windows-store/Screenshots/en-US/*.png`、`zh-CN/*.png` | 商店截图（各 6 张，1680×980，已脱敏） |
| `scripts/build-msix.ps1` | 构建并打包 MSIX |
| `scripts/make-store-assets.py` | 从现有图标设计生成 Store PNG 资源 |
| `PRIVACY.md` / `website/privacy.html` | 隐私政策（Store 列表必填 URL） |

## 3. 本地测试（建议提交前完成）

### 3.1 生成测试签名包

Store 提交用上面的未签名包即可。本地安装测试用 `-Sign`（脚本会创建一个主题与
Publisher 一致的自签名开发证书并签名）：

```powershell
.\scripts\build-msix.ps1 -Sign
```

### 3.2 信任开发证书并安装

在当前用户下执行（无需管理员）：

```powershell
$publisher = "CN=6A789E0F-E2A4-4AA3-BF18-D79400E7AEA4"
$cert = Get-ChildItem Cert:\CurrentUser\My |
    Where-Object { $_.Subject -eq $publisher } |
    Sort-Object NotAfter -Descending |
    Select-Object -First 1
Export-Certificate -Cert $cert -FilePath .\dist\LanToss-Dev.cer
Import-Certificate -FilePath .\dist\LanToss-Dev.cer -CertStoreLocation Cert:\CurrentUser\TrustedPeople
Add-AppxPackage .\dist\LanToss-1.0.0.0-x64.msix
```

启动开始菜单中的 **LanToss**，验证原生窗口、托盘、文件选择器、局域网发现和双机
收发。卸载测试包：

```powershell
Get-AppxPackage VeriToken.LanToss | Remove-AppxPackage
```

注意：MSIX 打包运行时，设置、证书等写入 `%APPDATA%` 的数据会被 Windows 重定向到
`%LOCALAPPDATA%\Packages\VeriToken.LanToss_*\LocalCache\Roaming\LanToss`，这是正常
的 MSIX 行为；默认接收目录仍为用户「下载\LanToss」。

### 3.3 Windows App Certification Kit

提交前建议运行 Windows App Certification Kit（WACK）检查：

```powershell
& "C:\Program Files (x86)\Windows Kits\10\App Certification Kit\appcert.exe"
```

（也可以运行 `appcertui.exe` 使用图形界面，选择已安装的 LanToss 包。）常见需要
留意但属于预期的情况是 `runFullTrust` 受限能力，提交时在 Partner Center 的
Submission options 中粘贴 `STORE-LISTING.md` 里的说明即可。

## 4. 提交到 Partner Center（首次发布）

1. 用 `xinway@msn.com` 登录 <https://partner.microsoft.com/dashboard>，进入 LanToss
   产品页；确认应用名称已预留，且 **Product identity** 与上面的表完全一致（大小写
   和空格都要一致）。
2. 点击 **Start submission** 创建提交，逐项完成：
   - **Payout and tax profile**（若尚未完成）：先完成收款和税务资料；否则提交
     付费价格时可能被阻止。该入口位于 Partner Center 的账户设置中。
   - **Pricing and availability**：在 **Base price** 选择一个付费价格档位（最低约
     0.99 USD，**不要选 Free**），按需设置市场、按市场覆盖价格和促销；本应用为
     **一次性付费**，不配置订阅或内购。**Free trial** 保持 **No free trial**
     （如未来要提供试用，需先配置试用并在应用中实现限制逻辑）。
   - **Properties**：类别选 **Utilities & tools**（或相近类别）；填写隐私政策 URL：
     `https://github.com/rainrambler/LanToss/blob/main/PRIVACY.md`
     （如果启用了 GitHub Pages 并部署 `website/`，也可以填
     `https://rainrambler.github.io/LanToss/privacy.html`）；网站和 support 可填
     `https://github.com/rainrambler/LanToss` 和 Issues 链接。
   - **Age ratings**：完成年龄分级问卷（应用无广告、无应用内购买、无用户生成内容，
     通常对应 3+ / Everyone；付费下载由 Store 处理）。
   - **Packages**：上传 `dist\LanToss-1.0.0.0-x64.msix`。未签名包可直接上传，
     Partner Center 校验通过后显示 Validated；Store 发布时会自动签名。确认设备系列
     勾选 Windows 10/11 Desktop。
   - **Store listings**：至少完成一个语言（例如 English (United States)）；文案直接
     复制 `packaging/windows-store/STORE-LISTING.md`。截图上传
     `packaging/windows-store/Screenshots/en-US/`（英文列表）和
     `packaging/windows-store/Screenshots/zh-CN/`（简体中文列表）中的 6 张 PNG：
     `01-devices-and-send.png`、`02-incoming-request.png`、`03-live-transfer.png`、
     `04-recent-history.png`、`05-settings.png`、`06-add-device.png`。均为
     1680×980，满足 Desktop 最小 1366×768；已使用合成设备名、IP、文件名和
     `C:\Users\Public\LanToss\...` 路径脱敏。`website/assets/*.png` 只有 1200 宽，
     不满足要求，不要上传。Store logo 上传
     `packaging/windows-store/Listing/AppTileIcon300x300.png`。
   - **Submission options**：如果要求解释受限能力 `runFullTrust`，粘贴
     `STORE-LISTING.md` 中的 “Restricted capability justification”和 “Notes for
     certification”。建议在认证说明中说明局域网端口用途、无遥测、无需测试账号以及
     测试方法。
3. 点击 **Submit for certification** 提交认证，等待审核结果；通过后 Microsoft Store
   会自动签名并发布。
4. 如果认证被拒，按 Partner Center 的失败报告修复后重新打包并递增版本号再次提交。

> 隐私政策 URL 需要公网可访问。仓库目前是公开的，因此 GitHub blob 链接可直接使用；
> 如果以后改为私有仓库，请把 `website/` 部署到 GitHub Pages 或其他公开站点后再填
> 对应网页地址。

## 5. 后续更新（付费产品）

更新流程：

1. 提高包版本号（四段格式，第一段非 0、第四段为 0，且高于已发布版本）；
2. 执行 `.\scripts\build-msix.ps1 -Version <新版本>`；
3. 在 Partner Center 创建新提交，上传新的 `.msix`，确认定价和商店列表后提交认证。

> **关于 Microsoft Store Developer CLI**：截至本文编写时，`msstore` CLI 的更新
> 操作仅支持免费产品，付费产品请使用 Partner Center 网页端或 Microsoft Store
> Submission API（`manage-app-submissions`）。CLI 的 `reconfigure` / `publish`
> 流程也不能代替首次 Partner Center 提交。若未来 Microsoft 为付费产品开放 CLI，
> 再按官方文档启用。

一次性付费产品不需要在每次发布时重新设置价格；如需调价，在 **Pricing and
availability** 中修改基础价格或按市场覆盖价格即可。价格调整通常只影响新购买，
已有购买用户的许可证以 Partner Center 的提示和条款为准。

## 6. 常见问题

- **能上传 `.exe` 吗？** 本流程提交的是 `.msix`（推荐格式）。不要上传
  `dist/LanToss-windows-x64.exe`。
- **一次性付费需要改应用代码吗？** 不需要。Store 负责向付费用户授予许可证并阻止
  未购买用户安装；应用内不需要写许可证校验、订阅或内购代码。只有免费试用、内购
  解锁或订阅才需要调用 `Windows.Services.Store` API。
- **个人开发者账户可以卖付费应用吗？** 需要先在 Partner Center 完成收款和税务
  资料，并确认账户资格；如以商业经营方式发行，Microsoft 可能要求 Company 账户。
- **已经免费上架后能改成付费吗？** 可以创建新提交并调整价格；已有免费用户的许可
  通常保留，新用户按新价格获取，具体以 Partner Center 提示为准。
- **需要购买代码签名证书吗？** MSIX 提交给 Store 不需要；Store 会重新签名。只有
  在 Store 之外分发 MSIX 时才需要受信任 CA 的证书。
- **`makeappx` 找不到？** 安装 Windows 10/11 SDK；脚本会自动在
  `Windows Kits\10\bin\<最新版本>\x64` 下查找，也支持通过 `WindowsSdkDir` 环境变量
  定位。
- **版本号报错？** 确保是四段数字，第一段非 0，第四段为 0；首次用 `1.0.0.0`，
  后续严格递增。
- **需要 ARM64 包吗？** 目前脚本只生成 `x64` 包；x64 包可在 Windows 11 ARM64 上
  通过系统兼容层运行。若以后需要原生 ARM64，需为
  `aarch64-pc-windows-msvc` 构建并扩展脚本生成单独的 arm64 包或 `.msixbundle`。
