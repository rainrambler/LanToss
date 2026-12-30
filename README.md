<div align="center">

<img src="src/web/favicon.svg" width="76" alt="LanToss" />

# LanToss

**Peer-to-peer file transfer on your LAN. No cloud, no accounts, no size limits.**

[![Rust](https://img.shields.io/badge/Rust-1.95%2B-0a0a0a?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-e5484d.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux%20%7C%20Android%20%7C%20iOS-2b2b2f)](#platform-support)
[![Protocol](https://img.shields.io/badge/protocol-lantoss%2F1-55555c)](docs/PROTOCOL.md)
[![Post-quantum](https://img.shields.io/badge/post--quantum-ML--KEM--768%20%2B%20ML--DSA--65-e5484d)](docs/POST-QUANTUM.md)

**English** · [简体中文](README.zh.md)

</div>

LanToss is a cross-platform LAN file transfer tool written in Rust, **post-quantum
by default**. It follows the product ideas of [LANDrop](https://landrop.app/) and
[LocalSend](https://localsend.org/) but uses its own transfer protocol:

- Devices on the same LAN are discovered automatically over UDP multicast;
- Every transfer is protected by a **post-quantum TLS 1.3** stack: **X25519MLKEM768**
  hybrid key exchange (ML-KEM-768 + X25519) and **ML-DSA-65** self-signed device
  certificates with mandatory mutual authentication (mTLS), pinned by SHA-256
  fingerprint — **no classical fallback**;
- Files stream from the native desktop window, a browser, the command line, or the
  Android app straight to the peer's disk;
- The desktop, web, and Android front-ends share one Rust transfer core.

> The protocol is LanToss's own `lantoss/1` and is **not compatible with
> LocalSend / LANDrop**.

## Features

| Capability | Details |
| --- | --- |
| Post-quantum security | TLS 1.3 only over X25519MLKEM768, ML-DSA-65 mutual TLS identities, 256-bit records; no classical fallback |
| Native desktop UI | eframe/egui, system file/folder pickers, drag and drop, text messages |
| Android app | Native foreground service + JNI running the Rust core, system file picker, phone-friendly UI |
| Automatic discovery | UDP multicast `239.255.77.77:53317`, broadcast every 2 seconds |
| Manual pairing | Enter `IP[:port]` directly when discovery is blocked by a firewall |
| Files / folders | Relative directory structure is preserved; multi-select on Android |
| Text messages | Paste text and send it; the receiver can read the full text and copy it in one tap (also saved as `.txt`) |
| Streaming | Read and send as you go; receive into `.lantoss-part` and rename atomically when complete |
| Receive confirmation | Transfer starts only after the receiver accepts; trusted devices can be auto-accepted |
| Live progress | Shared by the native UI and pushed to the web UI via SSE, with speed and ETA |
| Identity fingerprint | Certificate fingerprint is pinned on first contact and rejected if it changes |
| No cloud | Files only travel between the two devices |
| CLI sending | `lantoss send` sends files or directories from a terminal |
| Local history | The last 100 completed/failed transfers, stored only on this device |

## Screenshots

Captured from the web UI, which shares its design with the native desktop and Android apps:

| Web UI | Incoming transfer |
| --- | --- |
| ![Web UI](website/assets/web-ui.png) | ![Incoming transfer](website/assets/incoming.png) |

<p align="center">
  <img src="website/assets/transfers.png" width="720" alt="Live transfer progress" />
</p>

## Platform support

| Platform | Status | Notes |
| --- | --- | --- |
| Windows 10/11 | ✅ Tested | Native egui + web UI + CLI |
| macOS | ✅ Tested | Native egui + web UI + CLI |
| Linux | ⚠️ Same code path, not verified in CI | Needs desktop dependencies such as OpenGL / GTK |
| Android 8.0+ | ✅ Tested | arm64-v8a / x86_64 APK |
| iOS 16+ | 🚧 Swift shell + Xcode project implemented; Xcode build/signing pending | Rust static library + Swift shell + WKWebView, see [docs/APP-STORE.md](docs/APP-STORE.md) and [docs/IOS.md](docs/IOS.md) |

Rust **1.95+**, edition 2024. The native desktop window needs a working OpenGL driver;
the post-quantum TLS stack requires CMake 3.20+ and a C toolchain (`aws-lc-sys`).

## Quick start

### Run the desktop app from source

```bash
git clone https://github.com/rainrambler/LanToss.git
cd LanToss
cargo build --release
./target/release/lantoss
```

Windows:

```powershell
cargo build --release
.\target\release\lantoss.exe
```

Release builds on Windows use the GUI subsystem: double-clicking `lantoss.exe` opens
only the native window without a console, and `assets/lantoss.ico` is embedded as the
Explorer, taskbar, and window icon. When launched from a terminal the program attaches
to that terminal, so startup messages, logs, and CLI output remain visible. Debug builds
keep the console for development.

Package the release artifact (writes `dist/LanToss-windows-x64.exe`; `-Zip` also builds
a zip and prints the checksums):

```powershell
.\scripts\build-windows.ps1
.\scripts\build-windows.ps1 -Zip
```

Build the Microsoft Store MSIX package (`dist/LanToss-1.0.0.0-x64.msix`) with
`.\scripts\build-msix.ps1`; see [docs/MICROSOFT-STORE.md](docs/MICROSOFT-STORE.md)
for packaging, local testing, and Partner Center submission steps. The Microsoft
Store edition is a one-time paid app; the source code and GitHub release builds
remain available under the MIT license.

Pushing a `v*` tag runs `.github/workflows/release.yml`, which builds the Windows,
Android, and macOS artifacts and creates a GitHub release.

On macOS you can package a standard `.app` (Xcode Command Line Tools required,
`xcode-select --install`):

```bash
./scripts/build-macos.sh             # current architecture
./scripts/build-macos.sh --universal # Apple Silicon + Intel
open dist/LanToss.app
```

The script builds the release binary and produces `dist/LanToss.app` with an
`Info.plist`, the `assets/lantoss.icns` icon, and an ad-hoc signature. Pass
`--no-sign` to skip signing, or `--sign "Developer ID Application: ..."` to use a
developer certificate. macOS asks for **Local Network** access on first launch; device
discovery only works after you allow it.

### App Store (macOS and iOS)

The Mac App Store build uses App Sandbox entitlements (`packaging/macos/`), a privacy
manifest (`packaging/app-store/PrivacyInfo.xcprivacy`), an embedded Mac App Store
provisioning profile, and produces a signed `.pkg`:

```bash
./scripts/build-macos-appstore.sh \
  --team-id TEAMID \
  --identity "Apple Distribution: Name (TEAMID)" \
  --installer-identity "3rd Party Mac Developer Installer: Name (TEAMID)" \
  --profile path/to/LanToss_Mac_App_Store.provisionprofile \
  --build-number 1
```

The iOS 16+ Swift + WKWebView shell lives in `ios/`. Build the Rust static library and
`LanToss.xcframework` with `./ios/build-rust.sh`, then open `ios/LanToss.xcodeproj` in
Xcode 16+ to run, archive, and upload. Full signing, sandbox/multicast entitlements,
App Review notes, privacy/export compliance, screenshots, and ready-to-paste listing
copy are in [docs/APP-STORE.md](docs/APP-STORE.md) and
[packaging/app-store/STORE-LISTING.md](packaging/app-store/STORE-LISTING.md).

By default LanToss opens the native egui window and starts the local web/API service:

```text
LanToss started
─────────────────────────────────────────
Device      My-Laptop  (192.168.1.23)
UI          http://127.0.0.1:53318
Transfer    https://192.168.1.23:53317
Save to     C:\Users\me\Downloads\LanToss
Config      C:\Users\me\AppData\Roaming\LanToss
Fingerprint A1B2:C3D4:...:9F00
─────────────────────────────────────────
Close the window or press Ctrl+C to quit
```

Start LanToss on the other device, pick the receiver, choose files, and send; the
transfer begins once the receiver confirms.

### Launch options

```bash
lantoss                 # native window (default)
lantoss --web           # browser UI, opened automatically
lantoss --web --no-open # start the service without opening a browser
lantoss --native        # explicitly request the native window
```

Build a lightweight version without egui:

```bash
cargo build --release --no-default-features
```

### Interface language

UI text comes from `assets/i18n/*.json` (design in `docs/I18N.md`). English is
the default; Deutsch / English / Español / Français / Italiano / 中文 are
supported:

- **Web**: open **Settings → Language** and pick a language; the choice is
  remembered in the browser. All six languages are fully translated for the web UI
  (native-window strings stay zh/en and fall back to English);
- **Android**: use the language picker in the top-right corner;
- **Native desktop**: open **Settings → Language** and pick Deutsch / English /
  Español / Français / Italiano / 中文. The choice is saved to the configuration
  file; Chinese and English are fully translated for now.

Fresh installs default to English; existing configurations keep their saved
language.

### Android

Download `LanToss-android.apk` from GitHub Releases, or build it yourself:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
.\android\build.ps1
```

Install:

```powershell
adb install -r .\dist\LanToss-android.apk
```

Android capabilities:

- Automatic discovery of desktops/other phones, or manual IP entry;
- Multi-select with the system file picker; sending and receiving use the same mTLS protocol;
- Foreground service + notification, so receiving keeps working in the background;
- Wi-Fi multicast lock to improve UDP discovery success;
- Responsive, phone-friendly UI.

Received files go to the public **Downloads** directory, one subfolder per transfer named
`<sender>-<date>-<time>`:

```text
/storage/emulated/0/Download/iPhone-20261102-183045/
```

Android 11+ requires the "All files access" permission to write to public directories;
the app asks once on first launch. Without it, files fall back to the app-specific
directory `Android/data/com.lantoss.app/files/Download/` (removed when the app is
uninstalled). The folder button in the top-right corner opens the save directory.

Selecting a whole folder is not supported on Android yet.

## Sending from the command line

The receiver still needs to be running LanToss and must confirm the transfer.

```bash
# Send a directory
lantoss send --to 192.168.1.23 ./photos

# Custom port and message
lantoss send --to 192.168.1.23:54317 --message "Project files" ./docs ./README.md

# Wait up to 120 seconds for confirmation (default: 600)
lantoss send --to 192.168.1.23 --wait 120 ./big.iso
```

Global options go before `send`:

```bash
lantoss --alias "Meeting room PC" --config-dir ./config send --to 192.168.1.23 ./slides
```

## Post-quantum cryptography

LanToss does not wait for Q-Day. Every peer connection is **post-quantum by
default** — there is no setting to enable and no classical mode to downgrade to:

| Layer | Algorithm | Standard / notes |
| --- | --- | --- |
| Transport | TLS 1.3 only | RFC 8446; TLS 1.2 is compiled out and rejected at config time |
| Key exchange | X25519MLKEM768 | FIPS 203 ML-KEM-768 hybridised with X25519; the only group offered |
| Device identity | ML-DSA-65 | FIPS 204; a self-signed certificate per device, mandatory mTLS both ways |
| Record protection | AES-256-GCM, ChaCha20-Poly1305 | 256-bit keys only; AES-128 is not offered |
| Identity pinning | SHA-256 fingerprint (TOFU) | Pinned on first contact; a changed fingerprint is rejected |

The hybrid key exchange is deliberate: if ML-KEM-768 is broken the classical
X25519 share still protects the handshake, and if X25519 falls to Shor's
algorithm the ML-KEM share still protects it. The `rustls` provider advertises
only these algorithms and rejects ECDSA / RSA / Ed25519 certificates, classical
key exchange and TLS 1.2 outright, so a peer cannot negotiate a weaker suite.

Why it matters: file transfers recorded today can be decrypted later by a
cryptographically relevant quantum computer — "harvest now, decrypt later".
LanToss closes that window today, without accounts, telemetry or cloud
dependencies.

See [docs/POST-QUANTUM.md](docs/POST-QUANTUM.md) for the design, migration and
verification coverage.

## Security model

- **Post-quantum mutual TLS**: every instance generates its own ML-DSA-65 self-signed
  certificate; client certificates are mandatory.
- **Quantum-resistant key exchange**: TLS 1.3 only, with X25519MLKEM768
  (ML-KEM-768 + X25519); TLS 1.2 and classical-only key exchange are disabled.
- **Fingerprint pinning (TOFU)**: the SHA-256 fingerprint of the certificate is recorded
  on first contact; a later change is rejected.
- **Path safety**: absolute paths, `..`, drive letters, and dangerous file names are
  rejected; writes stay inside the per-session directory.
- **Local UI protection**: the UI listens on `127.0.0.1` only, and `/api/*` requires the
  random `X-LanToss-Token` generated at startup.
- **No cloud**: no accounts, telemetry, or third-party servers.

See [docs/PROTOCOL.md](docs/PROTOCOL.md) for the full protocol design and
[docs/POST-QUANTUM.md](docs/POST-QUANTUM.md) for the post-quantum migration.

## Architecture

```text
┌──────────────────────────── Sender ────────────────────────────┐
│  eframe/egui native window ─┐                                  │
│  Browser (optional, :53318) ├──► AppState ── stream files ──► TLS│
│  CLI / Android JNI ─────────┘                                  │
└───────────────────────────────┬────────────────────────────────┘
                                │ HTTPS + mTLS
┌───────────────────────────────▼────────────────────────────────┐
│  Receiver (Rust) ── verify token ── write .lantoss-part        │
│                                 └── SHA-256 ── atomic rename   │
└────────────────────────────────────────────────────────────────┘
```

- Discovery: UDP multicast on port `53317`;
- Transfer API: TCP + TLS on port `53317`;
- Local UI: HTTP bound to `127.0.0.1:53318` only;
- Android: Kotlin foreground service + WebView UI + JNI into the Rust core.

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for details.

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Two-instance desktop end-to-end test:

```powershell
.\scripts\e2e.ps1
```

Android builds require Android SDK 36, NDK 28, JDK 17+, and the Rust Android targets.
See [android/build-rust.ps1](android/build-rust.ps1) and
[android/build.ps1](android/build.ps1).

### Project layout

```text
src/
  main.rs          CLI, startup, platform dispatch
  native.rs        eframe/egui desktop UI
  macos.rs         macOS AppKit helpers (Finder open, sandbox paths/bookmarks)
  android_jni.rs   Android JNI entry points
  ios.rs           iOS C ABI for the Swift shell
  http.rs          HTTP service for peers and the local UI
  client.rs        mTLS HTTP client
  state.rs         devices, transfers, history, trust
  discovery.rs     UDP multicast discovery
  tls.rs           self-signed certificates and pinning
  config.rs        settings, identity, path fallback
  scan.rs          file/directory scanning
  i18n.rs          string-catalog runtime (assets/i18n/*.json, generated by build.rs)
  web/             framework-free embedded web UI
android/           Gradle project and Kotlin/Java shell
ios/               Xcode project and Swift/WKWebView shell
packaging/         App Store entitlements, privacy manifest, store metadata
docs/              screenshots and design documents
scripts/           E2E and firewall helper scripts
tests/             integration tests
website/           English official website (static, deployable via GitHub Pages)
```

## Troubleshooting

- Discovery fails / manual connection returns `os error 10013`
- Slow transfers (200 KB/s ~ 1 MB/s)
- LocalSend port conflict
- Where Android files are saved

See [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) for causes and fixes.

## Contributing

Issues and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) and
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) first.

For security issues, do not open a public issue; report them privately as described in
[SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) © 2026 LanToss contributors

## Acknowledgements

- Product ideas inspired by [LANDrop](https://landrop.app/) and [LocalSend](https://localsend.org/);
- Desktop UI built with [egui](https://github.com/emilk/egui) / [eframe](https://github.com/emilk/egui/tree/master/crates/eframe);
- TLS, HTTP, and the async runtime use [rustls](https://github.com/rustls/rustls)
  with [aws-lc-rs](https://github.com/aws/aws-lc-rs) for ML-KEM/ML-DSA,
  [hyper](https://hyper.rs/), and [Tokio](https://tokio.rs/).
