#!/usr/bin/env bash
# Build the Rust static library for iOS and package it as
# ios/Frameworks/LanToss.xcframework.
#
# Run this from the repository root (or let the Xcode "Build Rust core" phase
# call it):
#
#   ios/build-rust.sh                 # device + simulator (default)
#   ios/build-rust.sh device          # aarch64-apple-ios only
#   ios/build-rust.sh simulator       # simulator architectures
#   ios/build-rust.sh --xcode         # choose from Xcode's PLATFORM_NAME/ARCHS
#
# Requirements: full Xcode (iphoneos/iphonesimulator SDKs), Rust with the
# iOS targets, CMake, and a C/C++ toolchain for aws-lc-sys.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MIN_IOS="16.0"
OUT_DIR="$ROOT/ios/Frameworks"
XCFRAMEWORK="$OUT_DIR/LanToss.xcframework"

XCODE_MODE=0
if [[ "${1:-}" == "--xcode" ]]; then
    XCODE_MODE=1
    shift
fi

MODE="${1:-all}"
if [[ $XCODE_MODE -eq 1 ]]; then
    case "${PLATFORM_NAME:-}" in
        iphoneos) MODE="device" ;;
        iphonesimulator) MODE="simulator" ;;
        *) MODE="all" ;;
    esac
fi

usage() {
    cat <<'EOF'
Usage: ios/build-rust.sh [device|simulator|all|--xcode] [--no-install]

Builds liblantoss.a with --no-default-features --crate-type staticlib for iOS
and creates ios/Frameworks/LanToss.xcframework.

  device       Build the arm64 device library (aarch64-apple-ios).
  simulator    Build simulator library/libraries (aarch64-apple-ios-sim and,
               when run outside Xcode, x86_64-apple-ios).
  all          Build device and simulator (default).
  --xcode      Choose device/simulator from PLATFORM_NAME and ARCHS.
  --no-install Do not run `rustup target add` automatically.

Environment:
  LANTOSS_MIN_IOS             Deployment target (default 16.0).
  LANTOSS_SIM_TARGETS         Override simulator Rust targets (space separated).
  LANTOSS_SKIP_RUSTUP=1       Same as --no-install.
EOF
}

NO_INSTALL="${LANTOSS_SKIP_RUSTUP:-0}"
while [[ $# -gt 0 ]]; do
    case "$1" in
        -h|--help) usage; exit 0 ;;
        --no-install) NO_INSTALL=1; shift ;;
        --xcode) XCODE_MODE=1; shift ;;
        device|simulator|all) MODE="$1"; shift ;;
        *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
    esac
done

# Xcode mode already consumed its positional argument.
if [[ $XCODE_MODE -eq 1 ]]; then
    case "${PLATFORM_NAME:-}" in
        iphoneos) MODE="device" ;;
        iphonesimulator) MODE="simulator" ;;
        *) MODE="all" ;;
    esac
fi

case "$MODE" in
    device|simulator|all) ;;
    *) echo "error: unknown build mode: $MODE" >&2; usage >&2; exit 2 ;;
esac

[[ "$(uname -s)" == "Darwin" ]] || {
    echo "error: the iOS app can only be built on macOS." >&2
    exit 1
}
command -v cargo >/dev/null || {
    echo "error: cargo not found; install Rust from https://rustup.rs" >&2
    exit 1
}
command -v xcrun >/dev/null || {
    echo "error: xcrun not found; install Xcode." >&2
    exit 1
}
command -v xcodebuild >/dev/null || {
    echo "error: xcodebuild not found; install Xcode and select it with xcode-select." >&2
    exit 1
}
command -v cmake >/dev/null || {
    echo "error: cmake not found; install it with 'brew install cmake'." >&2
    echo "       aws-lc-sys builds its C sources through CMake." >&2
    exit 1
}

if [[ -z "${DEVELOPER_DIR:-}" ]] && ! xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1; then
    echo "error: the iphoneos SDK was not found." >&2
    echo "       Install Xcode and run: sudo xcode-select -s /Applications/Xcode.app/Contents/Developer" >&2
    exit 1
fi

TARGETS=()
if [[ "$MODE" == "device" || "$MODE" == "all" ]]; then
    TARGETS+=("aarch64-apple-ios")
