# Mullama installer script for Windows
# Usage: iwr https://raw.githubusercontent.com/local-llm-net/mullama/main/scripts/install.ps1 -useb | iex

$ErrorActionPreference = "Stop"

# Configuration
$Repo = "local-llm-net/mullama"
$BinaryName = "mullama"
$InstallDir = if ($env:MULLAMA_INSTALL_DIR) { $env:MULLAMA_INSTALL_DIR } else { "$env:LOCALAPPDATA\Programs\Mullama" }

# Colors
function Write-Info { Write-Host "[INFO] $args" -ForegroundColor Blue }
function Write-Success { Write-Host "[OK] $args" -ForegroundColor Green }
function Write-Warn { Write-Host "[WARN] $args" -ForegroundColor Yellow }
function Write-Err { Write-Host "[ERROR] $args" -ForegroundColor Red; exit 1 }

# Detect architecture, emit a Rust target triple
function Get-Target {
    $arch = [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture
    switch ($arch) {
        "X64"   { return "x86_64-pc-windows-msvc" }
        "Arm64" { return "aarch64-pc-windows-msvc" }
        default { Write-Err "Unsupported architecture: $arch" }
    }
}

# Get latest version from GitHub
function Get-LatestVersion {
    Write-Info "Fetching latest version..."
    try {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ "User-Agent" = "Mullama-Installer" }
        $version = $release.tag_name -replace "^v", ""
        Write-Info "Latest version: v$version"
        return $version
    } catch {
        Write-Err "Failed to get latest version: $_"
    }
}

function Install-VerifiedBinary($Source, $Version) {
    $dest = Join-Path $InstallDir "$BinaryName.exe"
    $next = Join-Path $InstallDir "mullama-$([guid]::NewGuid()).exe"
    try {
        Copy-Item -LiteralPath $Source -Destination $next
        $actual = & $next --version
        if ($LASTEXITCODE -ne 0 -or "$actual".Trim() -ne "$BinaryName $Version") {
            throw "Downloaded executable failed version check: expected $BinaryName $Version."
        }
        if (Test-Path -LiteralPath $dest) {
            if ((Get-FileHash -LiteralPath $dest).Hash -eq (Get-FileHash -LiteralPath $next).Hash) {
                Write-Info "Already up to date."
                return
            }
            if (Get-Process -Name $BinaryName -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $dest }) {
                throw "Mullama is running. Stop the daemon and close Mullama, then retry the update."
            }
            # Same-volume replacement keeps the current executable intact while staging.
            # Windows PowerShell 5.1 converts $null to an invalid empty backup path.
            [IO.File]::Replace($next, $dest, [System.Management.Automation.Language.NullString]::Value)
        } else {
            [IO.File]::Move($next, $dest)
        }
    } finally {
        Remove-Item -LiteralPath $next -Force -ErrorAction SilentlyContinue
    }
}

function Get-ReleaseTarget($Target) {
    # Vulkan releases also include the CPU backend. Windows must be able to
    # load vulkan-1.dll before the executable can inspect the actual adapters.
    $loader = Test-Path -LiteralPath "$env:SystemRoot\System32\vulkan-1.dll"
    switch ($env:MULLAMA_BACKEND) {
        'cpu' { return $Target }
        'vulkan' {
            if (!$loader) { throw 'Vulkan loader missing. Install a Vulkan driver or select cpu.' }
            return "$Target-vulkan"
        }
        default {
            if ($env:MULLAMA_BACKEND -and $env:MULLAMA_BACKEND -ne 'auto') {
                throw 'MULLAMA_BACKEND must be auto, cpu or vulkan.'
            }
            if ($loader) { return "$Target-vulkan" }
            return $Target
        }
    }
}

