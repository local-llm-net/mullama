# Building Mullama from source

This is the one place that says how to build Mullama on Linux, macOS and Windows. Other guides link
here. If you only want to run Mullama, use a [release binary](https://github.com/local-llm-net/mullama/releases),
`install.sh` / `scripts/install.ps1`, or the Docker image instead.

Mullama compiles [llama.cpp](https://github.com/ggml-org/llama.cpp) (the `llama.cpp` git submodule)
with CMake from `build.rs`, and generates the Rust bindings with bindgen, which needs libclang. So a
build needs, besides Rust: CMake, a C/C++ compiler, libclang and the submodule.

- [Quick start](#quick-start)
- [Requirements](#requirements)
- [Linux](#linux)
- [macOS](#macos)
- [Windows](#windows)
- [Cargo features](#cargo-features)
- [Environment variables](#environment-variables)
- [GPU backends](#gpu-backends)
- [Tests](#tests)
- [Troubleshooting](#troubleshooting)

## Quick start

```bash
git clone --recurse-submodules https://github.com/local-llm-net/mullama.git
cd mullama

# macOS
./scripts/setup-dev-macos.sh

# Windows (PowerShell)
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1

# then, on any OS
cargo build --features daemon        # library + the `mullama` CLI/daemon
cargo test --lib --features daemon   # unit tests; no model needed
```

The setup scripts install what is missing, are safe to run again, and end by running
`cargo build --features daemon`. On Linux, install the packages listed [below](#linux).

## Requirements

| | Linux | macOS | Windows |
|---|---|---|---|
| Rust | stable via [rustup](https://rustup.rs) (the crate's minimum is 1.89) | same | same, MSVC toolchain (`x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc`) |
| C/C++ compiler | GCC 9+ or Clang 10+ (C++17) | Xcode Command Line Tools | Visual Studio 2022 Build Tools, "Desktop development with C++" workload (+ ClangCL on Arm64) |
| CMake | 3.14+ | 3.14+ (`brew install cmake`) | 3.29+; 4.2+ if Visual Studio 2026 is installed |
| libclang (bindgen) | `libclang-dev` / `clang-devel` | included in the Command Line Tools | LLVM (`winget install LLVM.LLVM`) or the VS "C++ Clang Compiler for Windows" component |
| Git | with submodules | same | same, with long paths on |
| Node.js | 20+, only for the `embedded-ui` feature | same | same |
| Other | `pkg-config`, OpenSSL headers (`libssl-dev`) | Xcode + its Metal Toolchain for Metal (GPU) builds on Apple Silicon (see [macOS](#macos)) | optional: Vulkan SDK 1.4.x for `vulkan` |

Plan for about 10 GB of disk for a debug build plus a release build.

Always fetch the submodule (`git clone --recurse-submodules`, or `git submodule update --init
--recursive` in an existing clone). Without it, `build.rs` downloads the pinned llama.cpp source with
`curl`/`wget`, which is meant for `cargo install` from crates.io, not for development.

## Linux

Debian / Ubuntu:

```bash
sudo apt install build-essential cmake pkg-config git libclang-dev libssl-dev
# Only for the multimodal / audio / format-conversion features (`--features full`):
sudo apt install libasound2-dev libpulse-dev libflac-dev libvorbis-dev libopus-dev \
  libpng-dev libjpeg-dev libtiff-dev libwebp-dev \
  ffmpeg libavcodec-dev libavformat-dev libavutil-dev libswscale-dev
```

Fedora: `sudo dnf install gcc-c++ cmake pkgconf-pkg-config git clang-devel openssl-devel`.
Arch: `sudo pacman -S base-devel cmake clang git openssl`.

On Linux x86_64, a CPU-only build makes llama.cpp shared libraries with one CPU variant per
instruction set, chosen at run time (`libggml-cpu-*.so` next to the binary, like Ollama). Set
`MULLAMA_STATIC=1` for a single static binary instead; release builds do.

## macOS

Run `./scripts/setup-dev-macos.sh` (add `--yes` to answer every question with yes). It:

1. checks the Xcode Command Line Tools (`xcode-select --install` if missing);
2. checks Homebrew and installs `cmake` and `node`;
3. offers to download the Metal Toolchain on Apple Silicon;
4. checks rustup and the submodule;
5. runs `cargo build --features daemon`.

By hand:

```bash
xcode-select --install
brew install cmake node
xcodebuild -downloadComponent MetalToolchain   # Apple Silicon, for the Metal backend
git submodule update --init --recursive
cargo build --features daemon
```

**Metal.** On Apple Silicon, `build.rs` turns on the Metal backend when the Metal shader compiler
runs (`xcrun -sdk macosx metal --version`). It comes with Xcode (the app; the Command Line Tools
alone don't have it), and recent Xcode versions download it separately
(`xcodebuild -downloadComponent MetalToolchain`). Without it the build falls back to CPU-only and
prints a warning. `LLAMA_METAL=1` forces Metal on, which is what release builds do. Intel Macs build
CPU-only (with Accelerate for BLAS).

libclang comes with the Command Line Tools. If bindgen can't find it, `brew install llvm` and set
`LIBCLANG_PATH="$(brew --prefix llvm)/lib"`.

No `.cargo/config.toml` linker flags are needed (do not add `-undefined dynamic_lookup`).

## Windows

Run, in PowerShell (5.1 or 7):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1           # x64 or Arm64
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1 -Vulkan   # also the Vulkan SDK
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1 -DryRun   # only show what it would do
```

It uses `winget` to install what is missing: Rust (rustup), Git, CMake, LLVM, Node.js LTS and
Visual Studio 2022 Build Tools with the C++ workload (plus the ClangCL toolset on Arm64). It turns
on long paths, suggests a short `CARGO_TARGET_DIR`, fetches the submodule and runs
`cargo build --features daemon`. Enabling long paths in the registry needs an elevated
("Run as administrator") shell; the script says so when it isn't.

By hand:

```powershell
winget install --id Rustlang.Rustup -e
winget install --id Git.Git -e
winget install --id Kitware.CMake -e
winget install --id LLVM.LLVM -e
winget install --id OpenJS.NodeJS.LTS -e        # only for embedded-ui
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --override `
  "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
# Arm64 only: the ClangCL toolset
#   add Microsoft.VisualStudio.Component.VC.Llvm.Clang and
#   Microsoft.VisualStudio.Component.VC.Llvm.ClangToolset in the Visual Studio Installer

# Long paths (elevated shell), then a short target directory
New-ItemProperty -Path HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem -Name LongPathsEnabled -Value 1 -PropertyType DWORD -Force
git config --global core.longpaths true
[Environment]::SetEnvironmentVariable("CARGO_TARGET_DIR", "C:\t", "User")

git submodule update --init --recursive
cargo build --features daemon
```

You don't need a Developer Command Prompt: `build.rs` and the `cc`/`cmake` crates find Visual Studio
themselves. CMake uses the Visual Studio generator (Visual Studio 2022 → "Visual Studio 17 2022";
2026 → "Visual Studio 18 2026", which needs CMake 4.2+).

After building, run the Windows smoke test from the repository root:

```powershell
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-daemon-windows.ps1 -Binary "$target\debug\mullama.exe"
```

It starts a CPU daemon with a temporary data directory, private IPC name and loopback
port, checks status, `/health` and `/v1/models`, then verifies the process exits
after `daemon stop`. No model download is needed.

**Arm64.** ggml's CPU backend refuses MSVC's own compiler on Arm64 unless it is tuned to the build
machine's CPU, so `build.rs` builds llama.cpp with the Visual Studio **ClangCL** toolset there
(`-T ClangCL`). Install the two ClangCL components above. Set `CMAKE_GENERATOR_TOOLSET` to use another
toolset.

**Static C runtime.** Release binaries are built with `RUSTFLAGS="-C target-feature=+crt-static"`
so they run without the Visual C++ Redistributable. `build.rs` picks the matching C runtime for
llama.cpp (`/MT` with `+crt-static`, `/MD` without), so both work. Don't mix them in one target
directory without `cargo clean`.

## Cargo features

| Feature | What it adds | Notes |
|---|---|---|
| *(none)* | the Rust library | |
| `daemon` | the `mullama` CLI, daemon, OpenAI/Anthropic/Ollama-compatible server, TUI | what most people build |
| `embedded-ui` | the Web UI inside the binary | build it first: `cd ui && npm ci && npm run build` |
| `vulkan` | Vulkan GPU backend | same as `LLAMA_VULKAN=1`; needs the Vulkan SDK (or headers + `glslc`) |
| `cuda` | NVIDIA CUDA backend | same as `LLAMA_CUDA=1`; needs the CUDA toolkit (`nvcc`) |
| `rocm`, `sycl`, `rpc` | ROCm / SYCL / RPC backends | same as `LLAMA_HIPBLAS` / `LLAMA_SYCL` / `LLAMA_RPC` |
| `async`, `streaming`, `web`, `websockets`, `parallel` | library integrations | pure Rust |
| `multimodal`, `streaming-audio`, `format-conversion` | image/audio pipeline | Linux needs the audio/FFmpeg packages above; `format-conversion` needs the FFmpeg dev libraries (libavcodec, libavformat, libavutil, libswscale) on every OS, **FFmpeg 6.x to 9.x** (e.g. Ubuntu 24.04 or 26.04, or `brew install ffmpeg`); the version is detected at build time |
| `full` | everything above except the GPU backends | used by Linux CI |

There is no `metal` feature: Metal is chosen automatically on Apple Silicon or with `LLAMA_METAL=1`.

## Environment variables

Read by `build.rs` at build time. Unless noted, a variable is **on when set to any value**, including
`0`; unset it to turn it off.

| Variable | Effect |
|---|---|
| `LLAMA_METAL` | Metal backend (macOS). Default on Apple Silicon when the Metal compiler runs. |
| `LLAMA_CUDA` | CUDA backend. `LLAMA_CUDA_ARCHS` (default `60;61;70;75;80;86;89;90;90a`), `LLAMA_CUDA_FORCE_MMQ`, `LLAMA_CUDA_NO_PEER_COPY`, `LLAMA_CUDA_FA_ALL_QUANTS`, `LLAMA_CUDA_GRAPHS` tune it. |
| `CUDA_PATH` / `CUDA_ROOT` | CUDA toolkit location (Linux default `/usr/local/cuda`). |
| `LLAMA_VULKAN` | Vulkan backend. |
| `VULKAN_SDK` | Vulkan SDK location (set by the LunarG installer). On Windows Arm64 the SDK's `Lib-ARM64` is used too. |
| `LLAMA_HIPBLAS`, `ROCM_PATH` | ROCm backend (default `/opt/rocm`). |
| `LLAMA_SYCL`, `LLAMA_SYCL_TARGET`, `LLAMA_SYCL_F16` | SYCL backend (Intel GPUs). |
| `LLAMA_CLBLAST` | OpenCL backend. |
| `LLAMA_RPC` | RPC backend (distributed inference). |
| `LLAMA_BLAS`, `LLAMA_BLAS_VENDOR` | BLAS for CPU matrix multiply. `LLAMA_NO_ACCELERATE` turns Apple Accelerate off. |
| `LLAMA_PORTABLE` | Don't tune llama.cpp for this machine's CPU (`GGML_NATIVE=OFF`). Release builds set it. |
| `LLAMA_AVX`, `LLAMA_AVX2`, `LLAMA_FMA`, `LLAMA_F16C` | On by default; set to `0` to turn off. |
| `LLAMA_AVX512`, `LLAMA_AVX512_VNNI`, `LLAMA_AVX512_BF16`, `LLAMA_AVX_VNNI` | Off by default. |
| `MULLAMA_STATIC` | Static llama.cpp on Linux x86_64 (otherwise shared libraries with runtime CPU variants). Release builds set it. |
| `MULLAMA_LTO` | Link-time optimisation for llama.cpp (`GGML_LTO`). |
| `MULLAMA_OPENMP` | OpenMP threading in ggml. |
| `LLAMA_CPP_PATH` | Build against another llama.cpp checkout instead of the submodule. |
| `LIBCLANG_PATH` | Folder holding libclang (`libclang.so` / `libclang.dylib` / `libclang.dll`) when bindgen can't find it. |
| `CMAKE_GENERATOR` | CMake generator. Windows defaults to Visual Studio; `Ninja` also works (see below). |
| `CMAKE_GENERATOR_TOOLSET` | Visual Studio toolset; overrides the ClangCL default on Windows Arm64. |
| `CMAKE` | Path to `cmake` if it isn't on PATH. |
| `CARGO_TARGET_DIR` | Not specific to Mullama; on Windows a short one (`C:\t`) avoids path-length failures. |

## GPU backends

| Backend | How | Platforms |
|---|---|---|
| Metal | automatic on Apple Silicon, or `LLAMA_METAL=1` | macOS arm64 |
| Vulkan | `--features vulkan` | Linux, Windows (x64 and Arm64), macOS via MoltenVK |
| CUDA | `--features cuda` | Linux, Windows x64 |
| ROCm | `--features rocm` | Linux |
| SYCL | `--features sycl` | Linux, Windows |
| OpenCL | `LLAMA_CLBLAST=1` | Linux, Windows, macOS |

Release builds install Vulkan SDK 1.4.357.0 on Windows (`scripts/setup-dev-windows.ps1 -Vulkan`
installs the current SDK with winget), the LunarG `vulkan-sdk` package on Ubuntu x64, and
`glslc libvulkan-dev spirv-headers` on Ubuntu arm64.

## Tests

```bash
cargo test --lib --features daemon   # what CI runs on macOS and Windows; no model needed
cargo test --features full           # what CI runs on Linux; needs the Linux packages above
```

Tests that need a model read `MULLAMA_TEST_MODEL` (the path to a small GGUF file) and skip when it
isn't set. `scripts/fetch-test-model.sh` downloads SmolLM2-135M-Instruct (Q4_0, about 92 MB) to
`test-models/`, checks its sha256 and prints its path, so for the tests that start a real server:

```bash
export MULLAMA_TEST_MODEL="$(scripts/fetch-test-model.sh)"
cargo test --features daemon --test structured_output_server_tests
```

`cargo test --all-features` does not work: it turns on every GPU backend at once, each
needing its own toolkit.

## Troubleshooting

**Windows: `FTK1011`, `MSB8066`, "path too long", or a failing `vulkan-shaders-gen` step.**
CMake builds deep under `target\<profile>\build\mullama-<hash>\out\build\...`, past Windows'
260-character limit. Turn on long paths (registry `LongPathsEnabled=1` in an elevated shell, and
`git config --global core.longpaths true`), build with a short `CARGO_TARGET_DIR` such as `C:\t`, and
keep the clone near the drive root.

**Windows Arm64: "The build tools for ClangCL cannot be found" or ggml-cpu refusing MSVC.**
Install the Visual Studio components `Microsoft.VisualStudio.Component.VC.Llvm.Clang` and
`Microsoft.VisualStudio.Component.VC.Llvm.ClangToolset` (the setup script does this).

**Windows: "No CMAKE_C_COMPILER could be found" / unknown Visual Studio generator.**
Install the Visual Studio 2022 Build Tools with the C++ workload. With Visual Studio 2026, use
CMake 4.2 or newer.

**Ninja vs the Visual Studio generator (Windows).** The default is the Visual Studio generator; it
gets the target platform (`x64` / `ARM64`) and, on Arm64, the ClangCL toolset from `build.rs`. With
`CMAKE_GENERATOR=Ninja`, `ninja` must be on PATH; the compiler comes from the Visual Studio found by
the `cc` crate (or `CC` / `CXX`), and on Arm64 you set `CC=clang-cl` and `CXX=clang-cl` yourself.
After switching generators, run `cargo clean -p mullama`: CMake refuses to reuse a build directory
made by another generator.

**Static vs dynamic C runtime (Windows).** "mismatch detected for 'RuntimeLibrary'" or `LNK2038`
means objects were built with different C runtimes, usually after changing `RUSTFLAGS`. Run
`cargo clean` and build again with one setting.

**macOS: "cannot execute tool 'metal'" or the Metal build failing.** Install the Metal Toolchain:
`xcodebuild -downloadComponent MetalToolchain`. Or unset `LLAMA_METAL` to build CPU-only.

**"Unable to find libclang".** Linux: install `libclang-dev` (Debian/Ubuntu) or `clang-devel`
(Fedora). macOS: install the Command Line Tools, or `brew install llvm` and set
`LIBCLANG_PATH="$(brew --prefix llvm)/lib"`. Windows: `winget install LLVM.LLVM` (found
automatically in `C:\Program Files\LLVM`), or set `LIBCLANG_PATH` to the folder holding
`libclang.dll`.

**"llama.h not found" / empty `llama.cpp` directory.** Run `git submodule update --init --recursive`.

**A build fails after changing a `LLAMA_*` variable.** CMake caches its options in the build
directory. `build.rs` sets every backend option explicitly, so this is rare; `cargo clean -p mullama`
fixes it.
