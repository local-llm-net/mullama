# Exercise a private daemon without downloading a model or using the user's config.
[CmdletBinding()]
param([string]$Binary = 'target\debug\mullama.exe')

$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path -LiteralPath $Binary).Path
& $Binary hardware
if ($LASTEXITCODE -ne 0) { throw 'Hardware detection failed' }
$id = [guid]::NewGuid().ToString('N')
$socket = "ipc://mullama-test-$id"
$testHome = Join-Path ([IO.Path]::GetTempPath()) "Mullama test $id"
$previousHome = $env:MULLAMA_HOME
$daemon = $null
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
try {
    $listener.Start()
    $port = $listener.LocalEndpoint.Port
} finally {
    $listener.Stop()
}

function Get-DaemonState {
    $json = & $Binary daemon status --socket $socket --json
    if ($LASTEXITCODE -ne 0 -or !$json) { throw 'Failed to query daemon status' }
    return ($json -join "`n" | ConvertFrom-Json).running
}

try {
    $env:MULLAMA_HOME = $testHome
    New-Item -ItemType Directory -Path $testHome | Out-Null
    $output = Join-Path $testHome 'start.txt'
    # Wait only for the launcher. A background child can inherit a pipeline handle.
    $launcher = Start-Process -FilePath $Binary -NoNewWindow -PassThru `
        -ArgumentList "daemon start --socket $socket --http-port $port" `
        -RedirectStandardOutput $output
    if (!$launcher.WaitForExit(45000)) { $launcher.Kill(); throw 'Launcher timed out' }
    $start = Get-Content -Raw -LiteralPath $output
    Write-Host $start
    if ($start -notmatch 'PID:\s+(\d+)') { throw 'Missing daemon PID' }
    $daemon = Get-Process -Id $Matches[1]
    if ((Get-DaemonState) -ne $true) { throw 'Daemon failed to start' }
    $base = "http://127.0.0.1:$port"
    Invoke-RestMethod "$base/health" -TimeoutSec 10 | Out-Null
    Invoke-RestMethod "$base/v1/models" -TimeoutSec 10 | Out-Null
    & $Binary daemon stop --socket $socket
    if ($LASTEXITCODE -ne 0 -or (Get-DaemonState) -ne $false) { throw 'Daemon failed to stop' }
    if (!$daemon.WaitForExit(10000)) { throw 'IPC stopped but daemon process remained alive' }
} catch {
    Get-Content -LiteralPath (Join-Path $testHome 'mullamad.log') -Tail 50 -ErrorAction SilentlyContinue
    & $Binary daemon stop --socket $socket --force
    if ($daemon -and !$daemon.HasExited) { $daemon.Kill() }
    throw
} finally {
    $env:MULLAMA_HOME = $previousHome
    Remove-Item -LiteralPath $testHome -Recurse -Force -ErrorAction SilentlyContinue
}
