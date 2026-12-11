---
title: Platform Setup
description: Install platform-specific dependencies for Mullama on Linux, macOS, and Windows. Covers audio, image, and FFmpeg libraries required for multimodal and format conversion features.
---

# Platform Setup

Mullama builds native code via llama.cpp and supports optional audio, image, and video processing. This page covers the platform-specific dependencies you need to install.

!!! tip "The build toolchain"

    [BUILDING.md](https://github.com/local-llm-net/mullama/blob/main/BUILDING.md) in the repository is the reference for the tools a source build needs on each OS (Rust, CMake, a C++ compiler, libclang), their versions, the setup scripts for macOS (`scripts/setup-dev-macos.sh`) and Windows (`scripts/setup-dev-windows.ps1`), build environment variables and troubleshooting. This page adds the optional libraries per feature.

!!! info "Install Only What You Need"

    Not all dependencies are required. The sections below are organized by feature -- only install the packages for the features you plan to use. If you only need text generation, the essential build tools are sufficient.

---

## Linux

### Ubuntu / Debian

#### Essential Build Tools

Required for all builds:

```bash
sudo apt update
sudo apt install -y \
    build-essential \
    cmake \
    pkg-config \
    git \
    curl \
    wget
```

#### Audio Libraries

!!! note "Required for features: `multimodal`, `streaming-audio`"

```bash
sudo apt install -y \
    libasound2-dev \
    libpulse-dev \
    libflac-dev \
    libvorbis-dev \
    libopus-dev
```

#### Image Libraries

!!! note "Required for feature: `multimodal`"

```bash
sudo apt install -y \
    libpng-dev \
    libjpeg-dev \
    libtiff-dev \
    libwebp-dev
```

#### FFmpeg Libraries

!!! note "Required for feature: `format-conversion`"

```bash
sudo apt install -y \
    ffmpeg \
    libavcodec-dev \
    libavformat-dev \
    libavutil-dev \
    libswscale-dev \
    libswresample-dev
```

#### All Dependencies (One Command)

Install everything at once for the `full` feature set:

```bash
sudo apt update && sudo apt install -y \
    build-essential cmake pkg-config git curl wget \
    libasound2-dev libpulse-dev \
    libflac-dev libvorbis-dev libopus-dev \
    libpng-dev libjpeg-dev libtiff-dev libwebp-dev \
    ffmpeg libavcodec-dev libavformat-dev libavutil-dev \
    libswscale-dev libswresample-dev \
    libssl-dev
```

---

### Fedora / RHEL

#### Essential Build Tools

```bash
sudo dnf groupinstall -y "Development Tools" "Development Libraries"
sudo dnf install -y \
    cmake \
    pkg-config \
    git \
    curl \
    wget
```

#### Audio Libraries

```bash
sudo dnf install -y \
    alsa-lib-devel \
    pulseaudio-libs-devel \
    flac-devel \
    libvorbis-devel \
    opus-devel
```

#### Image Libraries

```bash
sudo dnf install -y \
    libpng-devel \
    libjpeg-turbo-devel \
    libtiff-devel \
    libwebp-devel
```

#### FFmpeg Libraries

```bash
# Enable RPM Fusion for FFmpeg packages
sudo dnf install -y \
    https://download1.rpmfusion.org/free/fedora/rpmfusion-free-release-$(rpm -E %fedora).noarch.rpm
sudo dnf install -y \
    ffmpeg-devel
```

#### All Dependencies (One Command)

```bash
sudo dnf install -y \
    cmake pkg-config git curl wget \
    alsa-lib-devel pulseaudio-libs-devel \
    flac-devel libvorbis-devel opus-devel \
    libpng-devel libjpeg-turbo-devel libtiff-devel libwebp-devel \
    ffmpeg-devel openssl-devel
```

---

### Arch Linux

#### Essential Build Tools

```bash
sudo pacman -S --needed \
    base-devel \
    cmake \
    pkgconf \
    git \
    curl \
    wget
```

#### Audio Libraries

```bash
sudo pacman -S --needed \
    alsa-lib \
    libpulse \
    flac \
    libvorbis \
    opus
```

#### Image Libraries

```bash
sudo pacman -S --needed \
    libpng \
    libjpeg-turbo \
    libtiff \
    libwebp
```

#### FFmpeg Libraries

```bash
sudo pacman -S --needed ffmpeg
```

#### All Dependencies (One Command)

```bash
sudo pacman -S --needed \
    base-devel cmake pkgconf git curl wget \
    alsa-lib libpulse flac libvorbis opus \
    libpng libjpeg-turbo libtiff libwebp \
    ffmpeg openssl
```

---

## macOS

### Xcode Command Line Tools

Required for all builds on macOS:

```bash
xcode-select --install
```

!!! info "Accept the License"

    If prompted, accept the Xcode license agreement:

    ```bash
    sudo xcodebuild -license accept
    ```

### Homebrew

Install the [Homebrew](https://brew.sh) package manager if you do not already have it:

```bash
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
```

Add Homebrew to your PATH (Apple Silicon):

```bash
echo 'eval "$(/opt/homebrew/bin/brew shellenv)"' >> ~/.zprofile
eval "$(/opt/homebrew/bin/brew shellenv)"
```

### Core Build Dependencies

```bash
brew install cmake
```

Or run `./scripts/setup-dev-macos.sh` from the repository: it checks the Command Line Tools and Homebrew, installs `cmake` and `node`, offers the Metal Toolchain and builds the CLI.

### Audio Libraries

!!! note "Required for features: `multimodal`, `streaming-audio`"

macOS includes Core Audio natively. Install additional codec libraries:

```bash
brew install \
    portaudio \
    libsndfile \
    flac \
    libvorbis \
    opus
```

### Image Libraries

!!! note "Required for feature: `multimodal`"

```bash
brew install \
    libpng \
    jpeg \
    libtiff \
    webp
```

### FFmpeg

!!! note "Required for feature: `format-conversion`"

```bash
brew install ffmpeg
```

### All Dependencies (One Command)

```bash
brew install \
    cmake pkg-config \
    portaudio libsndfile flac libvorbis opus \
    libpng jpeg libtiff webp \
    ffmpeg
```

!!! tip "Metal GPU Acceleration"

    On Apple Silicon (M1/M2/M3/M4), the build turns Metal on automatically when the Metal shader compiler is installed. It comes with Xcode: run `xcodebuild -downloadComponent MetalToolchain`. Without it the build is CPU-only. See [GPU Acceleration](gpu.md) for details.

---

## Windows

### Build Tools

From the repository root, in PowerShell (5.1 or 7):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1   # add -Vulkan for the Vulkan SDK, -DryRun to preview
```

It installs with `winget` whatever is missing -- Rust, Git, CMake, LLVM (libclang), Node.js LTS and Visual Studio 2022 Build Tools with the **Desktop development with C++** workload (plus the ClangCL toolset on Arm64) -- turns on long paths and builds the CLI. The manual commands are in [BUILDING.md](https://github.com/local-llm-net/mullama/blob/main/BUILDING.md#windows).

!!! info "No Chocolatey, Ninja or Developer prompt needed"

    The build finds Visual Studio itself and uses its CMake generator (CMake 3.29+; 4.2+ with Visual Studio 2026). If a build fails with `FTK1011` or a path-length error, turn on long paths and use a short target directory such as `C:\t` -- see [Troubleshooting](https://github.com/local-llm-net/mullama/blob/main/BUILDING.md#troubleshooting).

### Audio Dependencies

Windows audio APIs (WASAPI, DirectSound) are included in the Windows SDK. No additional audio packages are needed.

!!! info "Windows SDK"

    The Windows SDK is automatically installed with the Visual Studio C++ workload. It provides all audio interfaces needed by Mullama.

### Image Dependencies

Image processing libraries are bundled by the Rust `image` crate on Windows. No additional system packages are needed.

### FFmpeg (Optional)

!!! note "Required for feature: `format-conversion`"

The `format-conversion` feature links the FFmpeg libraries, so it needs FFmpeg's development files (headers and import libraries), not only `ffmpeg.exe`: install them with [vcpkg](https://vcpkg.io) (`vcpkg install ffmpeg`) or unpack a "shared" development build and set `FFMPEG_DIR` to it.

### CUDA Toolkit (Optional)

!!! note "Required for NVIDIA GPU acceleration"

    Download and install the [CUDA Toolkit](https://developer.nvidia.com/cuda-downloads) if you have an NVIDIA GPU. See [GPU Acceleration](gpu.md) for full instructions.

### Environment Variables

GPU backends are chosen at build time, for example:

```powershell
# For CUDA GPU acceleration (same as --features cuda)
$env:LLAMA_CUDA = "1"
```

All build variables are listed in [BUILDING.md](https://github.com/local-llm-net/mullama/blob/main/BUILDING.md#environment-variables).

---

## Required Submodules

Mullama includes llama.cpp as a git submodule. This is required for all source builds.

```bash
# If you cloned with --recurse-submodules, you are already set.
# Otherwise, initialize submodules:
git submodule update --init --recursive
```

!!! warning "Build Will Fail Without Submodules"

    If you see errors about missing `llama.cpp` source files, header files not found, or `ggml.h` not found, it means submodules are not initialized. Run the command above to fix this.

To update submodules to the latest upstream version:

```bash
git submodule update --remote --merge
```

---

## Dependency Summary Table

| Feature | Linux (apt) | macOS (brew) | Windows |
|---------|-------------|--------------|---------|
| Core (no features) | `build-essential cmake pkg-config libclang-dev` | Xcode Command Line Tools, `cmake` | VS Build Tools (C++), CMake, LLVM |
| `multimodal` (audio) | `libasound2-dev libpulse-dev libflac-dev libvorbis-dev libopus-dev` | `portaudio libsndfile flac libvorbis opus` | Windows SDK (included) |
| `multimodal` (image) | `libpng-dev libjpeg-dev libtiff-dev libwebp-dev` | `libpng jpeg libtiff webp` | None (bundled) |
| `streaming-audio` | Same as multimodal audio | Same as multimodal audio | Same as multimodal audio |
| `format-conversion` | `ffmpeg libavcodec-dev libavformat-dev libavutil-dev` | `ffmpeg` | FFmpeg dev libraries (vcpkg or `FFMPEG_DIR`) |
| `web`, `websockets` | `libssl-dev` | Included via macOS | Included via Schannel |
| GPU (CUDA) | CUDA Toolkit + nvidia-driver | N/A | CUDA Toolkit |
| GPU (Metal) | N/A | Automatic on Apple Silicon with the Metal Toolchain | N/A |
| GPU (ROCm) | ROCm packages | N/A | N/A |

---

## Install Rust

If you do not have Rust installed, use rustup:

=== "Linux / macOS"

    ```bash
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
    source ~/.cargo/env
    rustup default stable
    ```

=== "Windows"

    ```powershell
    winget install --id Rustlang.Rustup -e
    # open a new terminal, then:
    rustup default stable
    ```

    Or download from [rustup.rs](https://rustup.rs).

Verify the installation:

```bash
rustc --version   # Should be 1.89.0 or later
cargo --version
cmake --version   # 3.14 or later (Windows: 3.29 or later)
```

---

## Common Issues and Solutions

??? question "pkg-config cannot find a library"

    Ensure the development packages are installed (the `-dev` or `-devel` suffix packages, not just the runtime libraries). On macOS, verify that `PKG_CONFIG_PATH` includes Homebrew:

    ```bash
    export PKG_CONFIG_PATH="/opt/homebrew/lib/pkgconfig:$PKG_CONFIG_PATH"
    pkg-config --list-all | grep pulse  # Should show libpulse
    ```

??? question "CMake version too old (Linux)"

    Install a newer CMake from Kitware's repository:

    ```bash
    # Ubuntu/Debian
    wget -O - https://apt.kitware.com/keys/kitware-archive-latest.asc | \
        gpg --dearmor - | sudo tee /etc/apt/trusted.gpg.d/kitware.gpg >/dev/null
    sudo apt-add-repository 'deb https://apt.kitware.com/ubuntu/ jammy main'
    sudo apt update && sudo apt install -y cmake
    cmake --version
    ```

??? question "Permission denied for audio devices (Linux)"

    Add your user to the `audio` group:

    ```bash
    sudo usermod -a -G audio $USER
    ```

    Log out and back in for the change to take effect. Verify with:

    ```bash
    groups | grep audio
    ```

??? question "Homebrew packages not found (macOS)"

    Run `brew doctor` and ensure your shell profile exports the correct paths:

    ```bash
    eval "$(/opt/homebrew/bin/brew shellenv)"
    brew doctor
    ```

??? question "MSVC compiler not found (Windows)"

    Install Visual Studio 2022 Build Tools with the **Desktop development with C++** workload (`scripts\setup-dev-windows.ps1` does this). A Developer Command Prompt is not needed. More build errors (long paths, ClangCL, generators) are covered in [BUILDING.md](https://github.com/local-llm-net/mullama/blob/main/BUILDING.md#troubleshooting).

??? question "'alsa/asoundlib.h' not found"

    Install the ALSA development package:

    ```bash
    # Ubuntu/Debian
    sudo apt install -y libasound2-dev

    # Fedora
    sudo dnf install -y alsa-lib-devel

    # Arch
    sudo pacman -S alsa-lib
    ```

??? question "FFmpeg headers not found"

    Install the FFmpeg development packages (not just the `ffmpeg` binary):

    ```bash
    # Ubuntu/Debian
    sudo apt install -y libavcodec-dev libavformat-dev libavutil-dev

    # Fedora (requires RPM Fusion)
    sudo dnf install -y ffmpeg-devel

    # macOS
    brew install ffmpeg
    ```

??? question "OpenSSL not found (Linux)"

    Install the OpenSSL development package:

    ```bash
    # Ubuntu/Debian
    sudo apt install -y libssl-dev

    # Fedora/RHEL
    sudo dnf install -y openssl-devel
    ```

---

!!! success "Next Steps"

    - [GPU Acceleration](gpu.md) -- Configure CUDA, Metal, ROCm, or OpenCL
    - [Installation](installation.md) -- Feature flags and build options
    - [Your First Project](first-project.md) -- Build a chatbot from scratch
