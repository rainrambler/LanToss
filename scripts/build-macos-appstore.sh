#!/usr/bin/env bash
# Build, sandbox-sign and package LanToss for the Mac App Store.
#
# The resulting .pkg can be uploaded to App Store Connect with Transporter or
# Xcode Organizer. Signing requires an Apple Developer Program team, a Mac App
# Store provisioning profile for com.lantoss.app, an "Apple Distribution" (or
# "3rd Party Mac Developer Application") certificate, and a "3rd Party Mac
# Developer Installer" (Mac Installer Distribution) certificate.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="LanToss"
BUNDLE_ID="com.lantoss.app"

OUT_DIR="$ROOT/dist"
BUILD_NUMBER="${LANTOSS_BUILD_VERSION:-1}"
TEAM_ID="${TEAM_ID:-}"
SIGN_IDENTITY="${APP_SIGN_IDENTITY:-}"
INSTALLER_IDENTITY="${INSTALLER_IDENTITY:-}"
PROFILE="${PROVISIONING_PROFILE:-}"
MULTICAST=0
SIGN=1

usage() {
    cat <<'EOF'
Usage: scripts/build-macos-appstore.sh [options]

Build a universal, sandboxed LanToss.app and a Mac App Store .pkg.

Options:
  --team-id TEAMID             Apple Developer team ID.
  --identity IDENTITY          Application signing identity, e.g.
                               "Apple Distribution: Name (TEAMID)" or
                               "3rd Party Mac Developer Application: ...".
  --installer-identity ID      Installer signing identity, e.g.
                               "3rd Party Mac Developer Installer: Name (TEAMID)".
  --profile PATH               Mac App Store .provisionprofile for com.lantoss.app.
  --build-number N             CFBundleVersion (default: 1 or LANTOSS_BUILD_VERSION).
  --multicast                  Include com.apple.developer.networking.multicast
                               (requires Apple approval and a profile with it).
  --no-sign                    Produce an unsigned .pkg for pipeline smoke tests.
                               It cannot be uploaded to App Store Connect.
  --output DIR                 Write artifacts to DIR instead of ./dist.
  -h, --help                   Show this help.

Environment variables TEAM_ID, APP_SIGN_IDENTITY, INSTALLER_IDENTITY and
PROVISIONING_PROFILE can be used instead of the matching options.

The app version comes from Cargo.toml (CFBundleShortVersionString). The
universal build needs the aarch64-apple-darwin and x86_64-apple-darwin rustup
targets.
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --team-id)
            [[ $# -ge 2 ]] || { echo "error: --team-id needs a value" >&2; exit 2; }
            TEAM_ID="$2"; shift 2 ;;
        --identity)
            [[ $# -ge 2 ]] || { echo "error: --identity needs a value" >&2; exit 2; }
            SIGN_IDENTITY="$2"; shift 2 ;;
        --installer-identity)
            [[ $# -ge 2 ]] || { echo "error: --installer-identity needs a value" >&2; exit 2; }
            INSTALLER_IDENTITY="$2"; shift 2 ;;
        --profile)
            [[ $# -ge 2 ]] || { echo "error: --profile needs a path" >&2; exit 2; }
            PROFILE="$2"; shift 2 ;;
        --build-number)
            [[ $# -ge 2 ]] || { echo "error: --build-number needs a value" >&2; exit 2; }
            BUILD_NUMBER="$2"; shift 2 ;;
        --multicast) MULTICAST=1; shift ;;
        --no-sign) SIGN=0; shift ;;
        --output)
            [[ $# -ge 2 ]] || { echo "error: --output needs a directory" >&2; exit 2; }
            OUT_DIR="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
    esac
done

[[ "$(uname -s)" == "Darwin" ]] || {
    echo "error: the macOS App Store package can only be built on macOS." >&2
    exit 1
}
command -v productbuild >/dev/null || {
    echo "error: productbuild not found; install Xcode Command Line Tools." >&2
    exit 1
}

[[ "$BUILD_NUMBER" =~ ^[0-9]+$ ]] || {
    echo "error: --build-number must be a positive integer, got: $BUILD_NUMBER" >&2
    exit 2
}

if [[ "$SIGN" -eq 1 ]]; then
    [[ -n "$TEAM_ID" ]] || { echo "error: --team-id (or TEAM_ID) is required for signing." >&2; exit 2; }
    [[ -n "$SIGN_IDENTITY" ]] || { echo "error: --identity (or APP_SIGN_IDENTITY) is required." >&2; exit 2; }
    [[ -n "$INSTALLER_IDENTITY" ]] || { echo "error: --installer-identity (or INSTALLER_IDENTITY) is required." >&2; exit 2; }
    [[ -n "$PROFILE" && -f "$PROFILE" ]] || {
        echo "error: --profile (or PROVISIONING_PROFILE) must point to a .provisionprofile file." >&2
        exit 2
    }
fi

if [[ "$MULTICAST" -eq 1 ]]; then
    ENTITLEMENTS="$ROOT/packaging/macos/AppStore-multicast.entitlements"
else
    ENTITLEMENTS="$ROOT/packaging/macos/AppStore.entitlements"
fi
PRIVACY_MANIFEST="$ROOT/packaging/app-store/PrivacyInfo.xcprivacy"

for plist in \
    "$ENTITLEMENTS" \
    "$PRIVACY_MANIFEST" \
    "$ROOT/packaging/macos/AppStore.entitlements" \
    "$ROOT/packaging/macos/AppStore-multicast.entitlements"; do
    plutil -lint "$plist" >/dev/null
done

# --- build the unsigned app bundle ------------------------------------------

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
echo "==> building universal app bundle"
LANTOSS_BUILD_VERSION="$BUILD_NUMBER" \
    "$ROOT/scripts/build-macos.sh" --universal --no-sign --output "$STAGE"

APP="$STAGE/$APP_NAME.app"
INFO_PLIST="$APP/Contents/Info.plist"

VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$INFO_PLIST")"
INSTALLED_BUNDLE_ID="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$INFO_PLIST")"
[[ "$INSTALLED_BUNDLE_ID" == "$BUNDLE_ID" ]] || {
    echo "error: unexpected bundle identifier: $INSTALLED_BUNDLE_ID" >&2
    exit 1
}

# --- inject privacy manifest and provisioning profile ------------------------

install -m 644 "$PRIVACY_MANIFEST" "$APP/Contents/Resources/PrivacyInfo.xcprivacy"

if [[ "$SIGN" -eq 1 ]]; then
    echo "==> validating provisioning profile"
    PROFILE_PLIST="$STAGE/profile.plist"
    security cms -D -i "$PROFILE" > "$PROFILE_PLIST"
    plutil -lint "$PROFILE_PLIST" >/dev/null

    APP_ID="$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.application-identifier' "$PROFILE_PLIST" 2>/dev/null \
        || /usr/libexec/PlistBuddy -c 'Print :Entitlements:application-identifier' "$PROFILE_PLIST" 2>/dev/null \
        || true)"
    [[ "$APP_ID" == "$TEAM_ID.$BUNDLE_ID" ]] || {
        echo "error: provisioning profile application-identifier is '$APP_ID';" >&2
        echo "       expected '$TEAM_ID.$BUNDLE_ID'." >&2
        exit 1
    }

    PROFILE_TEAM="$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.developer.team-identifier' "$PROFILE_PLIST" 2>/dev/null \
        || /usr/libexec/PlistBuddy -c 'Print :TeamIdentifier:0' "$PROFILE_PLIST" 2>/dev/null \
        || true)"
    if [[ -n "$PROFILE_TEAM" && "$PROFILE_TEAM" != "$TEAM_ID" ]]; then
        echo "error: provisioning profile team '$PROFILE_TEAM' does not match --team-id '$TEAM_ID'." >&2
        exit 1
    fi

    if [[ "$(/usr/libexec/PlistBuddy -c 'Print :Entitlements:get-task-allow' "$PROFILE_PLIST" 2>/dev/null || echo false)" == "true" ]]; then
        echo "error: provisioning profile has get-task-allow=true (development profile)." >&2
        echo "       Create an Apple Distribution / Mac App Store profile." >&2
        exit 1
    fi

    if [[ "$MULTICAST" -eq 1 ]]; then
        /usr/libexec/PlistBuddy -c 'Print :Entitlements:com.apple.developer.networking.multicast' "$PROFILE_PLIST" >/dev/null 2>&1 || {
            echo "error: --multicast requested, but the provisioning profile does not include" >&2
            echo "       com.apple.developer.networking.multicast." >&2
            echo "       Request the Multicast Networking entitlement from Apple and regenerate the profile." >&2
            exit 1
        }
    fi

    install -m 644 "$PROFILE" "$APP/Contents/embedded.provisionprofile"
    xattr -cr "$APP"

    # Mac App Store TestFlight / validation requires the signature to carry the
    # same application and team identifiers as the embedded profile (ITMS-90886).
    SIGNING_ENTITLEMENTS="$STAGE/signing-entitlements.plist"
    cp "$ENTITLEMENTS" "$SIGNING_ENTITLEMENTS"
    /usr/libexec/PlistBuddy -c "Delete :com.apple.application-identifier" "$SIGNING_ENTITLEMENTS" >/dev/null 2>&1 || true
    /usr/libexec/PlistBuddy -c "Delete :com.apple.developer.team-identifier" "$SIGNING_ENTITLEMENTS" >/dev/null 2>&1 || true
    /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $APP_ID" "$SIGNING_ENTITLEMENTS"
    /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $TEAM_ID" "$SIGNING_ENTITLEMENTS"
    plutil -lint "$SIGNING_ENTITLEMENTS" >/dev/null

    echo "==> codesign ($SIGN_IDENTITY)"
    codesign --force --options runtime --timestamp \
        --entitlements "$SIGNING_ENTITLEMENTS" --sign "$SIGN_IDENTITY" "$APP"
    codesign --verify --deep --strict --verbose=2 "$APP"

    SIGNED_ENTITLEMENTS="$STAGE/signed-entitlements.plist"
    codesign -d --entitlements - --xml "$APP" > "$SIGNED_ENTITLEMENTS" 2>/dev/null
    grep -q "com.apple.security.app-sandbox" "$SIGNED_ENTITLEMENTS" || {
        echo "error: signed app is missing com.apple.security.app-sandbox." >&2
        exit 1
    }
    grep -q "com.apple.application-identifier" "$SIGNED_ENTITLEMENTS" || {
        echo "error: signed app is missing com.apple.application-identifier." >&2
        exit 1
    }
    grep -q "com.apple.developer.team-identifier" "$SIGNED_ENTITLEMENTS" || {
        echo "error: signed app is missing com.apple.developer.team-identifier." >&2
        exit 1
    }
    if [[ "$MULTICAST" -eq 1 ]]; then
        grep -q "com.apple.developer.networking.multicast" "$SIGNED_ENTITLEMENTS" || {
            echo "error: signed app is missing the multicast entitlement." >&2
            exit 1
        }
    fi
else
    echo "==> skipping codesign (--no-sign); package is not uploadable"
fi

# --- build the Mac App Store product archive --------------------------------

mkdir -p "$OUT_DIR"
PKG="$OUT_DIR/${APP_NAME}-${VERSION}-${BUILD_NUMBER}-appstore.pkg"
rm -f "$PKG"

if [[ "$SIGN" -eq 1 ]]; then
    echo "==> productbuild ($INSTALLER_IDENTITY)"
    productbuild --component "$APP" /Applications \
        --sign "$INSTALLER_IDENTITY" --timestamp "$PKG"
    pkgutil --check-signature "$PKG"
else
    echo "==> productbuild (unsigned)"
    productbuild --component "$APP" /Applications "$PKG"
fi

echo
echo "App:     $APP_NAME $VERSION ($BUILD_NUMBER)"
echo "Bundle:  $BUNDLE_ID"
echo "Sandbox: app-sandbox=on, network client/server=on, user-selected/downloads RW"
if [[ "$MULTICAST" -eq 1 ]]; then
    echo "Multicast entitlement: included"
else
    echo "Multicast entitlement: not included (manual IP / Bonjour-compatible peers only for discovery)"
fi
echo "Package: $PKG"
du -sh "$PKG" | cut -f1 | sed 's/^/Size:    /'

cat <<EOF

Upload with Transporter (Mac App Store) or Xcode Organizer → Distribute App →
App Store Connect. Before uploading:
  1. Create the macOS app record in App Store Connect with bundle ID $BUNDLE_ID.
  2. Answer the export compliance questions; the app uses TLS 1.3 with
     post-quantum key exchange and signatures (see docs/APP-STORE.md).
  3. Paste the review notes and multicast justification from
     packaging/app-store/STORE-LISTING.md.
EOF
