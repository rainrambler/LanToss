# Troubleshooting

## Devices do not discover each other

1. Confirm both devices are on the **same subnet** and the same Wi-Fi/LAN.
2. Set the network to **Private** on Windows; guest/Public networks restrict
   inbound traffic.
3. On macOS, allow **Local Network** access when the system asks (System
   Settings → Privacy & Security → Local Network). Without it UDP `53317`
   multicast never leaves the app.
4. Check the router for **AP isolation / client isolation**.
5. Make sure LocalSend is not running: it also uses TCP/UDP `53317`.
6. Allow UDP `53317` and TCP `53317` in the local firewall.
7. Use **手动添加** with `IP[:端口]`; transfer does not depend on discovery.

Logs are written to the terminal. Run with `RUST_LOG=lantoss=debug` for more
detail:

```bash
RUST_LOG=lantoss=debug lantoss --web --no-open
```

## Windows: manual connection fails with `os error 10013`

`10013` is Windows `WSAEACCES`. A common cause is Malwarebytes Windows Firewall
Control (or another firewall) blocking the release executable's outbound
connection. `Test-NetConnection <ip> -Port 53317` may succeed while LanToss is
still blocked.

Typical evidence:

- `target\debug\lantoss.exe` works but `target\release\lantoss.exe` does not;
- firewall rules exist only for the debug path;
- other browsers/apps connect normally.

Run the helper from an **elevated** PowerShell:

```powershell
.\scripts\firewall-lantoss.ps1
```

Or add rules manually for `target\release\lantoss.exe`:

- Outbound Allow, TCP + UDP, remote port `53317`, all profiles;
- Inbound Allow, TCP + UDP, local port `53317`, all profiles.

If the problem persists, temporarily set the firewall to low filtering to
confirm, then restore it and keep the program rules.

## Windows: dragging files into the window shows the "forbidden" cursor

This happens when LanToss runs **as administrator**. Windows User Interface
Privilege Isolation (UIPI) blocks drag-and-drop from Explorer (medium integrity)
into an elevated process (high integrity), so the cursor turns into a red
"no drop" sign and the window never receives the files. This is a Windows
security restriction, not a LanToss bug; macOS has no equivalent, which is why
the same build works there.

Fix it by starting LanToss without elevation:

- launch `lantoss.exe` normally instead of "Run as administrator";
- clear *Properties → Compatibility → Run this program as an administrator* if
  it is ticked;
- an elevated terminal (e.g. an admin PowerShell) also makes the child process
  elevated, so launch from a normal shell.

While elevated you can still add files with the **Choose files** / **Choose
folder** buttons in the drop area; the native window shows a notice explaining
this.

## Transfer is slow

Both ends must run the current build. Older builds read files in 4 KiB chunks,
which becomes very slow at Wi-Fi RTT. Current builds use 256 KiB chunks,
256 KiB hyper buffers, a 256 KiB receive buffer, and `TCP_NODELAY`.

Check in this order:

1. **Wi-Fi band / signal** — prefer 5 GHz on both devices; check the Mac's
   Option-click Wi-Fi Tx Rate and Android's link speed.
2. **VPN / proxy / Bluetooth tethering** — disable them for the test.
3. **Android file source** — files chosen from Google Drive/OneDrive are read
   from the cloud; copy them locally first.
4. **Storage** — slow SD cards or a nearly full disk cap the receive rate.
5. **Many small files** — each file opens a new TLS connection; pack many files
   into one archive if handshake overhead dominates.
6. **Baseline** — use `iperf3` or a large file between two other devices on the
   same Wi-Fi. If the baseline is also ~1 MB/s, the bottleneck is the network.

The UI and CLI display the measured rate. A single large file is the best test.

## `53317` is already in use

LocalSend uses the same default port. Quit LocalSend completely, or change the
TCP API port:

```bash
lantoss --port 54317 --ui-port 54318
```

Then connect manually with `IP:54317`. UDP discovery still uses the fixed group
port `53317`, so running both apps at once can still cause discovery noise.

## Android files are not in Downloads

Received files go to the public Download folder, one sub-folder per transfer:

```text
/storage/emulated/0/Download/<sender>-<YYYYMMDD>-<HHMMSS>/
```

Android 11+ only lets an app write there with "all files access". Grant it when
the app asks, or later from *Settings → Apps → LanToss → Special app access →
All files access*. The in-app folder button in the top bar opens the directory.

Without the permission LanToss falls back to app-specific external storage:

```text
Android/data/com.lantoss.app/files/Download/
```

Pull from there with ADB if needed:

```bash
adb pull /sdcard/Android/data/com.lantoss.app/files/Download
```

## Android cannot select a folder

The WebView document picker supports multiple files, not directory trees. The
folder button is hidden in the Android shell. Select the files individually or
send a zip archive.

## Build issues

### `error: failed to run custom build command for aws-lc-sys`

