#!/usr/bin/env bash
# Build the macOS application bundle: dist/LanToss.app
#
# The bundle wraps the release binary with an Info.plist and the .icns icon, and
# is ad-hoc signed by default so it launches on Apple Silicon without a
# developer certificate.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="LanToss"
BUNDLE_ID="com.lantoss.app"
EXECUTABLE="lantoss"
MIN_MACOS="11.0"

OUT_DIR="$ROOT/dist"
UNIVERSAL=0
SIGN=1
SIGN_IDENTITY="-"

usage() {
    cat <<'EOF'
Usage: scripts/build-macos.sh [options]

Build dist/LanToss.app from the current source tree.

Options:
  --universal          Build one binary for both Apple Silicon and Intel
                       (requires the x86_64-apple-darwin and
                       aarch64-apple-darwin rustup targets).
  --no-sign            Skip codesign. The linker-signed binary still runs on
                       the build machine, but the bundle is not distributable.
  --sign IDENTITY      Sign with a Developer ID instead of the ad-hoc identity,
                       e.g. --sign "Developer ID Application: Name (TEAMID)".
  --output DIR         Write the bundle to DIR instead of ./dist.
  -h, --help           Show this help.
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --universal) UNIVERSAL=1; shift ;;
        --no-sign) SIGN=0; shift ;;
        --sign)
            [[ $# -ge 2 ]] || { echo "error: --sign needs an identity" >&2; exit 2; }
            SIGN_IDENTITY="$2"; shift 2 ;;
        --output)
            [[ $# -ge 2 ]] || { echo "error: --output needs a directory" >&2; exit 2; }
            OUT_DIR="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
    esac
done

[[ "$(uname -s)" == "Darwin" ]] || {
    echo "error: LanToss.app can only be built on macOS." >&2
    exit 1
}
command -v cargo >/dev/null || {
    echo "error: cargo not found; install Rust from https://rustup.rs" >&2
    exit 1
}

# --- pick targets ------------------------------------------------------------

case "$(uname -m)" in
    arm64) HOST_TARGET="aarch64-apple-darwin" ;;
    x86_64) HOST_TARGET="x86_64-apple-darwin" ;;
    *)
        echo "error: unsupported host architecture: $(uname -m)" >&2
        exit 1 ;;
esac

if [[ $UNIVERSAL -eq 1 ]]; then
    TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
else
    TARGETS=("$HOST_TARGET")
fi

if command -v rustup >/dev/null; then
    INSTALLED="$(rustup target list --installed)"
    for target in "${TARGETS[@]}"; do
        grep -qx "$target" <<<"$INSTALLED" || {
            echo "error: Rust target $target is not installed." >&2
            echo "       run: rustup target add ${TARGETS[*]}" >&2
            exit 1
        }
    done
fi

# --- build -------------------------------------------------------------------

# aws-lc-sys builds through CMake; keep its minimum macOS version in sync with
# the bundle's LSMinimumSystemVersion instead of inheriting the SDK default.
export MACOSX_DEPLOYMENT_TARGET="$MIN_MACOS"
export CMAKE_OSX_DEPLOYMENT_TARGET="$MIN_MACOS"

for target in "${TARGETS[@]}"; do
    echo "==> cargo build --release --target $target"
    ( cd "$ROOT" && cargo build --release --locked --target "$target" )
done

BINARY="$OUT_DIR/$APP_NAME.app/Contents/MacOS/$EXECUTABLE"
mkdir -p "$OUT_DIR"
STAGED="$(mktemp -d)"
trap 'rm -rf "$STAGED"' EXIT

if [[ $UNIVERSAL -eq 1 ]]; then
    BINARIES=()
    for target in "${TARGETS[@]}"; do
        cp "$ROOT/target/$target/release/$EXECUTABLE" "$STAGED/$target"
        BINARIES+=("$STAGED/$target")
    done
    echo "==> lipo -create ${TARGETS[*]}"
    lipo -create -output "$STAGED/$EXECUTABLE" "${BINARIES[@]}"
