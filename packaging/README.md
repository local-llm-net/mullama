# Packaging and release publishing

See [Windows package managers](windows/README.md) for WinGet, Scoop and
Chocolatey artifacts, release checks and opt-in publication.

## Registries the release workflow publishes to

`.github/workflows/release.yml` runs on a `v*` tag (or manually with `publish` off as a dry run).
It publishes to four places. Each one needs a one-time setting by an owner of that registry
account; the workflow cannot create them.

| Registry | Job / environment | One-time setup |
|---|---|---|
| crates.io (`mullama`) | `publish-crate` / `crates-io` | crates.io → crate `mullama` → Settings → Trusted Publishing → add GitHub: owner `local-llm-net`, repo `mullama`, workflow `release.yml`, environment `crates-io`. Fallback: a `CARGO_REGISTRY_TOKEN` secret in the `crates-io` environment. |
| PyPI (`mullama`) | `publish-pypi` / `pypi` | pypi.org → Account → Publishing → add a *pending* publisher (the project does not exist yet): project `mullama`, owner `local-llm-net`, repo `mullama`, workflow `release.yml`, environment `pypi`. No secret needed. |
| npm (`mullama`) | `publish-npm` / `npm` | npm only accepts a trusted publisher on a package that already exists. First release: add an `NPM_TOKEN` secret (granular token with publish rights, bypass 2FA) to the `npm` environment. After it is published: npmjs.com → `mullama` → Settings → Trusted Publisher → GitHub Actions: `local-llm-net` / `mullama` / `release.yml` / environment `npm`, then delete the secret. |
| GHCR (`ghcr.io/local-llm-net/mullama`) | `build-docker` / `ghcr` | Uses `GITHUB_TOKEN`. The package is private by default: org → Packages → `mullama` → Package settings → Change visibility → Public (#19). |

Before tagging, run the workflow manually (Actions → Release → Run workflow, `publish` off).
It builds every artifact and the npm tarball and runs `cargo publish --dry-run`; nothing is uploaded.

## npm package layout

The npm package `mullama` is a single package that carries the prebuilt `.node` module and CLI
binary for linux-x64-gnu, linux-arm64-gnu, darwin-x64, darwin-arm64 and win32-x64-msvc
(`index.js` and `bin/mullama.js` load the file for the running platform). It is published from a
tarball built by the `package-npm` job, without lifecycle scripts.

## Python wheels

One wheel per CPython 3.9 to 3.13 per platform (Linux x86_64/aarch64 manylinux_2_31, macOS
x86_64/arm64, Windows x64). rust-numpy does not support abi3, so each version is built separately.

## Homebrew

`homebrew/mullama.rb` is a ready formula for the prebuilt CLI archives. To publish it, create a
tap repository (`local-llm-net/homebrew-tap`), copy the file to `Formula/mullama.rb`, and bump
`version` and the four `sha256` values on each release. Users then run
`brew install local-llm-net/tap/mullama`.