`aws-lc-sys` (the provider behind ML-KEM and ML-DSA) compiles AWS-LC through
CMake. Install CMake plus a C toolchain.

On Linux:

```bash
sudo apt install build-essential cmake
```

On macOS, install the Xcode command-line tools and CMake (`brew install cmake`).

On Windows, use the Visual Studio Build Tools "Desktop development with C++"
workload; CMake ships with Visual Studio. NASM is downloaded automatically by
the `prebuilt-nasm` feature enabled through rustls, so a separate NASM install
is not required.

### Android: `aws-lc-sys` cannot find the NDK, CMake, or Ninja

Cross-compiling `aws-lc-sys` needs the NDK root plus a generator and compiler
that CMake can use. The NDK names its clang wrapper with an API suffix
(`aarch64-linux-android26-clang`) and ships no `aarch64-linux-android-ar`, so a
hand-written `cargo build`/`cargo rustc` fails unless both are exported:

```text
error: failed to run custom build command for `aws-lc-sys v0.46.0`
CMake Error: ... CMAKE_C_COMPILER not set
```

Point the variables at the NDK, using the underscore form of the triple:

```powershell
$ndkRoot = "$env:ANDROID_HOME\ndk\28.2.13676358"
$bin = "$ndkRoot\toolchains\llvm\prebuilt\windows-x86_64\bin"
$env:ANDROID_NDK_ROOT = $ndkRoot
$env:ANDROID_NDK = $ndkRoot
$env:CMAKE_GENERATOR = "Ninja"
$env:PATH = "$env:ANDROID_HOME\cmake\3.22.1\bin;$env:PATH"
$env:CC_aarch64_linux_android = "$bin\aarch64-linux-android26-clang.cmd"
$env:AR_aarch64_linux_android = "$bin\llvm-ar.exe"
```

Repeat for `x86_64_linux_android`. `android\build-rust.ps1` (and therefore
`android\build.ps1`) exports these automatically, and the release workflow does
the same on Linux, so prefer those over invoking cargo for an Android target by
hand.

### Android: `clang: error: unable to make temporary file: Permission denied`

Nested build processes create temporary files while compiling AWS-LC. On
Windows, a temp directory they cannot write to makes clang fail with
`unable to make temporary file: Permission denied`, even though the same files
compile from an interactive shell.

`android\build-rust.ps1` sets `TEMP`, `TMP` and `TMPDIR` to
`target\android-tmp` for the duration of the cross-build and restores them
afterwards, so `.\android\build.ps1` works even when the inherited temp
directory is restricted. If you invoke `cargo rustc` manually, point the same
three variables at a writable directory yourself:

```powershell
$tmp = "D:\path\to\LanToss\target\android-tmp"
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
$env:TEMP = $tmp; $env:TMP = $tmp; $env:TMPDIR = $tmp
```

### Windows: `cl: Command line error D8050: cannot execute c1.dll`

Some MSVC installations refuse to start the C front end (`c1.dll`) when Cargo
spawns `cl.exe` with debug info enabled (`-Z7`), which aborts native `cc` build
scripts. The very same command succeeds from an interactive shell, so the
failure depends on the parent process — antivirus or endpoint policy
interference is the usual cause, and CI is unaffected.

Let `cc` skip its default flags and keep the dynamic CRT explicit:

```powershell
$env:CRATE_CC_NO_DEFAULTS = "1"
$env:CFLAGS_x86_64_pc_windows_msvc = "-MD"
cargo check --all-targets
```

Dropping `-MD` (running with only `CRATE_CC_NO_DEFAULTS=1`) links the C objects
against the static CRT and produces `LNK4098: defaultlib 'LIBCMT' conflicts`.

### macOS: `LanToss.app` is blocked by Gatekeeper

`scripts/build-macos.sh` signs ad hoc by default. That is enough on the Mac that
built the app; downloaded copies trigger "Apple could not verify …" or "is
damaged and can't be opened". Either right-click the app → **Open** once, clear
the quarantine flag, or ship a notarized build:

```bash
xattr -dr com.apple.quarantine dist/LanToss.app
./scripts/build-macos.sh --sign "Developer ID Application: Name (TEAMID)"
ditto -c -k --keepParent dist/LanToss.app dist/LanToss-macos.zip
xcrun notarytool submit dist/LanToss-macos.zip --wait \
  --apple-id <id> --team-id <team> --password <app-specific-password>
xcrun stapler staple dist/LanToss.app
```

A single-architecture bundle only runs on that architecture; build with
`./scripts/build-macos.sh --universal` (requires
`rustup target add x86_64-apple-darwin`) when the app must run on both Apple
Silicon and Intel Macs.

### eframe / OpenGL on Linux

Install the usual desktop development packages for your distribution, for
example:

```bash
sudo apt install libgl1-mesa-dev libxkbcommon-dev libgtk-3-dev
```

For a headless build, disable the native feature:

```bash
cargo build --release --no-default-features
```
