# Build the Rust Android shared libraries and stage them for Gradle.
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$sdk = $env:ANDROID_HOME
if (-not $sdk) { $sdk = $env:ANDROID_SDK_ROOT }
if (-not $sdk) {
    $local = Join-Path $PSScriptRoot "local.properties"
    if (Test-Path $local) {
        $line = Get-Content $local | Where-Object { $_ -like "sdk.dir=*" } | Select-Object -First 1
        if ($line) { $sdk = $line.Substring(8).Replace("\:", ":").Replace("\\", "\") }
    }
}
if (-not $sdk -or -not (Test-Path $sdk)) {
    throw "Android SDK not found. Set ANDROID_HOME or android/local.properties."
}

$ndkRoot = Join-Path $sdk "ndk"
$ndk = Get-ChildItem $ndkRoot -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending |
    Select-Object -First 1
if (-not $ndk) { throw "Android NDK not found under $ndkRoot" }

$bin = Join-Path $ndk.FullName "toolchains\llvm\prebuilt\windows-x86_64\bin"
if (-not (Test-Path (Join-Path $bin "llvm-ar.exe"))) {
    $bin = Join-Path $ndk.FullName "toolchains\llvm\prebuilt\linux-x86_64\bin"
}
if (-not (Test-Path (Join-Path $bin "llvm-ar.exe"))) {
    throw "NDK LLVM toolchain not found: $bin"
}

$targets = @(
    @{ Abi = "arm64-v8a"; Rust = "aarch64-linux-android"; Clang = "aarch64-linux-android26"; Env = "AARCH64_LINUX_ANDROID" },
    @{ Abi = "x86_64"; Rust = "x86_64-linux-android"; Clang = "x86_64-linux-android26"; Env = "X86_64_LINUX_ANDROID" }
)

# aws-lc-sys (rustls' post-quantum provider) builds TLS primitives through
# CMake. Android cross-builds need the NDK root and a Ninja generator; the SDK
# ships Ninja next to its CMake. Add it to PATH so both the `cmake` crate and
# CMake itself find it.
$oldTemp = $env:TEMP
$oldTmp = $env:TMP
$oldTmpDir = $env:TMPDIR
$oldPath = $env:PATH
$oldGenerator = $env:CMAKE_GENERATOR
$oldNdkRoot = $env:ANDROID_NDK_ROOT
$oldNdk = $env:ANDROID_NDK

$env:ANDROID_NDK_ROOT = $ndk.FullName
$env:ANDROID_NDK = $ndk.FullName
$sdkCmake = Get-ChildItem (Join-Path $sdk "cmake") -Directory -ErrorAction SilentlyContinue |
    Sort-Object Name -Descending |
    Select-Object -First 1
if ($sdkCmake) {
    $sdkCmakeBin = Join-Path $sdkCmake.FullName "bin"
    if (Test-Path (Join-Path $sdkCmakeBin "ninja.exe")) {
        $env:PATH = "$sdkCmakeBin;$env:PATH"
        $env:CMAKE_GENERATOR = "Ninja"
    }
}
if (-not $env:CMAKE_GENERATOR -and (Get-Command ninja -ErrorAction SilentlyContinue)) {
    $env:CMAKE_GENERATOR = "Ninja"
}
if (-not $env:CMAKE_GENERATOR) {
    throw "Ninja not found. Install Ninja or the Android SDK's CMake package."
}

# Nested build processes also create temporary files. On Windows a temp
# directory they cannot write to makes clang fail with
# "unable to make temporary file: Permission denied". Point TEMP/TMP/TMPDIR at
# a writable directory inside the project's target tree for the duration of the
# cross-build.
$rustTmp = Join-Path $root "target\android-tmp"
New-Item -ItemType Directory -Force -Path $rustTmp | Out-Null
$env:TEMP = $rustTmp
$env:TMP = $rustTmp
$env:TMPDIR = $rustTmp

Push-Location $root
try {
    foreach ($target in $targets) {
        $clang = Join-Path $bin "$($target.Clang)-clang.cmd"
        if (-not (Test-Path $clang)) {
            $clang = Join-Path $bin "$($target.Clang)-clang"
        }
        if (-not (Test-Path $clang)) { throw "Compiler not found: $clang" }

        $envName = "CARGO_TARGET_$($target.Env)_LINKER"
        Set-Item -Path "Env:$envName" -Value $clang
        Set-Item -Path "Env:CC_$($target.Rust.Replace('-', '_'))" -Value $clang
        Set-Item -Path "Env:AR_$($target.Rust.Replace('-', '_'))" -Value (Join-Path $bin "llvm-ar.exe")

        Write-Host "==> cargo rustc $($target.Rust) ($($target.Abi))"
        # Emit a cdylib only for the Android build. Keeping the normal crate as
        # an rlib avoids the lantoss.exe/lantoss.pdb filename collision on Windows.
        & cargo rustc --release --lib --target $target.Rust --no-default-features --crate-type cdylib
        if ($LASTEXITCODE -ne 0) { throw "cargo rustc failed for $($target.Rust)" }

        $source = Join-Path $root "target\$($target.Rust)\release\liblantoss.so"
        if (-not (Test-Path $source)) { throw "Missing $source" }
        $destDir = Join-Path $PSScriptRoot "app\src\main\jniLibs\$($target.Abi)"
        New-Item -ItemType Directory -Force -Path $destDir | Out-Null
        Copy-Item -Force $source (Join-Path $destDir "liblantoss.so")
        Write-Host "    -> $destDir\liblantoss.so"
    }
} finally {
    Pop-Location
    $env:TEMP = $oldTemp
    $env:TMP = $oldTmp
    $env:TMPDIR = $oldTmpDir
    $env:PATH = $oldPath
    $env:CMAKE_GENERATOR = $oldGenerator
    $env:ANDROID_NDK_ROOT = $oldNdkRoot
    $env:ANDROID_NDK = $oldNdk
}

Write-Host "Rust Android libraries are ready."
