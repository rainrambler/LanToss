# End-to-end smoke test: starts two LanToss instances, sends a small folder
# over mutual TLS through the local UI APIs, and verifies the saved bytes.
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target\debug\lantoss.exe"
if (-not (Test-Path $exe)) {
    throw "找不到 $exe，请先运行 cargo build"
}

function Get-FreePort {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $port = ([System.Net.IPEndPoint]$listener.LocalEndpoint).Port
    $listener.Stop()
    return $port
}

function Get-UiToken([string]$url) {
    $response = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 5
    $match = [regex]::Match($response.Content, 'name="lantoss-token" content="([^"]+)"')
    if (-not $match.Success) { throw "页面中没有找到界面令牌" }
    return $match.Groups[1].Value
}

function Wait-Ready([string]$url) {
    for ($i = 0; $i -lt 80; $i++) {
        try {
            $response = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 2
            if ($response.StatusCode -eq 200) { return }
        } catch { }
        Start-Sleep -Milliseconds 200
    }
    throw "实例没有在预期时间内启动：$url"
}

function Wait-Transfer([string]$base, [hashtable]$headers, [string]$id, [string[]]$statuses, [int]$timeoutSec = 30) {
    $deadline = (Get-Date).AddSeconds($timeoutSec)
    while ((Get-Date) -lt $deadline) {
        $snapshot = Invoke-RestMethod -Uri "$base/api/state" -Headers $headers -TimeoutSec 5
        $transfer = $snapshot.transfers | Where-Object { $_.id -eq $id } | Select-Object -First 1
        if ($transfer -and ($statuses -contains $transfer.status)) { return $transfer }
        Start-Sleep -Milliseconds 300
    }
    throw "传输 $id 没有进入状态：$($statuses -join ', ')"
}

$work = Join-Path $root "target\e2e"
if (Test-Path $work) { Remove-Item -Recurse -Force $work }
New-Item -ItemType Directory -Path $work | Out-Null
$inputDir = Join-Path $work "input"
New-Item -ItemType Directory -Path $inputDir, (Join-Path $inputDir "nested") | Out-Null

$text = "LanToss end-to-end test`r`n你好，局域网。`r`n"
[System.IO.File]::WriteAllText((Join-Path $inputDir "hello.txt"), $text, [System.Text.Encoding]::UTF8)
$random = [System.Random]::new(42)
$blob = New-Object byte[] (3MB + 12345)
$random.NextBytes($blob)
[System.IO.File]::WriteAllBytes((Join-Path $inputDir "nested\payload.bin"), $blob)

$apiA = Get-FreePort; $uiA = Get-FreePort
$apiB = Get-FreePort; $uiB = Get-FreePort
$configA = Join-Path $work "a\config"; $downloadA = Join-Path $work "a\downloads"
$configB = Join-Path $work "b\config"; $downloadB = Join-Path $work "b\downloads"
$logA = Join-Path $work "a.log"; $errA = Join-Path $work "a.err.log"
$logB = Join-Path $work "b.log"; $errB = Join-Path $work "b.err.log"
$procA = $null; $procB = $null

