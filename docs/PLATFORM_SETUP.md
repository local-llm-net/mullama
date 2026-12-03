# 🖥️ Platform-Specific Setup Guide

Platform notes for running and building Mullama on Windows, Linux and macOS.

> **Building from source?** [BUILDING.md](../BUILDING.md) is the reference for the toolchain on every
> OS: required tools and versions, the setup scripts (`scripts/setup-dev-macos.sh`,
> `scripts/setup-dev-windows.ps1`), build environment variables, features and troubleshooting. This
> page adds optional system libraries and runtime configuration.

## 📋 Table of Contents

- [System Requirements](#-system-requirements)
- [Windows Setup](#-windows-setup)
- [Linux Setup](#-linux-setup)
- [macOS Setup](#-macos-setup)
- [GPU Acceleration](#-gpu-acceleration)
- [Platform-Specific Optimizations](#-platform-specific-optimizations)
- [Troubleshooting](#-troubleshooting)

## 🔧 System Requirements

### Minimum Requirements
- **CPU**: x86_64 or arm64 (Apple Silicon, Windows on Arm, Linux arm64)
- **RAM**: 8 GB (16 GB recommended for full features)
- **Storage**: 10 GB free space for a build (models require additional space)
- **Build tools**: Rust, CMake, a C++ compiler, libclang and Git; versions per OS in
  [BUILDING.md](../BUILDING.md#requirements)

### Recommended Requirements
- **CPU**: Modern multi-core processor (8+ cores recommended)
- **RAM**: 32 GB (for large models and parallel processing)
- **GPU**: NVIDIA RTX series, AMD RX series, or Apple Silicon M-series
- **Storage**: SSD with 50+ GB free space
- **Network**: Stable internet for model downloads

---

## 🪟 Windows Setup

### Building on Windows

Run the setup script from the repository root in PowerShell (5.1 or 7). It installs, with `winget`,
whatever is missing: Rust, Git, CMake, LLVM, Node.js and Visual Studio 2022 Build Tools with the
C++ workload (plus the ClangCL toolset on Arm64), turns on long paths and builds the CLI:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\setup-dev-windows.ps1          # -Vulkan, -DryRun
```

No Chocolatey, Ninja or Developer Command Prompt is needed: the build finds Visual Studio itself and
uses its CMake generator. The manual steps, the static C runtime used by release builds, GPU
backends and fixes for long-path (FTK1011) and ClangCL errors are in
[BUILDING.md](../BUILDING.md#windows).

### Windows-Specific Configuration

#### Firewall Configuration
```powershell
# Allow Mullama through Windows Firewall (for WebSocket features)
New-NetFirewallRule -DisplayName "Mullama WebSocket" -Direction Inbound -Protocol TCP -LocalPort 8080 -Action Allow
New-NetFirewallRule -DisplayName "Mullama API" -Direction Inbound -Protocol TCP -LocalPort 3000 -Action Allow
```

---

## 🐧 Linux Setup

The packages needed to build are listed in [BUILDING.md](../BUILDING.md#linux). The lists below add
optional audio, image and media libraries for the `multimodal`, `streaming-audio` and
`format-conversion` features.

### Ubuntu/Debian Dependencies

#### System Dependencies
```bash
# Update package manager
sudo apt update && sudo apt upgrade -y

# Install essential build tools
sudo apt install -y \
    build-essential \
    cmake \
    pkg-config \
    git \
    curl \
    wget \
    unzip

# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source ~/.cargo/env
rustup default stable
```

#### Audio Dependencies
```bash
# ALSA development libraries
sudo apt install -y \
    libasound2-dev \
    alsa-utils \
    alsa-oss \
    alsa-tools

# PulseAudio support
sudo apt install -y \
    libpulse-dev \
    pulseaudio-utils

# JACK Audio Connection Kit (for professional audio)
sudo apt install -y \
    libjack-jackd2-dev \
    jackd2

# Additional audio processing libraries
sudo apt install -y \
    libsamplerate0-dev \
    libsndfile1-dev \
    libflac-dev \
    libvorbis-dev \
    libopus-dev \
    libmp3lame-dev
```

#### Graphics and Image Processing
```bash
# Image processing libraries
sudo apt install -y \
    libpng-dev \
    libjpeg-dev \
    libtiff-dev \
    libwebp-dev \
    libgif-dev

# FFmpeg for advanced media processing
sudo apt install -y \
    ffmpeg \
    libavcodec-dev \
    libavformat-dev \
    libavutil-dev \
    libswscale-dev \
    libswresample-dev

# Additional graphics libraries
sudo apt install -y \
    libsdl2-dev \
    libgtk-3-dev
```

#### System Libraries
```bash
# Threading and synchronization
sudo apt install -y \
    libnuma-dev \
    libssl-dev \
    libffi-dev

# Database and networking (for web features)
sudo apt install -y \
    libsqlite3-dev \
    libpq-dev \
    libmysqlclient-dev

# Development tools
sudo apt install -y \
    valgrind \
    gdb \
    strace \
    htop \
    perf-tools-unstable
```

### CentOS/RHEL/Fedora Dependencies

#### Package Installation
```bash
# For CentOS/RHEL (with EPEL)
sudo yum groupinstall -y "Development Tools"
sudo yum install -y epel-release
sudo yum install -y \
    cmake3 \
    pkg-config \
    git \
    curl \
    wget \
    alsa-lib-devel \
    pulseaudio-libs-devel \
    jack-audio-connection-kit-devel

# For Fedora
sudo dnf groupinstall -y "Development Tools" "Development Libraries"
sudo dnf install -y \
    cmake \
    pkg-config \
    git \
    curl \
    alsa-lib-devel \
    pulseaudio-libs-devel \
    jack-audio-connection-kit-devel \
    libsamplerate-devel \
    libsndfile-devel \
    flac-devel \
    libvorbis-devel \
    opus-devel \
    lame-devel \
    ffmpeg-devel
```

### Arch Linux Dependencies
```bash
# Install base development tools
sudo pacman -S base-devel cmake pkg-config git curl

# Install Rust
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# Audio dependencies
sudo pacman -S \
    alsa-lib \
    pulseaudio \
    jack2 \
    libsamplerate \
    libsndfile \
    flac \
    libvorbis \
    opus \
    lame \
    ffmpeg

# Image processing
sudo pacman -S \
    libpng \
    libjpeg-turbo \
    libtiff \
    libwebp \
    giflib

# Additional libraries
sudo pacman -S \
    openssl \
    sqlite \
    postgresql-libs
```

### Linux Build Configuration

#### Environment Setup
```bash
# Add to ~/.bashrc or ~/.zshrc
export RUSTFLAGS="-C target-cpu=native -C opt-level=3"
export CMAKE_BUILD_TYPE="Release"
export PKG_CONFIG_PATH="/usr/lib/pkgconfig:/usr/local/lib/pkgconfig"

# For development
export RUST_LOG="info"
export RUST_BACKTRACE="1"

# Reload environment
source ~/.bashrc
```

#### Audio System Configuration
```bash
# Configure ALSA
echo "pcm.!default pulse" | sudo tee -a /etc/asound.conf
echo "ctl.!default pulse" | sudo tee -a /etc/asound.conf

# Start audio services
sudo systemctl enable --now pulseaudio
sudo systemctl enable --now alsa-state

# Test audio
aplay /usr/share/sounds/alsa/Front_Left.wav
```

#### Build Mullama
```bash
# Clone and build
git clone --recurse-submodules https://github.com/local-llm-net/mullama.git
cd mullama

# Install additional Rust components
rustup component add clippy rustfmt

# Build with all features
cargo build --release --features full

# Run tests
cargo test --release --features full

# Install for system-wide use
cargo install --path . --features full
```

---

## 🍎 macOS Setup

### Building on macOS

```bash
./scripts/setup-dev-macos.sh        # add --yes to skip the questions
```

The script checks the Xcode Command Line Tools and Homebrew, installs `cmake` and `node`, offers
the Metal Toolchain on Apple Silicon, fetches the submodule and builds the CLI. By hand:

```bash
xcode-select --install
brew install cmake node
xcodebuild -downloadComponent MetalToolchain   # Apple Silicon with Xcode, for Metal
cargo build --features daemon
```

Metal is turned on automatically on Apple Silicon when the Metal compiler is installed
(`LLAMA_METAL=1` forces it). No Ninja, OpenSSL variables or `.cargo/config.toml` linker flags are
needed. See [BUILDING.md](../BUILDING.md#macos).

#### Optional libraries
```bash
# Only for the format-conversion feature
brew install ffmpeg pkg-config
```

---

## 🚀 GPU Acceleration

### NVIDIA CUDA (Windows/Linux)

#### Windows CUDA Setup
```powershell
# Install the CUDA Toolkit (12.x): https://developer.nvidia.com/cuda-downloads
# The installer sets CUDA_PATH and puts nvcc on PATH.
nvcc --version

# Build with CUDA (the `cuda` feature is the same as LLAMA_CUDA=1)
cargo build --release --features "daemon,cuda"
```

#### Linux CUDA Setup
```bash
# Install NVIDIA drivers
sudo apt install nvidia-driver-525

# Install CUDA Toolkit
wget https://developer.download.nvidia.com/compute/cuda/repos/ubuntu2204/x86_64/cuda-keyring_1.0-1_all.deb
sudo dpkg -i cuda-keyring_1.0-1_all.deb
sudo apt update
sudo apt install cuda-toolkit-12-0

# Install cuDNN
sudo apt install libcudnn8 libcudnn8-dev

# Set environment
export CUDA_PATH="/usr/local/cuda"
export LD_LIBRARY_PATH="$CUDA_PATH/lib64:$LD_LIBRARY_PATH"
export PATH="$CUDA_PATH/bin:$PATH"
export LLAMA_CUDA=1

# Build with CUDA
cargo build --release --features "full,cuda"
```

### AMD ROCm (Linux)

#### ROCm Installation
```bash
# Add ROCm repository (Ubuntu)
wget -q -O - https://repo.radeon.com/rocm/rocm.gpg.key | sudo apt-key add -
echo 'deb [arch=amd64] https://repo.radeon.com/rocm/apt/5.4/ ubuntu main' | sudo tee /etc/apt/sources.list.d/rocm.list

# Install ROCm
sudo apt update
sudo apt install rocm-dkms rocm-dev rocm-libs

# Add user to render group
sudo usermod -a -G render,video $USER

# Set environment
export ROCM_PATH="/opt/rocm"
export LD_LIBRARY_PATH="$ROCM_PATH/lib:$LD_LIBRARY_PATH"
export PATH="$ROCM_PATH/bin:$PATH"
export LLAMA_HIPBLAS=1

# Reboot and build
cargo build --release --features "full,rocm"
```

### Apple Metal (macOS)

#### Metal Configuration
```bash
# On Apple Silicon Metal is used automatically when the Metal Toolchain is
# installed (xcodebuild -downloadComponent MetalToolchain). To force it:
export LLAMA_METAL=1

# There is no `metal` cargo feature
cargo build --release --features daemon
```

### OpenCL (Cross-platform)

#### OpenCL Setup
```bash
# Linux - Install OpenCL
sudo apt install opencl-headers ocl-icd-opencl-dev clinfo

# macOS - Install OpenCL support
brew install clblast

# Windows - OpenCL usually included with GPU drivers

# Set environment
export LLAMA_CLBLAST=1

# Build with OpenCL (there is no `opencl` cargo feature; the variable selects it)
cargo build --release --features daemon
```

---

## ⚙️ Platform-Specific Optimizations

### Windows Optimizations

#### Performance Tuning
```powershell
# Windows-specific compiler optimizations
$env:RUSTFLAGS = "-C target-cpu=native -C opt-level=3 -C lto=fat -C embed-bitcode=yes"

# Enable Windows-specific features
$env:CARGO_FEATURES = "full,windows-optimization"

# Memory management
$env:MALLOC_CONF = "background_thread:true,metadata_thp:auto,dirty_decay_ms:30000,muzzy_decay_ms:30000"
```

#### Windows Service Configuration
```toml
# Add to Cargo.toml for Windows service support
[target.'cfg(windows)'.dependencies]
windows-service = "0.6"
winsw = "3.0"

[target.'cfg(windows)'.features]
windows-service = ["windows-service"]
```

### Linux Optimizations

#### Performance Tuning
```bash
# CPU governor for performance
echo performance | sudo tee /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor

# Huge pages
echo 'vm.nr_hugepages = 1024' | sudo tee -a /etc/sysctl.conf
sudo sysctl -p

# Process limits
echo '*               soft    nofile          65536' | sudo tee -a /etc/security/limits.conf
echo '*               hard    nofile          65536' | sudo tee -a /etc/security/limits.conf

# Compiler optimizations
export RUSTFLAGS="-C target-cpu=native -C opt-level=3 -C lto=fat"
export CFLAGS="-O3 -march=native -mtune=native"
export CXXFLAGS="-O3 -march=native -mtune=native"
```

#### Systemd Service
```ini
# /etc/systemd/system/mullama.service
[Unit]
Description=Mullama AI Service
After=network.target

[Service]
Type=simple
User=mullama
WorkingDirectory=/opt/mullama
ExecStart=/opt/mullama/bin/mullama-server
Restart=always
RestartSec=5
Environment=RUST_LOG=info
Environment=LLAMA_CUDA=1

[Install]
WantedBy=multi-user.target
```

### macOS Optimizations

#### Apple Silicon Optimization
```bash
# Apple Silicon specific optimizations
export RUSTFLAGS="-C target-cpu=apple-m1 -C opt-level=3 -C lto=fat"

# Memory management for Apple Silicon
export MALLOC_CONF="background_thread:true,metadata_thp:auto"

# Metal performance HUD off
export MTL_HUD_ENABLED=0
```

#### macOS Service (LaunchAgent)
```xml
<!-- ~/Library/LaunchAgents/com.mullama.service.plist -->
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.mullama.service</string>
    <key>ProgramArguments</key>
    <array>
        <string>/usr/local/bin/mullama-server</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>EnvironmentVariables</key>
    <dict>
        <key>LLAMA_METAL</key>
        <string>1</string>
        <key>RUST_LOG</key>
        <string>info</string>
    </dict>
</dict>
</plist>
```

---

## 🔧 Troubleshooting

### Common Issues and Solutions

#### Windows Issues

Build problems (compiler or CMake not found, FTK1011 / path too long, ClangCL on Arm64, Ninja vs
the Visual Studio generator, C runtime mismatches) are covered in
[BUILDING.md](../BUILDING.md#troubleshooting).

**Issue: Link errors with CUDA**
```powershell
# Solution: Check CUDA installation
nvcc --version
# Ensure CUDA_PATH points at the installed toolkit version
$env:CUDA_PATH = "C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.4"
```

#### Linux Issues

**Issue: Missing ALSA development headers**
```bash
# Solution: Install ALSA development packages
sudo apt install libasound2-dev alsa-utils

# Test ALSA
aplay -l
```

**Issue: Permission denied for audio devices**
```bash
# Solution: Add user to audio group
sudo usermod -a -G audio $USER
# Logout and login again

# Check audio permissions
ls -la /dev/snd/
```

**Issue: CMake version too old**
```bash
# Solution: Install newer CMake
wget -O - https://apt.kitware.com/keys/kitware-archive-latest.asc 2>/dev/null | gpg --dearmor - | sudo tee /etc/apt/trusted.gpg.d/kitware.gpg >/dev/null
sudo apt-add-repository 'deb https://apt.kitware.com/ubuntu/ focal main'
sudo apt update
sudo apt install cmake
```

#### macOS Issues

**Issue: Command line tools not found**
```bash
# Solution: Reinstall Xcode command line tools
sudo xcode-select --reset
xcode-select --install
```

**Issue: Homebrew packages not found**
```bash
# Solution: Update Homebrew and fix paths
brew update
brew doctor

# Fix PATH in shell profile
echo 'export PATH="/opt/homebrew/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

**Issue: Metal compilation errors ("cannot execute tool 'metal'")**
```bash
# Solution: install the Metal Toolchain (comes with Xcode)
xcodebuild -downloadComponent MetalToolchain
# or build CPU-only
unset LLAMA_METAL
```

### Performance Issues

#### Memory Usage Too High
```bash
# Solution: Reduce model size or context length
export LLAMA_N_CTX=2048  # Reduce context size
export LLAMA_N_BATCH=256 # Reduce batch size

# Use quantized models
# Download Q4_0 or Q4_1 quantized versions
```

#### Slow Compilation
```bash
# Solution: Use faster linker
export RUSTFLAGS="-C link-arg=-fuse-ld=lld"

# Increase parallel jobs
export CARGO_BUILD_JOBS=8

# Use incremental compilation for development
export CARGO_INCREMENTAL=1
```

#### Poor GPU Performance
```bash
# Check GPU usage
nvidia-smi  # NVIDIA
rocm-smi    # AMD
system_profiler SPDisplaysDataType  # macOS

# Ensure GPU acceleration is enabled
export LLAMA_CUDA=1      # NVIDIA
export LLAMA_HIPBLAS=1   # AMD
export LLAMA_METAL=1     # Apple
```

### Build Validation

#### Test Build Success
```bash
# Basic functionality test
cargo run --example simple --features async

# Audio functionality test
cargo run --example streaming_audio_demo --features streaming-audio

# GPU acceleration test
cargo run --example gpu_benchmark --features full

# Web features test
cargo run --example web_service --features web
```

#### Performance Benchmarks
```bash
# Run benchmarks
cargo bench --features full

# Memory usage test
valgrind --tool=massif cargo run --example memory_test --features full

# CPU profiling
perf record cargo run --example cpu_benchmark --features full
perf report
```

---

## 📦 Distribution Packages

### Windows Installer
```powershell
# Create Windows installer with dependencies
# Use NSIS or WiX Toolset
# Include Visual C++ Redistributables
# Include CUDA runtime (optional)
```

### Linux Packages
```bash
# Debian/Ubuntu package
cargo deb --features full

# RPM package (CentOS/RHEL/Fedora)
cargo rpm --features full

# Arch Linux package
makepkg -si
```

### macOS Bundle
```bash
# Create macOS application bundle
cargo bundle --features full

# Sign and notarize for distribution
codesign --sign "Developer ID Application" target/release/bundle/osx/Mullama.app
xcrun notarytool submit Mullama.app.zip --keychain-profile "notarytool-password"
```

This comprehensive platform setup guide ensures developers can successfully build and run Mullama with all features on any supported platform! 🚀