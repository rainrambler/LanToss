# Build the Android APK (Rust core + Kotlin/Java shell).
param(
    [switch]$Debug
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
& (Join-Path $PSScriptRoot "build-rust.ps1")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$gradle = $null
if ($env:GRADLE) {
    $gradle = $env:GRADLE
} elseif (Get-Command gradle -ErrorAction SilentlyContinue) {
    $gradle = "gradle"
} else {
    # Follow the version pinned by gradle-wrapper.properties instead of a
    # hardcoded one: AGP bumps its minimum Gradle (AGP 9.5 needs 9.6+), and a
    # stale cached distribution would otherwise fail the build.
    $wrapperProps = Join-Path $PSScriptRoot "gradle\wrapper\gradle-wrapper.properties"
    $wrapperVersion = $null
    if (Test-Path $wrapperProps) {
        $url = Get-Content $wrapperProps |
            Where-Object { $_ -match "^distributionUrl=" } |
            Select-Object -First 1
        if ($url -and $url -match "gradle-([0-9][0-9.]*)-(bin|all)\.zip") {
            $wrapperVersion = $Matches[1]
        }
    }

    # Prefer an already extracted distribution of that exact version. This
    # avoids a wrapper download in offline or restricted-network environments.
    $cached = $null
    if ($wrapperVersion) {
        $dists = Join-Path $env:USERPROFILE ".gradle\wrapper\dists\gradle-$wrapperVersion-bin"
        $cached = Get-ChildItem $dists -Recurse -Filter "gradle.bat" -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match "gradle-$([regex]::Escape($wrapperVersion))\\bin\\gradle\.bat$" } |
            Select-Object -First 1
    }
    if ($cached) {
        $gradle = $cached.FullName
    } else {
        $gradle = Join-Path $PSScriptRoot "gradlew.bat"
    }
}
if (-not (Test-Path $gradle) -and $gradle -ne "gradle") {
    throw "Gradle not found. Install Gradle, open the project in Android Studio, or keep gradlew.bat."
}

$task = if ($Debug) { "assembleDebug" } else { "assembleRelease" }
Push-Location $PSScriptRoot
try {
    & $gradle $task --no-daemon
    if ($LASTEXITCODE -ne 0) { throw "Gradle build failed" }
} finally {
    Pop-Location
}

$variant = if ($Debug) { "debug" } else { "release" }
$apk = Join-Path $PSScriptRoot "app\build\outputs\apk\$variant\app-$variant.apk"
if (-not (Test-Path $apk)) { throw "APK not found: $apk" }

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$name = if ($Debug) { "LanToss-android-debug.apk" } else { "LanToss-android.apk" }
$out = Join-Path $dist $name
Copy-Item -Force $apk $out
Write-Host ""
Write-Host "APK: $out"
Get-Item $out | Select-Object Name, Length
