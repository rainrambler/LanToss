# Changelog

All notable changes are documented here. This project follows
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Changed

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
