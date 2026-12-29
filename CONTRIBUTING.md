# Contributing to LanToss

Thanks for taking the time to contribute.

## Before you start

- Search existing issues and pull requests.
- For larger changes, open an issue first so the approach can be discussed.
- Security issues must follow [SECURITY.md](SECURITY.md), not public issues.

## Development setup

Requirements:

- Rust 1.95+ (stable)
- CMake 3.20+ and a C toolchain (required by `aws-lc-sys` for ML-KEM/ML-DSA)
- A desktop OpenGL driver for native UI builds
- Android SDK 36 / NDK 28 / JDK 17+ only if you work on the Android shell
  (CMake and Ninja from the SDK are used for the Android `aws-lc-sys` build)

Build and run:

```bash
cargo build
cargo run
```

Headless/Web build:

```bash
cargo run --no-default-features -- --web --no-open
```

On Windows, `build.rs` embeds `assets/lantoss.ico` plus version metadata with the
Windows SDK resource compiler (`rc.exe`), so the executable and taskbar show the
LanToss icon; release builds also use the GUI subsystem and start without a
console window. The Web favicon (`src/web/favicon.svg`) is the source artwork for
every platform icon: regenerate `assets/lantoss.ico` and `assets/lantoss.icns`
with `python scripts/make-icon.py`, then refresh the Microsoft Store tiles with
`python scripts/make-store-assets.py`. On macOS `make-icon.py` also feeds
`iconutil` so the `.icns` gets every small slot. Keep the native window icon
(`app_icon` in `src/native.rs`) and the Android vector drawables in sync when the
favicon geometry changes.

## Checks

Run these before opening a pull request:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The minimum supported Rust version (1.95) is checked in CI. Install the
toolchain and run the same check locally:

```bash
rustup toolchain install 1.95.0
cargo +1.95.0 check --locked --no-default-features --all-targets
```

Windows end-to-end transfer test:

```powershell
.\scripts\e2e.ps1
```

Android build:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
.\android\build.ps1
```

macOS app bundle:

```bash
./scripts/build-macos.sh             # current architecture
./scripts/build-macos.sh --universal # Apple Silicon + Intel
```

## Code guidelines

- Keep protocol and transfer logic in `src/`, not in the Android/Web shell.
- Do not add a new dependency if the standard library or an existing dependency
  can do the job cleanly.
- Preserve streaming behavior: never read an entire file into memory.
- Sanitize every peer-supplied path on the receiving side.
- Add or update tests for protocol, path-safety and state-machine changes.
- Keep user-facing strings in Chinese unless the area is already English.
- Follow the existing black / white / gray / red visual language.

## Protocol changes

`lantoss/1` is intentionally small. If you change wire formats or endpoints:

1. Update [docs/PROTOCOL.md](docs/PROTOCOL.md).
2. Consider compatibility with existing peers.
3. Add integration coverage in `tests/e2e.rs`.

## Pull requests

- Keep each PR focused.
- Describe the problem, the approach and how it was tested.
- Include screenshots for UI changes.
- Update the README or docs when user-visible behavior changes.

## License

By submitting a contribution you agree that it is licensed under the MIT
License, as described in [LICENSE](LICENSE).
