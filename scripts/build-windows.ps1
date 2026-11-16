# Build the Windows release executable: dist/LanToss-windows-<arch>.exe
#
# Mirrors scripts/build-macos.sh and android/build.ps1: one command produces the
# downloadable artifact in dist/ and prints its checksum.
param(
    [switch]$Zip
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "cargo not found; install Rust from https://rustup.rs"
}

$arch = switch ($env:PROCESSOR_ARCHITECTURE) {
    "ARM64" { "arm64" }
    "x86" { "x86" }
    default { "x64" }
}

Push-Location $root
try {
    Write-Host "==> cargo build --release --locked"
    & cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

$exe = Join-Path $root "target\release\lantoss.exe"
if (-not (Test-Path $exe)) { throw "executable not found: $exe" }

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$name = "LanToss-windows-$arch"
$out = Join-Path $dist "$name.exe"
Copy-Item -Force $exe $out

$item = Get-Item $out
Write-Host ""
Write-Host "EXE:    $out"
Write-Host ("Size:   {0:N0} bytes" -f $item.Length)
Write-Host "SHA256: $((Get-FileHash $out -Algorithm SHA256).Hash)"

if ($Zip) {
    $zipPath = Join-Path $dist "$name.zip"
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
    Compress-Archive -Path $out -DestinationPath $zipPath -CompressionLevel Optimal
    $zipFile = Get-Item $zipPath
    Write-Host "ZIP:    $zipPath"
    Write-Host ("Size:   {0:N0} bytes" -f $zipFile.Length)
    Write-Host "SHA256: $((Get-FileHash $zipPath -Algorithm SHA256).Hash)"
}
