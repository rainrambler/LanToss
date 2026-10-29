# Add Windows Firewall rules for LanToss.
# Run from an elevated PowerShell (Run as administrator).
#
# Malwarebytes Windows Firewall Control defaults to blocking outbound traffic
# for programs without a rule. The release binary needs explicit allow rules;
# otherwise connect() fails with WSAEACCES (os error 10013) while browsers and
# other already-allowed apps still work.
param(
    [string]$Exe = "",
    [int]$Port = 53317
)

$ErrorActionPreference = "Stop"

$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$principal = [Security.Principal.WindowsPrincipal]::new($identity)
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw "Run this script from an elevated PowerShell (Run as administrator)."
}

if (-not $Exe) {
    $Exe = Join-Path (Split-Path -Parent $PSScriptRoot) "target\release\lantoss.exe"
}
$Exe = [IO.Path]::GetFullPath($Exe)
if (-not (Test-Path $Exe)) {
    throw "LanToss executable not found: $Exe"
}

$rules = @(
    @{ Name = "LanToss TCP In";  Dir = "in";  Protocol = "TCP"; LocalPort = $Port },
    @{ Name = "LanToss UDP In";  Dir = "in";  Protocol = "UDP"; LocalPort = $Port },
    @{ Name = "LanToss TCP Out"; Dir = "out"; Protocol = "TCP"; RemotePort = $Port },
    @{ Name = "LanToss UDP Out"; Dir = "out"; Protocol = "UDP"; RemotePort = $Port }
)

foreach ($rule in $rules) {
    netsh advfirewall firewall delete rule name="$($rule.Name)" | Out-Null
    $netshArgs = @(
        "advfirewall", "firewall", "add", "rule",
        "name=$($rule.Name)",
        "dir=$($rule.Dir)",
        "action=allow",
        "program=`"$Exe`"",
        "protocol=$($rule.Protocol)",
        "profile=any",
        "enable=yes"
    )
    if ($rule.LocalPort) { $netshArgs += "localport=$($rule.LocalPort)" }
    if ($rule.RemotePort) { $netshArgs += "remoteport=$($rule.RemotePort)" }
    & netsh.exe @netshArgs | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "Failed to add rule: $($rule.Name)" }
    Write-Host "OK  $($rule.Name)"
}

Write-Host ""
Write-Host "Added inbound/outbound TCP/UDP $Port rules for:"
Write-Host "  $Exe"
Write-Host ""
Write-Host "If discovery still fails, set the current Wi-Fi network to Private and"
Write-Host "check the router for AP/client isolation."
