# Generate every package from the exact ZIP bytes attached to the same release.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$InputDir,
    [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference = 'Stop'
$repo = 'https://github.com/local-llm-net/mullama'
$id = 'Mullama.Mullama'
$winget = Join-Path $OutputDir "winget/manifests/m/Mullama/Mullama/$Version"
$bucket = Join-Path $OutputDir 'bucket'
$choco = Join-Path $OutputDir 'chocolatey'
$tools = Join-Path $choco 'tools'
foreach ($dir in $winget,$bucket,$tools) {
    New-Item -ItemType Directory -Force -Path $dir | Out-Null
}
$installers = @()
$architecture = [ordered]@{}
$downloads = @()
foreach ($arch in 'x64','arm64') {
    $name = "mullama-$Version-windows-$arch.zip"
    $file = Join-Path $InputDir $name
    $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash
    $expected = ((Get-Content -LiteralPath "$file.sha256" -Raw).Trim() -split '\s+')[0]
    if ($hash -ne $expected) { throw "Checksum mismatch: $name" }
    $url = "$repo/releases/download/v$Version/$name"
    $installers += @"
- Architecture: $arch
  InstallerUrl: $url
  InstallerSha256: $hash
"@
    $key = if ($arch -eq 'x64') { '64bit' } else { 'arm64' }
    $architecture[$key] = [ordered]@{ url = $url; hash = $hash.ToLowerInvariant() }
    $downloads += "    '$arch' = @{ url = '$url'; checksum = '$hash' }"
}
@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.1.9.0.schema.json
PackageIdentifier: $id
PackageVersion: $Version
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.9.0
"@ | Set-Content "$winget/$id.yaml" -Encoding ascii
@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.1.9.0.schema.json
PackageIdentifier: $id
PackageVersion: $Version
PackageLocale: en-US
Publisher: Mullama
PublisherUrl: $repo
PublisherSupportUrl: $repo/issues
PackageName: Mullama
PackageUrl: $repo
License: MIT
LicenseUrl: $repo/blob/v$Version/LICENSE
ShortDescription: Run local GGUF models with a CLI, web UI and OpenAI-compatible API.
Moniker: mullama
ReleaseNotesUrl: $repo/releases/tag/v$Version
ManifestType: defaultLocale
ManifestVersion: 1.9.0
"@ | Set-Content "$winget/$id.locale.en-US.yaml" -Encoding ascii
@"
# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.1.9.0.schema.json
PackageIdentifier: $id
PackageVersion: $Version
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: mullama.exe
  PortableCommandAlias: mullama
Commands:
- mullama
Installers:
$($installers -join "`n")
ManifestType: installer
ManifestVersion: 1.9.0
"@ | Set-Content "$winget/$id.installer.yaml" -Encoding ascii

[ordered]@{
    version = $Version
    description = 'Run local GGUF models with a CLI, web UI and OpenAI-compatible API.'
    homepage = $repo
    license = 'MIT'
    architecture = $architecture
    bin = 'mullama.exe'
    checkver = 'github'
    notes = 'Stop the daemon with mullama daemon stop before updating or uninstalling.'
} | ConvertTo-Json -Depth 5 | Set-Content "$bucket/mullama.json" -Encoding ascii

@"
<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://schemas.microsoft.com/packaging/2015/06/nuspec.xsd">
  <metadata>
    <id>mullama</id>
    <version>$Version</version>
    <title>Mullama</title>
    <authors>local-llm.net</authors>
    <projectUrl>$repo</projectUrl>
    <packageSourceUrl>$repo/tree/v$Version/packaging/windows</packageSourceUrl>
    <licenseUrl>$repo/blob/v$Version/LICENSE</licenseUrl>
    <requireLicenseAcceptance>false</requireLicenseAcceptance>
    <description>Run local GGUF models using a command-line client, embedded web UI and OpenAI-compatible API. Includes CPU and optional Vulkan acceleration. Stop Mullama before updating.</description>
    <releaseNotes>$repo/releases/tag/v$Version</releaseNotes>
    <tags>mullama llm gguf inference cli</tags>
  </metadata>
  <files><file src="tools\**" target="tools" /></files>
</package>
"@ | Set-Content "$choco/mullama.nuspec" -Encoding ascii
$template = Get-Content -LiteralPath "$PSScriptRoot/chocolateyinstall.ps1.in" -Raw
$template.Replace('@DOWNLOADS@', ($downloads -join "`n")) |
    Set-Content "$tools/chocolateyinstall.ps1" -Encoding ascii
Copy-Item "$PSScriptRoot/chocolateybeforemodify.ps1" $tools