# Download and extract
function Install-Mullama {
    param($Version, $Target)

    $stage = "$BinaryName-$Version-$Target"
    $filename = "$stage.zip"
    $downloadUrl = "https://github.com/$Repo/releases/download/v$Version/$filename"
    $tempDir = Join-Path $env:TEMP "mullama-install-$(Get-Random)"

    try {
        New-Item -ItemType Directory -Path $tempDir -Force | Out-Null

        Write-Info "Downloading $filename..."
        $zipPath = Join-Path $tempDir $filename
        Invoke-WebRequest -Uri $downloadUrl -OutFile $zipPath -UseBasicParsing

        Invoke-WebRequest -Uri "$downloadUrl.sha256" -OutFile "$zipPath.sha256" -UseBasicParsing
        $expected = ((Get-Content -LiteralPath "$zipPath.sha256" -Raw).Trim() -split '\s+')[0]
        if ($expected -notmatch '^[a-fA-F0-9]{64}$' -or (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash -ne $expected) {
            throw "SHA256 mismatch for $filename. Installation cancelled."
        }
        Write-Success "Verified download"

        Write-Info "Extracting..."
        Expand-Archive -Path $zipPath -DestinationPath $tempDir -Force

        if (-not (Test-Path $InstallDir)) {
            New-Item -ItemType Directory -Path $InstallDir -Force | Out-Null
        }

        # Archives stage the binary under <stage>/<binary>.exe
        Write-Info "Installing to $InstallDir..."
        $stagedExe = Join-Path (Join-Path $tempDir $stage) "$BinaryName.exe"
        $rootExe   = Join-Path $tempDir "$BinaryName.exe"
        if (Test-Path $stagedExe) {
            Install-VerifiedBinary $stagedExe $Version
        } elseif (Test-Path $rootExe) {
            Install-VerifiedBinary $rootExe $Version
        } else {
            Write-Err "Binary not found in archive (looked in $stage\ and root)"
        }

        Write-Success "Installed $BinaryName to $InstallDir"
    } finally {
        if (Test-Path $tempDir) {
            Remove-Item -Path $tempDir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

# Add to PATH
function Update-Path {
    $currentPath = [Environment]::GetEnvironmentVariable("Path", "User")

    if (($currentPath -split ';').TrimEnd('\') -notcontains $InstallDir.TrimEnd('\')) {
        Write-Info "Adding $InstallDir to PATH..."
        $newPath = (@($currentPath, $InstallDir) | Where-Object { $_ }) -join ';'
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")

        # Also update current session
        if (($env:Path -split ';') -notcontains $InstallDir) {
            $env:Path = "$env:Path;$InstallDir"
        }

        Write-Success "Added to PATH"
        Write-Warn "You may need to restart your terminal for PATH changes to take effect"
    } else {
        Write-Info "$InstallDir is already in PATH"
    }
}

# Print success message
function Show-SuccessMessage {
    Write-Host ""
    Write-Host "============================================" -ForegroundColor Green
    Write-Host "   Mullama installed successfully!" -ForegroundColor Green
    Write-Host "============================================" -ForegroundColor Green
    Write-Host ""
    Write-Host "Quick start:"
    Write-Host "  mullama run llama3.2:1b    # Run a model"
    Write-Host "  mullama serve              # Start the daemon"
    Write-Host "  mullama chat               # Interactive chat"
    Write-Host ""
    Write-Host "For more information, visit:"
    Write-Host "  https://github.com/$Repo"
    Write-Host ""
}

# Main
function Main {
    Write-Host ""
    Write-Host "================================" -ForegroundColor Cyan
    Write-Host "   Mullama Installer" -ForegroundColor Cyan
    Write-Host "================================" -ForegroundColor Cyan
    Write-Host ""

    $target = Get-ReleaseTarget (Get-Target)
    Write-Info "Detected target: $target"

    $version = Get-LatestVersion
    Install-Mullama -Version $version -Target $target
    Update-Path

    Show-SuccessMessage
}

if ($MyInvocation.InvocationName -ne '.') { Main }
