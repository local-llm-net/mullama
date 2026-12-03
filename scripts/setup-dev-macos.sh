#!/usr/bin/env bash
# Set up a macOS machine to build Mullama from source, then build it.
#
#   ./scripts/setup-dev-macos.sh          # asks before installing anything
#   ./scripts/setup-dev-macos.sh --yes    # installs without asking
#
# Checks the Xcode Command Line Tools and Homebrew, installs cmake and node,
# offers the Metal Toolchain (Apple Silicon), fetches the llama.cpp submodule,
# checks rustup, and ends with `cargo build --features daemon`.
# Safe to run again: each step is skipped when already done.
# See BUILDING.md for what each step is for.

set -euo pipefail

ASSUME_YES=0
for arg in "$@"; do
    case "$arg" in
        -y | --yes) ASSUME_YES=1 ;;
        -h | --help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "Unknown option: $arg (try --help)" >&2
            exit 2
            ;;
    esac
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STEP=0

step() {
    STEP=$((STEP + 1))
    printf '\n==> [%d] %s\n' "$STEP" "$*"
}

info() { printf '    %s\n' "$*"; }

fail() {
    printf '\nerror: %s\n' "$*" >&2
    exit 1
}

# Ask a yes/no question; --yes (or no terminal) answers yes.
confirm() {
    if [ "$ASSUME_YES" -eq 1 ]; then
        info "$1 yes (--yes)"
        return 0
    fi
    if [ ! -t 0 ]; then
        info "$1 no (not interactive; use --yes)"
        return 1
    fi
    local reply
    read -r -p "    $1 [y/N] " reply
    [[ "$reply" =~ ^[Yy] ]]
}

[ "$(uname -s)" = "Darwin" ] || fail "this script is for macOS; see BUILDING.md for other systems."
ARCH="$(uname -m)"

step "Xcode Command Line Tools"
if xcode-select -p >/dev/null 2>&1 && xcrun --find clang >/dev/null 2>&1; then
    info "found at $(xcode-select -p)"
else
    info "not installed. Starting the installer (a dialog opens)."
    xcode-select --install || true
    fail "finish the Command Line Tools install, then run this script again."
fi

step "Homebrew"
if command -v brew >/dev/null 2>&1; then
    info "found: $(brew --version | head -n 1)"
else
    for candidate in /opt/homebrew/bin/brew /usr/local/bin/brew; do
        if [ -x "$candidate" ]; then
            eval "$("$candidate" shellenv)"
            break
        fi
    done
    command -v brew >/dev/null 2>&1 || fail "Homebrew is not installed. Install it from https://brew.sh, then run this script again."
    info "found: $(brew --version | head -n 1) (not on PATH in this shell; see 'brew shellenv')"
fi

step "CMake and Node.js (Homebrew)"
missing=()
command -v cmake >/dev/null 2>&1 || missing+=(cmake)
command -v node >/dev/null 2>&1 || missing+=(node)
if [ "${#missing[@]}" -eq 0 ]; then
    info "cmake $(cmake --version | head -n 1 | awk '{print $3}'), node $(node --version)"
elif confirm "Install ${missing[*]} with Homebrew?"; then
    brew install "${missing[@]}"
else
    fail "${missing[*]} needed: brew install ${missing[*]}"
fi

step "Metal Toolchain (GPU backend)"
if [ "$ARCH" != "arm64" ]; then
    info "Intel Mac: Metal isn't used; the build is CPU-only."
elif xcrun -sdk macosx metal --version >/dev/null 2>&1; then
    info "the Metal shader compiler runs; the build will use Metal."
else
    info "the Metal shader compiler isn't installed; without it the build is CPU-only."
    if ! xcodebuild -version >/dev/null 2>&1; then
        info "the Metal Toolchain comes with Xcode (the app, not only the Command Line Tools)."
        info "Install Xcode, then run 'xcodebuild -downloadComponent MetalToolchain'. Continuing CPU-only."
    elif confirm "Download the Metal Toolchain now (xcodebuild -downloadComponent MetalToolchain; a large download)?"; then
        if xcodebuild -downloadComponent MetalToolchain; then
            info "installed."
        else
            info "download failed; continuing CPU-only."
        fi
    else
        info "skipped; continuing CPU-only. Run 'xcodebuild -downloadComponent MetalToolchain' later."
    fi
fi

step "Rust (rustup)"
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
    # shellcheck source=/dev/null
    . "$HOME/.cargo/env"
fi
if command -v rustup >/dev/null 2>&1 && command -v cargo >/dev/null 2>&1; then
    info "$(rustc --version)"
elif command -v cargo >/dev/null 2>&1; then
    info "$(rustc --version) (not managed by rustup; that works, but rustup is recommended)"
elif confirm "Install Rust with rustup (https://rustup.rs)?"; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    # shellcheck source=/dev/null
    . "$HOME/.cargo/env"
    info "$(rustc --version)"
else
    fail "Rust is needed: https://rustup.rs"
fi

step "llama.cpp submodule"
cd "$REPO_ROOT"
if [ -f llama.cpp/include/llama.h ]; then
    info "present"
else
    git submodule update --init --recursive
    info "fetched"
fi

step "cargo build --features daemon"
cargo build --features daemon

printf '\nDone. The CLI is at %s/debug/mullama\n' "${CARGO_TARGET_DIR:-target}"
printf 'Unit tests: cargo test --lib --features daemon. More in BUILDING.md.\n'
