<#
.SYNOPSIS
    Set up a Windows machine (x64 or Arm64) to build Mullama from source, then build it.

.DESCRIPTION
    Uses winget to install what is missing: Rust (rustup), Git, CMake, LLVM (libclang for
    bindgen), Node.js LTS and Visual Studio 2022 Build Tools with the C++ workload (plus the
    ClangCL toolset on Arm64). Optionally the Vulkan SDK. Turns on long paths, suggests a short
    CARGO_TARGET_DIR, fetches the llama.cpp submodule and ends with `cargo build --features daemon`.

    Safe to run again: each step is skipped when already done. Works in Windows PowerShell 5.1 and
    PowerShell 7. See BUILDING.md for what each step is for and how to do it by hand.

.PARAMETER Vulkan
    Also install the Vulkan SDK (for `--features vulkan`).

.PARAMETER DryRun
    Only check and print what would be installed or changed; change nothing.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1 -Vulkan -DryRun
#>
[CmdletBinding()]
param(
    [switch]$Vulkan,
    [switch]$DryRun
)

$ErrorActionPreference = 'Stop'
$InformationPreference = 'Continue'

$RepoRoot = Split-Path -Parent $PSScriptRoot
$script:StepNumber = 0
$MinCMake = [version]'3.29'
$MinCMakeVs2026 = [version]'4.2'

function Write-Step([string]$Message) {
    $script:StepNumber++
    Write-Information ''
    Write-Information ("==> [{0}] {1}" -f $script:StepNumber, $Message)
}

function Write-Detail([string]$Message) {
    Write-Information ("    {0}" -f $Message)
}

function Exit-Setup([string]$Message) {
    Write-Information ''
    Write-Information "error: $Message"
    exit 1
}

# Run a native command, or only print it with -DryRun. Fails on a non-zero exit code.
function Invoke-Native {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [string[]]$ArgumentList = @(),
        [int[]]$OkExitCodes = @(0)
    )
    $shown = ($FilePath, ($ArgumentList -join ' ')) -join ' '
    if ($DryRun) {
        Write-Detail "would run: $shown"
        return
    }
    Write-Detail "running: $shown"
    & $FilePath @ArgumentList
    if ($OkExitCodes -notcontains $LASTEXITCODE) {
        Exit-Setup "'$shown' failed with exit code $LASTEXITCODE"
    }
}

# A native command's trimmed stdout; stderr and a non-zero exit code are ignored (in Windows
# PowerShell 5.1, redirected stderr would otherwise stop the script).
function Get-NativeOutput {
    param([Parameter(Mandatory = $true)][string]$FilePath, [string[]]$ArgumentList = @())
    $ErrorActionPreference = 'Continue'
    $out = & $FilePath @ArgumentList 2>$null | Out-String
    return $out.Trim()
}

function Test-Command([string]$Name) {
    return [bool](Get-Command $Name -ErrorAction SilentlyContinue)
}

# winget installs don't update this session's PATH: reload it from the registry, keeping
# entries that only exist in this session.
function Sync-SessionPath {
    $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
    $user = [Environment]::GetEnvironmentVariable('Path', 'User')
    $entries = @()
    foreach ($part in (($machine, $user, $env:Path) -join ';').Split(';')) {
        if ($part -and ($entries -notcontains $part)) { $entries += $part }
    }
    $cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
    if ((Test-Path $cargoBin) -and ($entries -notcontains $cargoBin)) { $entries += $cargoBin }
    $env:Path = $entries -join ';'
}