else
    cp "$ROOT/target/$HOST_TARGET/release/$EXECUTABLE" "$STAGED/$EXECUTABLE"
fi

# --- bundle ------------------------------------------------------------------

VERSION="$(awk -F'"' '/^version = /{ print $2; exit }' "$ROOT/Cargo.toml")"
[[ -n "$VERSION" ]] || { echo "error: could not read the version from Cargo.toml" >&2; exit 1; }
BUILD_VERSION="${LANTOSS_BUILD_VERSION:-$VERSION}"

ICON="$ROOT/assets/lantoss.icns"
if [[ ! -f "$ICON" ]]; then
    echo "==> assets/lantoss.icns is missing, generating it"
    python3 "$ROOT/scripts/make-icon.py"
fi

APP="$OUT_DIR/$APP_NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

install -m 755 "$STAGED/$EXECUTABLE" "$BINARY"
install -m 644 "$ICON" "$APP/Contents/Resources/$EXECUTABLE.icns"
printf 'APPL????' > "$APP/Contents/PkgInfo"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleDisplayName</key>
	<string>$APP_NAME</string>
	<key>CFBundleExecutable</key>
	<string>$EXECUTABLE</string>
	<key>CFBundleIconFile</key>
	<string>$EXECUTABLE</string>
	<key>CFBundleIdentifier</key>
	<string>$BUNDLE_ID</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>$APP_NAME</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>$VERSION</string>
	<key>CFBundleVersion</key>
	<string>$BUILD_VERSION</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.utilities</string>
	<key>LSMinimumSystemVersion</key>
	<string>$MIN_MACOS</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSHumanReadableCopyright</key>
	<string>MIT License</string>
	<key>NSLocalNetworkUsageDescription</key>
	<string>LanToss discovers devices on your local network and transfers files between them. / LanToss 需要在局域网内发现设备并在设备之间传输文件。</string>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$APP/Contents/Info.plist" >/dev/null

# --- sign --------------------------------------------------------------------

if [[ $SIGN -eq 1 ]]; then
    # Quarantine or Finder metadata inherited from a downloaded checkout makes
    # codesign refuse the bundle ("resource fork ... not allowed").
    xattr -cr "$APP"
    if [[ "$SIGN_IDENTITY" == "-" ]]; then
        echo "==> codesign (ad-hoc)"
        codesign --force --sign - "$APP"
    else
        echo "==> codesign ($SIGN_IDENTITY)"
        codesign --force --options runtime --timestamp --sign "$SIGN_IDENTITY" "$APP"
    fi
    codesign --verify --deep --strict "$APP"
else
    echo "==> skipping codesign (--no-sign)"
fi

# --- report ------------------------------------------------------------------

echo
echo "App:     $APP"
echo "Version: $VERSION"
lipo -archs "$BINARY" | sed 's/^/Arch:    /'
du -sh "$APP" | cut -f1 | sed 's/^/Size:    /'

cat <<EOF

Distribute with ditto so the bundle keeps its layout and permissions:
  ditto -c -k --keepParent "$APP" "$OUT_DIR/$APP_NAME-macos.zip"
EOF
if [[ $SIGN -eq 1 && "$SIGN_IDENTITY" == "-" ]]; then
    cat <<'EOF'
The ad-hoc signature only satisfies the local machine. Other Macs need a
Developer ID signature plus notarization before Gatekeeper accepts the app.
EOF
elif [[ $SIGN -eq 1 ]]; then
    cat <<EOF
Notarize the zip before other Macs accept the app:
  xcrun notarytool submit "$OUT_DIR/$APP_NAME-macos.zip" --wait \\
    --apple-id <id> --team-id <team> --password <app-specific-password>
  xcrun stapler staple "$APP"
EOF
fi
