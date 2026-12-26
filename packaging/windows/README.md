# Windows package managers

Stable release builds produce `mullama-<version>-windows-x64.zip` and
`mullama-<version>-windows-arm64.zip`. These are new assets starting with the
next successful stable package build. Published v0.5.1 archives predate them.

Extract the entire archive. `mullama.exe` runs `vulkan\mullama.exe` when both
the backend and Windows Vulkan loader are present, otherwise `cpu\mullama.exe`.
Set `$env:MULLAMA_BACKEND = 'cpu'` or `'vulkan'` to force one. ARM64 releases
can omit Vulkan if that build fails. CUDA is a separate download. Use
`mullama hardware` to inspect available devices. Neither the launcher nor the
package scripts download models.

## Install and update

Use one package manager at a time. The following registry commands become
available **after** publication and any required registry review:

| Channel | Install | Upgrade | Remove |
|---|---|---|---|
| WinGet | `winget install --exact --id Mullama.Mullama` | `winget upgrade --exact --id Mullama.Mullama` | `winget uninstall --exact --id Mullama.Mullama` |
| Scoop | `scoop install mullama/mullama` | `scoop update mullama` | `scoop uninstall mullama` |
| Chocolatey | `choco install mullama` | `choco upgrade mullama` | `choco uninstall mullama` |

For Scoop, register the bucket once with
`scoop bucket add mullama https://github.com/local-llm-net/scoop-bucket`.
Before bucket publication, use the `mullama.json` URL on a release that includes
it: `scoop install https://github.com/local-llm-net/mullama/releases/latest/download/mullama.json`.
Direct URLs do not provide the bucket's update tracking.

Run `mullama daemon stop` and close foreground sessions before upgrades or
removals. Restart with `mullama daemon start` if needed. Keep `MULLAMA_HOME`
outside the package directory. Packages leave normal user data in place.
Chocolatey checks for processes running from its tools directory before modifying
it. The standalone PowerShell installer has its own update path; avoid mixing it
with package-managed installations.

## Build and verify

Run **Release** with `publish` off on a stable workspace version. Native Windows
jobs verify input SHA-256 files, compile the launcher, run CLI and daemon tests,
and upload the `portable-x64` and `portable-arm64` artifacts. The combined
`windows-packages` artifact contains both ZIPs and checksums, a WinGet manifest
ZIP, Scoop JSON and a Chocolatey `.nupkg`. The workflow checks every manifest
against both ZIP hashes, runs `winget validate` and invokes `choco pack`.
On a publishing run these assets are attached to the GitHub release when
packaging succeeds. Check the package job separately because upstream release
policy allows partial releases.

To reproduce locally, run this for each architecture on its native machine
with Rust MSVC and the matching CLI ZIPs and `.sha256` files in `inputs`:

```powershell
$v = (Select-String '^version = "([^"]+)"' Cargo.toml | Select-Object -First 1).Matches[0].Groups[1].Value
./packaging/windows/bundle.ps1 -Version $v -Arch x64 -InputDir inputs -OutputDir dist
```

Use `-Arch arm64` on ARM64. Collect both resulting archives and checksums in
`dist`, then run from the repository root with WinGet and Chocolatey installed:

```powershell
./packaging/windows/manifests.ps1 -Version $v -InputDir dist -OutputDir dist/generated
./packaging/windows/test-manifests.ps1 -Version $v -InputDir dist -OutputDir dist/generated
winget validate --manifest "dist/generated/winget/manifests/m/Mullama/Mullama/$v"
choco pack dist/generated/chocolatey/mullama.nuspec --output-directory dist
```

Generated URLs point to the matching GitHub tag. End-to-end registry installs
require those immutable release assets to be publicly available.

## One-time publication setup

The `publish-windows` job is disabled by default. It runs only on stable
`vX.Y.Z` tag pushes in `local-llm-net/mullama`, after a successful package job
and GitHub Release. It checks the published asset digests before submission.
Configure the **windows-packages** GitHub environment with required reviewers
and protected release tags. Set each repository variable to `true` only after
the corresponding account and environment secret are ready:

| Repository variable | Environment secret | Requirements |
|---|---|---|
| `PUBLISH_WINGET` | `WINGET_CREATE_GITHUB_TOKEN` | A [WinGet Create publishing identity](https://github.com/microsoft/winget-create/blob/main/doc/token.md) able to submit a PR to `microsoft/winget-pkgs`. Check the proposed ID before first submission. |
| `PUBLISH_SCOOP` | `SCOOP_BUCKET_TOKEN` | Create `local-llm-net/scoop-bucket` with `bucket/.gitkeep` on its default branch. Grant contents write only on that repository. |
| `PUBLISH_CHOCO` | `CHOCOLATEY_API_KEY` | Chocolatey Community publisher account with rights to publish `mullama`. |

Submission does not guarantee approval. Review the generated artifacts before
the first submission. No MSI, Store listing, code-signing certificate or
registry account is created by this workflow.