try {
    $argsA = "--port $apiA --ui-port $uiA --config-dir `"$configA`" --download-dir `"$downloadA`" --alias `"LanToss-A`" --web --no-open --no-discovery"
    $argsB = "--port $apiB --ui-port $uiB --config-dir `"$configB`" --download-dir `"$downloadB`" --alias `"LanToss-B`" --web --no-open --no-discovery"
    $procA = Start-Process -FilePath $exe -ArgumentList $argsA -PassThru -RedirectStandardOutput $logA -RedirectStandardError $errA -WindowStyle Hidden
    $procB = Start-Process -FilePath $exe -ArgumentList $argsB -PassThru -RedirectStandardOutput $logB -RedirectStandardError $errB -WindowStyle Hidden

    Wait-Ready "http://127.0.0.1:$uiA/"
    Wait-Ready "http://127.0.0.1:$uiB/"
    $tokenA = Get-UiToken "http://127.0.0.1:$uiA/"
    $tokenB = Get-UiToken "http://127.0.0.1:$uiB/"
    $headersA = @{ "X-LanToss-Token" = $tokenA; "Content-Type" = "application/json" }
    $headersB = @{ "X-LanToss-Token" = $tokenB; "Content-Type" = "application/json" }
    $baseA = "http://127.0.0.1:$uiA"
    $baseB = "http://127.0.0.1:$uiB"

    $addBody = @{ address = "127.0.0.1:$apiB" } | ConvertTo-Json
    $added = Invoke-RestMethod -Uri "$baseA/api/peers" -Method Post -Headers $headersA -Body $addBody
    Write-Host "已添加设备：$($added.peer.alias)  $($added.peer.address)"

    $files = @(
        @{ name = "hello.txt"; relativePath = "input/hello.txt"; size = (Get-Item (Join-Path $inputDir "hello.txt")).Length; mime = "text/plain" },
        @{ name = "payload.bin"; relativePath = "input/nested/payload.bin"; size = (Get-Item (Join-Path $inputDir "nested\payload.bin")).Length; mime = "application/octet-stream" }
    )
    $total = ($files | ForEach-Object { $_.size } | Measure-Object -Sum).Sum
    $createBody = @{
        peerId = $added.peer.id
        files = $files
        message = "端到端测试"
    } | ConvertTo-Json -Depth 6
    $created = Invoke-RestMethod -Uri "$baseA/api/outgoing" -Method Post -Headers $headersA -Body $createBody
    $transferId = $created.transfer.id
    Write-Host "已发起传输：$transferId  共 $total 字节"

    $incoming = Wait-Transfer $baseB $headersB $transferId @("pending")
    Write-Host "接收端看到请求：来自 $($incoming.peerAlias)，文件 $($incoming.files.Count) 个"
    Invoke-RestMethod -Uri "$baseB/api/incoming/$transferId/accept" -Method Post -Headers $headersB -Body (@{ trust = $false } | ConvertTo-Json) | Out-Null

    Wait-Transfer $baseA $headersA $transferId @("accepted") | Out-Null
    $uploadHeaders = @{ "X-LanToss-Token" = $tokenA; "Content-Type" = "application/octet-stream" }
    Invoke-WebRequest -Uri "$baseA/api/outgoing/$transferId/files/0" -Method Put -Headers $uploadHeaders -InFile (Join-Path $inputDir "hello.txt") -UseBasicParsing | Out-Null
    Invoke-WebRequest -Uri "$baseA/api/outgoing/$transferId/files/1" -Method Put -Headers $uploadHeaders -InFile (Join-Path $inputDir "nested\payload.bin") -UseBasicParsing | Out-Null
    $completed = Invoke-RestMethod -Uri "$baseA/api/outgoing/$transferId/complete" -Method Post -Headers $headersA
    Write-Host "发送端完成：$($completed.transfer.status)"

    $finalB = Wait-Transfer $baseB $headersB $transferId @("completed")
    $savedFiles = Get-ChildItem -Path $downloadB -Recurse -File | Sort-Object FullName
    if ($savedFiles.Count -ne 2) { throw "接收端文件数量不符：$($savedFiles.Count)" }
    $savedRoot = $savedFiles[0].Directory.FullName
    $savedHello = Get-ChildItem -Path $downloadB -Recurse -File -Filter "hello.txt" | Select-Object -First 1
    $savedBlob = Get-ChildItem -Path $downloadB -Recurse -File -Filter "payload.bin" | Select-Object -First 1
    $hashHello = (Get-FileHash $savedHello.FullName -Algorithm SHA256).Hash
    $hashBlob = (Get-FileHash $savedBlob.FullName -Algorithm SHA256).Hash
    if ($hashHello -ne (Get-FileHash (Join-Path $inputDir "hello.txt") -Algorithm SHA256).Hash) { throw "hello.txt 内容不一致" }
    if ($hashBlob -ne (Get-FileHash (Join-Path $inputDir "nested\payload.bin") -Algorithm SHA256).Hash) { throw "payload.bin 内容不一致" }
    if ($savedBlob.Directory.Name -ne "nested") { throw "目录结构没有保留" }

    Write-Host ""
    Write-Host "E2E PASS"
    Write-Host "  传输状态   $($finalB.status)"
    Write-Host "  保存目录   $($savedHello.Directory.FullName)"
    Write-Host "  文件大小   $total 字节（2 个文件，含嵌套目录）"
} catch {
    Write-Host ""
    Write-Host "E2E FAIL: $($_.Exception.Message)" -ForegroundColor Red
    if (Test-Path $errA) { Write-Host "`n--- A stderr ---"; Get-Content $errA -Tail 40 }
    if (Test-Path $errB) { Write-Host "`n--- B stderr ---"; Get-Content $errB -Tail 40 }
    exit 1
} finally {
    if ($procA -and -not $procA.HasExited) { Stop-Process -Id $procA.Id -Force -ErrorAction SilentlyContinue }
    if ($procB -and -not $procB.HasExited) { Stop-Process -Id $procB.Id -Force -ErrorAction SilentlyContinue }
}
