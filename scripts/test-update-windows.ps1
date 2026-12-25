param([Parameter(Mandatory)][string]$Binary)

$ErrorActionPreference = 'Stop'
$Binary = (Resolve-Path -LiteralPath $Binary).Path
$versionOutput = & $Binary --version
if ($versionOutput -notmatch '^mullama (\S+)$') { throw 'Unexpected CLI version' }
$expectedVersion = $Matches[1]
. "$PSScriptRoot\install.ps1"

$previousBackend = $env:MULLAMA_BACKEND
try {
    $env:MULLAMA_BACKEND = 'cpu'
    $target = Get-Target
    if ((Get-ReleaseTarget $target) -ne $target) { throw 'CPU override failed' }
    $env:MULLAMA_BACKEND = 'auto'
    $expected = if (Test-Path "$env:SystemRoot\System32\vulkan-1.dll") { "$target-vulkan" } else { $target }
    if ((Get-ReleaseTarget $target) -ne $expected) { throw 'Automatic build selection failed' }
} finally {
    $env:MULLAMA_BACKEND = $previousBackend
}

$InstallDir = Join-Path ([IO.Path]::GetTempPath()) "Mullama update $([guid]::NewGuid())"
New-Item -ItemType Directory $InstallDir | Out-Null
try {
    $dest = Join-Path $InstallDir 'mullama.exe'
    Set-Content -LiteralPath $dest -Value 'old version'
    Set-Content -LiteralPath (Join-Path $InstallDir 'keep.txt') -Value 'keep'
    try {
        Install-VerifiedBinary $Binary 'invalid-version'
        throw 'Unexpectedly accepted incorrect version'
    } catch {
        if ($_.Exception.Message -notlike '*failed version check*') { throw }
    }
    if ((Get-Content -LiteralPath $dest) -ne 'old version') { throw 'Failed upgrade changed the original' }
    $locked = [IO.File]::Open($dest, 'Open', 'Read', 'Read')
    try {
        try {
            Install-VerifiedBinary $Binary $expectedVersion
            throw 'Unexpectedly replaced a locked executable'
        } catch [System.Management.Automation.MethodInvocationException] {
            if ($_.Exception.InnerException -isnot [IO.IOException]) { throw }
        }
    } finally {
        $locked.Dispose()
    }
    if ((Get-Content -LiteralPath $dest) -ne 'old version') { throw 'Locked upgrade changed the original' }
    Install-VerifiedBinary $Binary $expectedVersion
    $installed = (Get-Item -LiteralPath $dest).LastWriteTimeUtc
    Install-VerifiedBinary $Binary $expectedVersion
    if ((Get-Item -LiteralPath $dest).LastWriteTimeUtc -ne $installed) { throw 'Redundant replacement' }
    if ((Get-FileHash $dest).Hash -ne (Get-FileHash $Binary).Hash) { throw 'Unexpected installed binary' }
    if (@(Get-ChildItem $InstallDir -Force).Count -ne 2 -or !(Test-Path "$InstallDir\keep.txt")) {
        throw 'Unexpected files after update'
    }
    Write-Host 'Windows upgrade and failed-update checks passed.'
} finally {
    Remove-Item -LiteralPath $InstallDir -Recurse -Force
}
