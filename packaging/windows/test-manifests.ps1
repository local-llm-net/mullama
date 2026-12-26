param(
    [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][string]$InputDir,
    [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
$scoop = Get-Content -Raw "$OutputDir/bucket/mullama.json" | ConvertFrom-Json
$nuspec = [xml](Get-Content -Raw "$OutputDir/chocolatey/mullama.nuspec")
$installer = Get-Content -Raw "$OutputDir/winget/manifests/m/Mullama/Mullama/$Version/Mullama.Mullama.installer.yaml"
$script = Get-Content -Raw "$OutputDir/chocolatey/tools/chocolateyinstall.ps1"
[void][scriptblock]::Create($script)
if ($scoop.version -ne $Version -or $nuspec.package.metadata.version -ne $Version -or $scoop.bin -ne 'mullama.exe') {
    throw 'Incorrect package version or launcher'
}
foreach ($arch in 'x64','arm64') {
    $key = if ($arch -eq 'x64') { '64bit' } else { 'arm64' }
    $file = "mullama-$Version-windows-$arch.zip"
    $url = "https://github.com/local-llm-net/mullama/releases/download/v$Version/$file"
    $hash = (Get-FileHash -LiteralPath (Join-Path $InputDir $file)).Hash
    if ($scoop.architecture.$key.url -ne $url -or $scoop.architecture.$key.hash -ne $hash) {
        throw "Incorrect Scoop entry for $arch"
    }
    if (!$script.Contains("'$arch' = @{ url = '$url'; checksum = '$hash' }")) {
        throw "Incorrect Chocolatey entry for $arch"
    }
    if (!$installer.Replace("`r", '').Contains("- Architecture: $arch`n  InstallerUrl: $url`n  InstallerSha256: $hash")) {
        throw "Incorrect WinGet entry for $arch"
    }
}
