# Assemble one portable archive from the native release artifacts for this CPU.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][ValidateSet('x64','arm64')][string]$Arch,
    [Parameter(Mandatory)][string]$InputDir,
    [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
$triple = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
$stage = "mullama-$Version-$triple"
$temp = Join-Path ([IO.Path]::GetTempPath()) "mullama-pack-$([guid]::NewGuid())"
try {
    New-Item -ItemType Directory $temp | Out-Null
    $root = New-Item -ItemType Directory (Join-Path $temp 'portable')
    foreach ($backend in 'cpu','vulkan') {
        $folder = if ($backend -eq 'cpu') { $stage } else { "$stage-vulkan" }
        $zip = Join-Path $InputDir "$folder.zip"
        if ($backend -eq 'vulkan' -and $Arch -eq 'arm64' -and !(Test-Path -LiteralPath $zip)) {
            Write-Warning 'ARM64 Vulkan archive unavailable; shipping CPU only.'
            continue
        }
        $hash = ((Get-Content -Raw -LiteralPath "$zip.sha256").Trim() -split '\s+')[0]
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $hash) {
            throw "Checksum mismatch: $zip"
        }
        Expand-Archive -LiteralPath $zip -DestinationPath $temp
        $source = Join-Path $temp $folder
        $dest = New-Item -ItemType Directory (Join-Path $root.FullName $backend)
        Copy-Item -LiteralPath (Join-Path $source 'mullama.exe') -Destination $dest.FullName
        if ($backend -eq 'cpu') {
            Copy-Item -LiteralPath (Join-Path $source 'LICENSE') -Destination $root.FullName
        }
    }
    $launcher = Join-Path $temp 'mullama.exe'
    rustc --edition 2021 --target $triple -C opt-level=s -C target-feature=+crt-static `
        -C strip=symbols "$PSScriptRoot\launcher.rs" -o $launcher
    if ($LASTEXITCODE) { throw 'Launcher compilation failed' }
    # Keep compiler intermediates and the MSVC symbol database out of the ZIP.
    Move-Item -LiteralPath $launcher -Destination $root.FullName
    $launcher = Join-Path $root.FullName 'mullama.exe'
    $previous = $env:MULLAMA_BACKEND
    try {
        foreach ($mode in 'cpu','auto') {
            $env:MULLAMA_BACKEND = $mode
            $result = & $launcher --version
            if ($LASTEXITCODE -ne 0 -or $result -ne "mullama $Version") {
                throw "Portable $mode version check failed: $result"
            }
        }
    } finally { $env:MULLAMA_BACKEND = $previous }
    New-Item -ItemType Directory -Force $OutputDir | Out-Null
    $name = "mullama-$Version-windows-$Arch.zip"
    $archive = Join-Path $OutputDir $name
    Compress-Archive -Path "$($root.FullName)\*" -DestinationPath $archive -Force
    $sha = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    "$sha  $name" | Set-Content -LiteralPath "$archive.sha256" -Encoding ascii
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
}
