# Troubleshooting

## Devices do not discover each other

1. Confirm both devices are on the **same subnet** and the same Wi-Fi/LAN.
2. Set the network to **Private** on Windows; guest/Public networks restrict
   inbound traffic.
3. Check the router for **AP isolation / client isolation**.
4. Make sure LocalSend is not running: it also uses TCP/UDP `53317`.
5. Allow UDP `53317` and TCP `53317` in the local firewall.
6. Use **手动添加** with `IP[:端口]`; transfer does not depend on discovery.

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

### `error: failed to run custom build command for ring`

Install a C toolchain and the Android NDK when cross-compiling. On Linux:

```bash
sudo apt install build-essential pkg-config
```

On Windows, use the Visual Studio Build Tools "Desktop development with C++"
workload.

### Windows: `cl: Command line error D8050: cannot execute c1.dll`

Some MSVC installations refuse to start the C front end (`c1.dll`) when Cargo
spawns `cl.exe` with debug info enabled (`-Z7`), which aborts the `ring` build
script. The very same command succeeds from an interactive shell, so the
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
