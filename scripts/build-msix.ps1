# Build the Microsoft Store MSIX package: dist/LanToss-<version>-x64.msix
#
# Requirements:
#   - Rust toolchain (cargo)
#   - Windows 10/11 SDK (makeappx.exe, and signtool.exe when -Sign is used)
#
# The package is unsigned by default: the Microsoft Store re-signs packages
# submitted for distribution. Use -Sign for local sideload testing with a
# self-signed development certificate whose subject matches the manifest
# Publisher (CN=6A789E0F-E2A4-4AA3-BF18-D79400E7AEA4).
param(
    [string]$Version = "1.0.0.0",
    [ValidateSet("x64")]
    [string]$Architecture = "x64",
    [switch]$SkipBuild,
    [switch]$Sign,
    [string]$CertificateThumbprint
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$packageDir = Join-Path $root "packaging\windows-store"
$manifestPath = Join-Path $packageDir "AppxManifest.xml"
$assetsDir = Join-Path $packageDir "Assets"

function Find-SdkTool {
    param([Parameter(Mandatory = $true)][string]$Name)

    $roots = @()
    if ($env:WindowsSdkDir) { $roots += (Join-Path $env:WindowsSdkDir "bin") }
    if (${env:ProgramFiles(x86)}) { $roots += (Join-Path ${env:ProgramFiles(x86)} "Windows Kits\10\bin") }
    $roots += "C:\Program Files (x86)\Windows Kits\10\bin"

    foreach ($rootPath in ($roots | Select-Object -Unique)) {
        if (-not (Test-Path $rootPath)) { continue }
        $versions = Get-ChildItem -Directory -Path $rootPath | Sort-Object -Property @{
            Expression = { if ($_.Name -match '^\d+(\.\d+)*$') { [version]$_.Name } else { [version]'0.0' } }
        } -Descending
        foreach ($dir in $versions) {
            $candidate = Join-Path $dir.FullName "x64\$Name"
            if (Test-Path $candidate) { return $candidate }
        }
    }

    $command = Get-Command $Name -ErrorAction SilentlyContinue
    if ($command) { return $command.Source }

    throw "$Name not found. Install the Windows 10/11 SDK (https://developer.microsoft.com/windows/downloads/windows-sdk/)."
}

if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "Version must have four numeric parts, e.g. 1.0.0.0 (got '$Version')"
}
$versionParts = $Version.Split('.') | ForEach-Object { [int]$_ }
if ($versionParts[0] -lt 1 -or ($versionParts | Where-Object { $_ -lt 0 -or $_ -gt 65535 })) {
    throw "Package version parts must be 0..65535 and the first part must not be 0 (got '$Version')"
}
if ($versionParts[3] -ne 0) {
    throw "The fourth package version part is reserved by the Microsoft Store and must be 0 (got '$Version')"
}

if (-not (Test-Path $manifestPath)) { throw "manifest not found: $manifestPath" }
if (-not (Test-Path $assetsDir)) {
    Write-Host "==> generating Store tile assets"
    & python (Join-Path $root "scripts\make-store-assets.py")
    if ($LASTEXITCODE -ne 0) { throw "failed to generate Store assets" }
}

if (-not $SkipBuild) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        throw "cargo not found; install Rust from https://rustup.rs"
    }
    Push-Location $root
    try {
        Write-Host "==> cargo build --release --locked"
        & cargo build --release --locked
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
    } finally {
        Pop-Location
    }
}

$exe = Join-Path $root "target\release\lantoss.exe"
if (-not (Test-Path $exe)) { throw "release executable not found: $exe" }

$stage = Join-Path $root "target\msix\stage"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

Copy-Item -Force $exe (Join-Path $stage "lantoss.exe")
Copy-Item -Recurse -Force $assetsDir (Join-Path $stage "Assets")

$manifest = Get-Content -Raw -Encoding UTF8 $manifestPath
$identityPattern = '(?s)(<Identity\b[^>]*\bVersion=")[^"]+(")'
if ($manifest -notmatch $identityPattern) {
    throw "Identity Version not found in $manifestPath"
}
$manifest = [regex]::Replace($manifest, $identityPattern, {
    param($match)
    $match.Groups[1].Value + $Version + $match.Groups[2].Value
})
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
[System.IO.File]::WriteAllText((Join-Path $stage "AppxManifest.xml"), $manifest, $utf8NoBom)

$dist = Join-Path $root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$out = Join-Path $dist "LanToss-$Version-$Architecture.msix"
if (Test-Path $out) { Remove-Item -Force $out }

$makeappx = Find-SdkTool "makeappx.exe"
Write-Host "==> makeappx pack"
& $makeappx pack /d $stage /p $out /o /h SHA256
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }

if ($Sign) {
    if (-not $CertificateThumbprint) {
        $publisher = if ($manifest -match '<Identity\b[^>]*\bPublisher="([^"]+)"') { $Matches[1] } else { $null }
        if (-not $publisher) { throw "Publisher not found in $manifestPath" }

        $cert = Get-ChildItem Cert:\CurrentUser\My |
            Where-Object { $_.Subject -eq $publisher -and $_.HasPrivateKey -and $_.NotAfter -gt (Get-Date) } |
            Sort-Object NotAfter -Descending |
            Select-Object -First 1
        if (-not $cert) {
            Write-Host "==> creating self-signed development certificate for $publisher"
            $cert = New-SelfSignedCertificate `
                -Type CodeSigningCert `
                -Subject $publisher `
                -FriendlyName "LanToss MSIX development" `
                -CertStoreLocation Cert:\CurrentUser\My `
                -KeyUsage DigitalSignature
        }
        $CertificateThumbprint = $cert.Thumbprint
    }

    $signtool = Find-SdkTool "signtool.exe"
    Write-Host "==> signtool sign"
    & $signtool sign /fd SHA256 /sha1 $CertificateThumbprint $out
    if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
}

$item = Get-Item $out
Write-Host ""
Write-Host "MSIX:    $out"
Write-Host ("Version: {0} ({1})" -f $Version, $Architecture)
Write-Host ("Size:    {0:N0} bytes" -f $item.Length)
Write-Host "SHA256:  $((Get-FileHash $out -Algorithm SHA256).Hash)"
if (-not $Sign) {
    Write-Host "Signed:  no (Microsoft Store will sign it on submission; use -Sign for local testing)"
}