fi
if [[ "$MODE" == "simulator" || "$MODE" == "all" ]]; then
    if [[ -n "${LANTOSS_SIM_TARGETS:-}" ]]; then
        read -r -a SIM_TARGETS <<<"$LANTOSS_SIM_TARGETS"
    elif [[ $XCODE_MODE -eq 1 && -n "${ARCHS:-}" ]]; then
        SIM_TARGETS=()
        for arch in $ARCHS; do
            case "$arch" in
                arm64) SIM_TARGETS+=("aarch64-apple-ios-sim") ;;
                x86_64) SIM_TARGETS+=("x86_64-apple-ios") ;;
            esac
        done
        [[ ${#SIM_TARGETS[@]} -gt 0 ]] || {
            echo "error: unsupported simulator architectures: ${ARCHS}" >&2
            exit 1
        }
    else
        SIM_TARGETS=("aarch64-apple-ios-sim" "x86_64-apple-ios")
    fi
    TARGETS+=("${SIM_TARGETS[@]}")
fi

ensure_target() {
    local target="$1"
    if ! command -v rustup >/dev/null; then
        return
    fi
    if rustup target list --installed | grep -qx "$target"; then
        return
    fi
    if [[ "$NO_INSTALL" == "1" ]]; then
        echo "error: Rust target $target is not installed." >&2
        echo "       run: rustup target add $target" >&2
        exit 1
    fi
    echo "==> rustup target add $target"
    rustup target add "$target"
}

for target in "${TARGETS[@]}"; do
    ensure_target "$target"
done

export LANTOSS_MIN_IOS="${LANTOSS_MIN_IOS:-$MIN_IOS}"
export IPHONEOS_DEPLOYMENT_TARGET="$LANTOSS_MIN_IOS"
export CMAKE_OSX_DEPLOYMENT_TARGET="$LANTOSS_MIN_IOS"

# Build in release mode: the static library is linked into the signed app.
# --no-default-features drops eframe/rfd; the UI is served from src/web/ to
# WKWebView and src/ios.rs exposes the C ABI used by the Swift shell.
BUILT_DEVICE=""
SIM_LIBS=()
for target in "${TARGETS[@]}"; do
    case "$target" in
        aarch64-apple-ios) sdk="iphoneos" ;;
        aarch64-apple-ios-sim|x86_64-apple-ios) sdk="iphonesimulator" ;;
        *)
            echo "error: unsupported iOS Rust target: $target" >&2
            exit 1 ;;
    esac
    echo "==> cargo rustc --release --target $target ($sdk, iOS $LANTOSS_MIN_IOS)"
    (
        cd "$ROOT"
        export SDKROOT="$(xcrun --sdk "$sdk" --show-sdk-path)"
        cargo rustc --release --locked --lib --no-default-features \
            --target "$target" --crate-type staticlib
    )
    lib="$ROOT/target/$target/release/liblantoss.a"
    [[ -f "$lib" ]] || {
        echo "error: cargo did not produce $lib" >&2
        exit 1
    }
    if [[ "$target" == "aarch64-apple-ios" ]]; then
        BUILT_DEVICE="$lib"
    else
        SIM_LIBS+=("$lib")
    fi
done

# --- package xcframework -----------------------------------------------------
# Only package libraries built in this invocation: a stale slice from another
# platform/architecture would silently be linked into the app.

[[ -n "$BUILT_DEVICE" || ${#SIM_LIBS[@]} -gt 0 ]] || {
    echo "error: no liblantoss.a was produced." >&2
    exit 1
}

STAGED="$(mktemp -d)"
trap 'rm -rf "$STAGED"' EXIT
ARGS=()

if [[ -n "$BUILT_DEVICE" ]]; then
    ARGS+=(-library "$BUILT_DEVICE")
fi
if [[ ${#SIM_LIBS[@]} -eq 1 ]]; then
    ARGS+=(-library "${SIM_LIBS[0]}")
elif [[ ${#SIM_LIBS[@]} -gt 1 ]]; then
    SIM_UNIVERSAL="$STAGED/liblantoss-sim.a"
    lipo -create -output "$SIM_UNIVERSAL" "${SIM_LIBS[@]}"
    ARGS+=(-library "$SIM_UNIVERSAL")
fi

mkdir -p "$OUT_DIR"
rm -rf "$XCFRAMEWORK"
echo "==> xcodebuild -create-xcframework (${#ARGS[@]} arguments)"
xcodebuild -create-xcframework "${ARGS[@]}" -output "$XCFRAMEWORK" >/dev/null

echo "Created $XCFRAMEWORK"
if [[ -n "$BUILT_DEVICE" ]]; then
    echo "  device:    $(lipo -archs "$BUILT_DEVICE")"
fi
for lib in "${SIM_LIBS[@]}"; do
    echo "  simulator: $(lipo -archs "$lib") ($(basename "$(dirname "$(dirname "$lib")")"))"
done