function Install-WingetPackage {
    param(
        [Parameter(Mandatory = $true)][string]$Id,
        [string[]]$Extra = @()
    )
    # 0x8A15002B (no applicable upgrade) and 0x8A150061 (already installed) are fine too.
    Invoke-Native -FilePath 'winget' -ArgumentList (@('install', '--id', $Id, '--exact', '--source', 'winget',
            '--accept-package-agreements', '--accept-source-agreements', '--disable-interactivity') + $Extra) `
        -OkExitCodes @(0, -1978335189, -1978335135)
    if (-not $DryRun) { Sync-SessionPath }
}

function Get-OsArchitecture {
    try {
        return [System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString()
    } catch {
        # Older .NET Framework: PROCESSOR_ARCHITEW6432 is set in an emulated process.
        $arch = $env:PROCESSOR_ARCHITEW6432
        if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
        if ($arch -eq 'ARM64') { return 'Arm64' }
        return 'X64'
    }
}

function Get-CMakeVersion {
    if (-not (Test-Command 'cmake')) { return $null }
    $line = Get-NativeOutput -FilePath 'cmake' -ArgumentList @('--version')
    if ($line -match '(\d+\.\d+(\.\d+)?)') { return [version]$Matches[1] }
    return $null
}

$Vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'

function Get-VisualStudio {
    param([string[]]$Requires = @(), [string]$Version = '')
    if (-not (Test-Path $Vswhere)) { return $null }
    $vsArgs = @('-latest', '-products', '*', '-format', 'json')
    if ($Requires.Count -gt 0) { $vsArgs += @('-requires') + $Requires }
    if ($Version) { $vsArgs += @('-version', $Version) }
    $json = Get-NativeOutput -FilePath $Vswhere -ArgumentList $vsArgs
    if (-not $json) { return $null }
    $found = $json | ConvertFrom-Json
    if ($found -and @($found).Count -gt 0) { return @($found)[0] }
    return $null
}

# ---------------------------------------------------------------------------

if ($env:OS -ne 'Windows_NT') { Exit-Setup 'this script is for Windows; see BUILDING.md for other systems.' }

$Arch = Get-OsArchitecture
$IsArm64 = $Arch -eq 'Arm64'
$IsAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)

Write-Information "Mullama development setup: Windows $Arch, PowerShell $($PSVersionTable.PSVersion)"
if ($DryRun) { Write-Information 'Dry run: nothing will be installed or changed.' }

Write-Step 'winget'
if (Test-Command 'winget') {
    Write-Detail "found: winget $(Get-NativeOutput -FilePath 'winget' -ArgumentList @('--version'))"
} else {
    Exit-Setup 'winget is missing. Install "App Installer" from the Microsoft Store (or https://aka.ms/getwinget), then run this script again.'
}

Write-Step 'Git'
if (Test-Command 'git') {
    Write-Detail "found: $(Get-NativeOutput -FilePath 'git' -ArgumentList @('--version'))"
} else {
    Install-WingetPackage -Id 'Git.Git'
}

Write-Step 'Visual Studio 2022 Build Tools (C++)'
$cppComponents = @('Microsoft.VisualStudio.Component.VC.Tools.x86.x64')
if ($IsArm64) {
    $cppComponents += @(
        'Microsoft.VisualStudio.Component.VC.Tools.ARM64',
        # ClangCL: build.rs builds llama.cpp with `-T ClangCL` on Arm64.
        'Microsoft.VisualStudio.Component.VC.Llvm.Clang',
        'Microsoft.VisualStudio.Component.VC.Llvm.ClangToolset'
    )
}
$vsWithCpp = Get-VisualStudio -Requires $cppComponents
$vsAny = Get-VisualStudio
if ($vsWithCpp) {
    Write-Detail "found: $($vsWithCpp.displayName) at $($vsWithCpp.installationPath)"
} elseif ($vsAny) {
    # Visual Studio is there, but without (all) the C++ components: add them.
    Write-Detail "found $($vsAny.displayName) without the needed C++ components; adding them (a UAC prompt may appear)."
    $setup = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\setup.exe'
    $adds = @()
    foreach ($c in $cppComponents) { $adds += @('--add', $c) }
    if ($DryRun) {
        Write-Detail "would run: $setup modify --installPath `"$($vsAny.installationPath)`" --passive --norestart $($adds -join ' ')"
    } else {
        $p = Start-Process -Wait -PassThru -FilePath $setup -ArgumentList (@('modify', '--installPath', "`"$($vsAny.installationPath)`"", '--passive', '--norestart') + $adds)
        if ($p.ExitCode -ne 0 -and $p.ExitCode -ne 3010) { Exit-Setup "Visual Studio Installer exited with $($p.ExitCode)" }
    }
} else {
    Write-Detail 'not found; installing the Build Tools (a UAC prompt may appear; this takes a while).'
    $override = '--wait --passive --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'
    foreach ($c in $cppComponents) { $override += " --add $c" }
    Install-WingetPackage -Id 'Microsoft.VisualStudio.2022.BuildTools' -Extra @('--override', $override)
}
$vs2026 = Get-VisualStudio -Version '[18.0,19.0)'

Write-Step 'CMake'
$needCMake = $MinCMake
if ($vs2026) {
    $needCMake = $MinCMakeVs2026
    Write-Detail "Visual Studio 2026 is installed: CMake $needCMake or newer is needed for its generator."
}
$cmakeVersion = Get-CMakeVersion
if ($cmakeVersion -and $cmakeVersion -ge $needCMake) {
    Write-Detail "found: CMake $cmakeVersion"
} else {
    if ($cmakeVersion) { Write-Detail "CMake $cmakeVersion is older than $needCMake; upgrading." }
    Install-WingetPackage -Id 'Kitware.CMake'
    if (-not $DryRun) {
        $cmakeVersion = Get-CMakeVersion
        if (-not $cmakeVersion -or $cmakeVersion -lt $needCMake) {
            Exit-Setup "CMake $needCMake+ is needed but '$((Get-Command cmake -ErrorAction SilentlyContinue).Source)' is $cmakeVersion. Remove the older CMake from PATH (Visual Studio's bundled one comes first in a Developer prompt)."
        }
        Write-Detail "CMake $cmakeVersion"
    }
}

Write-Step 'LLVM (libclang for bindgen)'
$libclangDirs = @()
if ($env:LIBCLANG_PATH) { $libclangDirs += $env:LIBCLANG_PATH }
$libclangDirs += @((Join-Path $env:ProgramFiles 'LLVM\bin'))
if ($vsWithCpp) {
    $libclangDirs += @((Join-Path $vsWithCpp.installationPath 'VC\Tools\Llvm\x64\bin'),
        (Join-Path $vsWithCpp.installationPath 'VC\Tools\Llvm\ARM64\bin'))
}
$libclang = $libclangDirs | Where-Object { Test-Path (Join-Path $_ 'libclang.dll') } | Select-Object -First 1
if ($libclang) {
    Write-Detail "found: $libclang\libclang.dll"
} else {
    Install-WingetPackage -Id 'LLVM.LLVM'
    Write-Detail "bindgen finds it in $env:ProgramFiles\LLVM; set LIBCLANG_PATH if you install it elsewhere."
}

Write-Step 'Node.js LTS (for the embedded-ui feature)'
if (Test-Command 'node') {
    Write-Detail "found: node $(Get-NativeOutput -FilePath 'node' -ArgumentList @('--version'))"
} else {
    Install-WingetPackage -Id 'OpenJS.NodeJS.LTS'
}

if ($Vulkan) {
    Write-Step 'Vulkan SDK'
    if ($env:VULKAN_SDK -and (Test-Path $env:VULKAN_SDK)) {
        Write-Detail "found: $env:VULKAN_SDK"
    } else {
        Install-WingetPackage -Id 'KhronosGroup.VulkanSDK'
        Write-Detail 'open a new terminal afterwards so VULKAN_SDK is set.'
    }
    if ($IsArm64) {
        Write-Detail 'Arm64: the SDK needs its ARM64 component (Lib-ARM64). If it is missing, rerun the LunarG installer'
        Write-Detail 'and select it, or: vulkansdk-windows-X64-<version>.exe --accept-licenses --default-answer --confirm-command install com.lunarg.vulkan.arm64'
    }
}

Write-Step 'Rust (rustup)'
Sync-SessionPath
if (-not (Test-Command 'rustup')) {
    Install-WingetPackage -Id 'Rustlang.Rustup'
}
if (Test-Command 'rustup') {
    $toolchain = Get-NativeOutput -FilePath 'rustup' -ArgumentList @('show', 'active-toolchain')
    if (-not $toolchain) {
        Invoke-Native -FilePath 'rustup' -ArgumentList @('default', 'stable')
    } else {
        Write-Detail "active toolchain: $toolchain"
    }
    if (-not $DryRun) { Write-Detail (Get-NativeOutput -FilePath 'rustc' -ArgumentList @('--version')) }
} elseif (-not $DryRun) {
    Exit-Setup 'rustup is not on PATH yet. Open a new terminal and run this script again.'
}

Write-Step 'Long paths'
$fsKey = 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem'
$longPaths = (Get-ItemProperty -Path $fsKey -Name LongPathsEnabled -ErrorAction SilentlyContinue).LongPathsEnabled
if ($longPaths -eq 1) {
    Write-Detail 'Windows long paths: on'
} elseif ($IsAdmin) {
    if ($DryRun) {
        Write-Detail "would set $fsKey\LongPathsEnabled = 1"
    } else {
        New-ItemProperty -Path $fsKey -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force | Out-Null
        Write-Detail 'Windows long paths: turned on'
    }
} else {
    Write-Detail 'Windows long paths are off, and turning them on needs an elevated shell. In "Run as administrator" PowerShell:'
    Write-Detail "  New-ItemProperty -Path $fsKey -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force"
    Write-Detail 'Until then, a short CARGO_TARGET_DIR (below) avoids most path-length failures.'
}
if (Test-Command 'git') {
    $gitLong = Get-NativeOutput -FilePath 'git' -ArgumentList @('config', '--global', '--get', 'core.longpaths')
    if ($gitLong -eq 'true') {
        Write-Detail 'git core.longpaths: on'
    } else {
        Invoke-Native -FilePath 'git' -ArgumentList @('config', '--global', 'core.longpaths', 'true')
    }
}

Write-Step 'Cargo target directory'
if ($env:CARGO_TARGET_DIR) {
    Write-Detail "CARGO_TARGET_DIR = $env:CARGO_TARGET_DIR"
} else {
    $defaultTarget = Join-Path $RepoRoot 'target'
    Write-Detail "builds go to $defaultTarget ($($defaultTarget.Length) characters)."
    Write-Detail 'llama.cpp builds deep below it; a short target directory avoids MSBuild path-length errors (FTK1011). To use one:'
    Write-Detail '  [Environment]::SetEnvironmentVariable("CARGO_TARGET_DIR", "C:\t", "User")   # then open a new terminal'
}

Write-Step 'llama.cpp submodule'
if (Test-Path (Join-Path $RepoRoot 'llama.cpp\include\llama.h')) {
    Write-Detail 'present'
} else {
    Push-Location $RepoRoot
    try {
        Invoke-Native -FilePath 'git' -ArgumentList @('submodule', 'update', '--init', '--recursive')
    } finally {
        Pop-Location
    }
}

Write-Step 'cargo build --features daemon'
Push-Location $RepoRoot
try {
    Invoke-Native -FilePath 'cargo' -ArgumentList @('build', '--features', 'daemon')
} finally {
    Pop-Location
}

Write-Information ''
if ($DryRun) {
    Write-Information 'Dry run finished.'
} else {
    $target = $env:CARGO_TARGET_DIR
    if (-not $target) { $target = Join-Path $RepoRoot 'target' }
    Write-Information "Done. The CLI is at $(Join-Path $target 'debug\mullama.exe')"
    Write-Information 'Unit tests: cargo test --lib --features daemon. More in BUILDING.md.'
}
