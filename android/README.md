# LanToss for Android

The Android app is a native foreground service plus a WebView shell around the
same Rust transfer engine used by the desktop app. There is no duplicated
protocol implementation.

## Requirements

- Android SDK 36
- Android NDK 28 (CMake and Ninja from the SDK are used by `aws-lc-sys`)
- JDK 17+
- Rust `aarch64-linux-android` and `x86_64-linux-android` targets
- Gradle 9.4.1 (the checked-in wrapper downloads it on first use)

## Build

From the repository root:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
.\android\build.ps1
```

The APK is written to `dist/LanToss-android.apk`.

`build.ps1` calls `build-rust.ps1`, which:

1. locates the SDK/NDK (environment or `local.properties`);
2. emits `liblantoss.so` for arm64-v8a and x86_64;
3. copies the libraries into `app/src/main/jniLibs/`;
4. invokes Gradle `assembleRelease`.

For a debug build:

```powershell
.\android\build.ps1 -Debug
```

## Install

```powershell
adb install -r .\dist\LanToss-android.apk
```

The release build is signed with the local debug key for easy sideloading.
Replace the signing config with a private keystore before publishing.

## Structure

```text
app/src/main/
  java/com/lantoss/app/
    MainActivity.kt      WebView, file chooser, server startup
    LanTossService.kt    foreground service, Wi-Fi locks, notification
    LanTossRuntime.kt    idempotent start/stop bridge
    NativeBridge.java    JNI entry points
  res/                   icon, colors, theme, network security config
  jniLibs/               generated .so files (git-ignored)
```

## Notes

- Received files go to the public Download folder
  (`/storage/emulated/0/Download/<sender>-<date>-<time>/`). Writing there with
  plain file paths requires `MANAGE_EXTERNAL_STORAGE` on Android 11+ (legacy
  `WRITE_EXTERNAL_STORAGE` on Android 10 and older); `AndroidStorage` probes the
  grant and falls back to `Android/data/com.lantoss.app/files/Download/`.
  The shell restarts the Rust daemon when the grant changes so the new directory
  takes effect without reinstalling.
- The top-bar folder button is injected by `MOBILE_JS` and calls
  `LanTossAndroid.openDownloads()`, which opens the folder in the system file
  manager through DocumentsUI.
- Folder selection is not supported by the WebView document picker; the UI
  hides the folder button on Android.
- The service type is `dataSync`; Android 15+ may stop long-running dataSync
  services after its system limit.
