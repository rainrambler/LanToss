# Changelog

All notable changes are documented here. This project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- `scripts/build-windows.ps1` builds the Windows release executable into
  `dist/LanToss-windows-<arch>.exe` (optionally zipped) and prints the
  checksum, matching `scripts/build-macos.sh` and `android/build.ps1`.
- `.github/workflows/release.yml` runs on `v*` tags (or manually): it re-runs
  the format/clippy/test gate, builds Windows, Android and macOS artifacts, and
  publishes them as a GitHub release.
- Text messages: the send card gained a 文件 / 文本 switch, and a pasted message
  is delivered as a one-file transfer carrying `kind: "text"`. The receiver can
  read the full text and copy it from the transfer card or history; the message
  is also stored as a `.txt` in the receive folder. Peers that predate the field
  simply receive a `.txt`, so mixed-version transfers keep working. The switch
  exists in both the browser UI and the native egui window.
- Windows executables embed `assets/lantoss.ico`, so Explorer, the taskbar and
  the native window all show the LanToss icon instead of the generic Rust icon.
- macOS: `scripts/build-macos.sh` packages the release build into a signed
  `dist/LanToss.app` bundle with an `Info.plist`, the new
  `assets/lantoss.icns` icon and an optional `--universal` Apple Silicon +
  Intel binary.
- Release builds use the Windows GUI subsystem: double-clicking `lantoss.exe`
  only opens the native window. Starting it from a terminal re-attaches to that
  console, so the startup banner, logs and CLI output stay visible.

### Fixed

- Android cross-builds no longer fail while assembling `ring`'s pregenerated
  `.S` files: `android/build-rust.ps1` now points `TEMP`/`TMP`/`TMPDIR` at a
  writable directory inside `target/` for the Rust build. NDK clang creates a
  temporary preprocessed `.s` file there and otherwise fails with
  `unable to make temporary file: Permission denied` when the inherited temp
  directory is not writable by the build's child processes.
- Android cross-builds no longer fail in `ring`'s build script: the NDK's
  compiler and archiver are now exported as `CC_<triple>`/`AR_<triple>` next to
  the linker. `cc` looks for `<triple>-clang` and `<triple>-ar` on `PATH`, which
  the NDK does not provide; the release workflow now matches
  `android/build-rust.ps1`.
- The native desktop window now talks to the real system clipboard. eframe was
  built with `default-features = false` and without its `clipboard` feature, so
  egui fell back to an in-process buffer: Ctrl+V could not paste text copied
  from other apps (and Ctrl+C did not reach them) in any field, including the
  "附一句话" message box and the settings inputs.
- Trusting a device from the receive prompt now also enables
  `autoAcceptTrusted`, so the next transfer from that device really is accepted
  without another confirmation.
- Android reads `settings.json` at startup instead of rebuilding `Settings`
  from hardcoded defaults, which silently reset `autoAcceptTrusted` (and the
  user's alias and open-folder preference) on every app launch.
- Windows: dragging files into the native window while LanToss runs as
  administrator showed the red "no drop" cursor and never added the files.
  Windows UIPI blocks drops from Explorer into a higher-integrity process, so
  this cannot be worked around; the send card now detects elevation, logs it,
  and explains the restriction instead of inviting a drop, and
  `docs/TROUBLESHOOTING.md` documents how to restore drag-and-drop by starting
  LanToss without administrator rights. macOS has no such restriction, which is
  why the same build worked there.

### Changed

- Dependencies refreshed: `dirs` 7 and `rcgen` 0.14. PEM parsing moved to
  `rustls-pki-types`, which drops the unmaintained `rustls-pemfile`
  (RUSTSEC-2025-0134), and the unused `thiserror` dependency is gone.
- Android saves received files into the public Download folder
  (`/storage/emulated/0/Download`) instead of the app-private directory, so they
  are visible in any file manager; without "all files access" it still falls back
  to `Android/data/com.lantoss.app/files/Download/`. A top-bar folder button opens
  the directory through the system file manager.
- Receive folders are named `<sender>-<date>-<time>` instead of
  `LanToss-<sender>-<date>-<time>`, on every platform.
- Renamed the project to **LanToss** (`lantoss/1`, `com.lantoss.app`).
- New black / white / gray / red visual language across desktop, Web and
  Android.
- Repository prepared for open-source collaboration (MIT, docs, CI, templates).

### Performance

- File uploads use 256 KiB stream chunks instead of 4 KiB.
- Receive path uses a 256 KiB `BufWriter`.
- hyper buffers raised to 256 KiB and `TCP_NODELAY` set on accepted sockets.

## [0.1.0] - 2026-10-29

### Added

- Rust LAN transfer daemon with UDP discovery and mutual TLS.
- eframe/egui desktop UI.
- Embedded browser UI and local token-protected API.
- CLI sender with progress and wait-for-accept.
- Trusted peers, history, cancellation and path sanitization.
- Android app with foreground service, JNI bridge and document picker.
