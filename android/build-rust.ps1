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

# ring compiles its pregenerated .S files through NDK clang, which creates a
# temporary .s file in the process temp directory. On Windows a temp directory
# that nested build processes cannot write to makes clang fail with
# "unable to make temporary file: Permission denied". Point TEMP/TMP/TMPDIR at
# a writable directory inside the project's target tree for the duration of the
# cross-build; cc-rs snapshots the environment for the compiler it spawns.
$rustTmp = Join-Path $root "target\android-tmp"
New-Item -ItemType Directory -Force -Path $rustTmp | Out-Null
$oldTemp = $env:TEMP
$oldTmp = $env:TMP
$oldTmpDir = $env:TMPDIR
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
}

Write-Host "Rust Android libraries are ready."
