use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The llama.cpp source to use when the submodule isn't checked out (e.g.
/// `cargo install` from crates.io, or a clone without `--recurse-submodules`).
///
/// This MUST be the local-llm-net fork at the exact commit the `llama.cpp`
/// submodule pins (branch `mullama-parity`). Since 0.5.0 that branch is a
/// plain ggml-org release tag (b12916, which carries Inkling 2 Mini's
/// `inkling2_loop` architecture and the LFM2.5 tool-call parser); any
/// mullama-side patches go on top of it in the fork. Keep this commit in sync
/// with `.gitmodules` + the submodule when bumping llama.cpp. A pinned commit
/// SHA (not a branch) makes the build reproducible: a branch can move out
/// from under a published release.
const LLAMA_CPP_VERSION: &str = "e5cd6e34ba1070a3e39c49d2388d7f188ef4fe35";
const LLAMA_CPP_REPO: &str = "https://github.com/local-llm-net/llama.cpp";
/// Upstream release tag the pinned commit corresponds to (reported by
/// `mullama serve` as the native core baseline).
const LLAMA_CPP_TAG: &str = "b12916";

fn main() {
    // Tell cargo to invalidate the built crate whenever wrapper files change
    println!("cargo:rerun-if-changed=wrapper.h");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=shim/mullama_mtmd_shim.c");
    println!("cargo:rerun-if-changed=shim/mullama_chat_shim.cpp");
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA");
    println!("cargo:rerun-if-env-changed=LLAMA_METAL");
    println!("cargo:rerun-if-env-changed=LLAMA_HIPBLAS");
    println!("cargo:rerun-if-env-changed=LLAMA_CLBLAST");
    println!("cargo:rerun-if-env-changed=LLAMA_CPP_PATH");
    println!("cargo:rerun-if-env-changed=LLAMA_VULKAN");
    println!("cargo:rerun-if-env-changed=LLAMA_SYCL");
    println!("cargo:rerun-if-env-changed=LLAMA_RPC");
    println!("cargo:rerun-if-env-changed=LLAMA_PORTABLE");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX2");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX512");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX512_VNNI");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX512_BF16");
    println!("cargo:rerun-if-env-changed=LLAMA_AVX_VNNI");
    println!("cargo:rerun-if-env-changed=LLAMA_FMA");
    println!("cargo:rerun-if-env-changed=LLAMA_F16C");
    println!("cargo:rerun-if-env-changed=MULLAMA_STATIC");
    println!("cargo:rerun-if-env-changed=MULLAMA_LTO");
    println!("cargo:rerun-if-env-changed=MULLAMA_OPENMP");
    // The upstream llama.cpp release the bundled submodule tracks.
    println!(
        "cargo:rustc-env=MULLAMA_LLAMA_BASELINE=llama.cpp-{}",
        LLAMA_CPP_TAG
    );
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA_ARCHS");
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA_FORCE_MMQ");
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA_NO_PEER_COPY");
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA_FA_ALL_QUANTS");
    println!("cargo:rerun-if-env-changed=LLAMA_CUDA_GRAPHS");
    println!("cargo:rerun-if-env-changed=LLAMA_BLAS");
    println!("cargo:rerun-if-env-changed=LLAMA_BLAS_VENDOR");
    println!("cargo:rerun-if-env-changed=LLAMA_NO_ACCELERATE");
    println!("cargo:rerun-if-env-changed=VULKAN_SDK");
    println!("cargo:rerun-if-env-changed=CMAKE_GENERATOR");
    println!("cargo:rerun-if-env-changed=CMAKE_GENERATOR_TOOLSET");

    // FFmpeg API differences for the `format-conversion` code. ffmpeg-sys-next
    // (`links = "ffmpeg"`) passes the version it detected to the build scripts
    // of direct dependents as DEP_FFMPEG_FFMPEG_<X>_<Y>=true.
    println!("cargo:rustc-check-cfg=cfg(mullama_ffmpeg_8_0)");
    if env::var("DEP_FFMPEG_FFMPEG_8_0").as_deref() == Ok("true") {
        // FFmpeg 8 turned the SWS_* scaler flag defines into `enum SwsFlags`.
        println!("cargo:rustc-cfg=mullama_ffmpeg_8_0");
    }

    // Track UI assets for embedded-ui feature
    // This ensures Cargo rebuilds when UI files change
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let ui_dist_path = Path::new(&manifest_dir).join("ui").join("dist");
    if ui_dist_path.exists() {
        // Track the dist directory itself
        println!("cargo:rerun-if-changed={}", ui_dist_path.display());
        // Track all files in dist recursively
        track_ui_files(&ui_dist_path);
    }

    // The `cuda` / `vulkan` / `rocm` / `sycl` / `rpc` cargo features select
    // the same llama.cpp backends as the LLAMA_* environment variables.
    for (feature, var) in [
        ("CARGO_FEATURE_CUDA", "LLAMA_CUDA"),
        ("CARGO_FEATURE_VULKAN", "LLAMA_VULKAN"),
        ("CARGO_FEATURE_ROCM", "LLAMA_HIPBLAS"),
        ("CARGO_FEATURE_SYCL", "LLAMA_SYCL"),
        ("CARGO_FEATURE_RPC", "LLAMA_RPC"),
    ] {
        if env::var_os(feature).is_some() && env::var_os(var).is_none() {
            env::set_var(var, "1");
        }
    }

    // Set up platform-specific configurations
    setup_platform_specific();

    // Print dependency errors if needed
    print_dependency_errors();

    // Determine the path to llama.cpp
    let llama_cpp_path = get_llama_cpp_path();

    // Check if the llama.cpp directory has the required files
    if !llama_cpp_path.join("include").join("llama.h").exists() {
        panic!(
            "llama.h not found in llama.cpp include directory at {:?}. \
             The llama.cpp source may be incomplete or corrupted.",
            llama_cpp_path
        );
    }

    // Build the C++ library using CMake
    let dst = build_llama_cpp(&llama_cpp_path);

    // `links = "mullama"` metadata for dependents' build scripts
    // (DEP_MULLAMA_INCLUDE, DEP_MULLAMA_LIB_DIR, DEP_MULLAMA_SHARED). Native
    // code that uses ggml (whisper.cpp, stable-diffusion.cpp, ...) must be
    // compiled against these headers and resolve its ggml_* symbols from
    // this build: linking a second, statically built ggml into the same
    // process makes the two copies interpose each other's symbols and crash.
    println!("cargo:include={}", dst.join("include").display());
    println!("cargo:lib_dir={}", dst.join("lib").display());
    println!("cargo:shared={}", if shared_llama() { 1 } else { 0 });

    // C wrappers for helpers with by-value struct ABIs and for the C++
    // chat-template / tool-call code in llama.cpp's common library (shim/).
    build_shim(&llama_cpp_path, &dst);

    // Generate bindings
    generate_bindings(&llama_cpp_path, &dst);
}

/// Recursively track all files in a directory for Cargo's rebuild detection
fn track_ui_files(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            println!("cargo:rerun-if-changed={}", path.display());
            if path.is_dir() {
                track_ui_files(&path);
            }
        }
    }
}

/// Get the path to llama.cpp, downloading it if necessary
fn get_llama_cpp_path() -> PathBuf {
    // First, check for user-specified path via environment variable
    if let Ok(path) = env::var("LLAMA_CPP_PATH") {
        let path = PathBuf::from(path);
        if path.exists() && path.join("include").join("llama.h").exists() {
            println!(
                "cargo:warning=Using llama.cpp from LLAMA_CPP_PATH: {:?}",
                path
            );
            return path;
        }
        panic!(
            "LLAMA_CPP_PATH is set to {:?} but it doesn't contain valid llama.cpp sources",
            path
        );
    }

    // Check for submodule in the manifest directory
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let submodule_path = manifest_dir.join("llama.cpp");

    if submodule_path.exists() && submodule_path.join("include").join("llama.h").exists() {
        return submodule_path;
    }

    // If submodule exists but is empty (common after git clone without --recurse-submodules)
    if submodule_path.exists() {
        println!("cargo:warning=llama.cpp submodule exists but appears empty, attempting to initialize...");
        let status = Command::new("git")
            .args(["submodule", "update", "--init", "--recursive"])
            .current_dir(&manifest_dir)
            .status();

        if status.is_ok() && submodule_path.join("include").join("llama.h").exists() {
            return submodule_path;
        }
    }

    // Download llama.cpp to OUT_DIR for crates.io builds
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let download_path = out_dir.join("llama.cpp");

    if download_path.exists() && download_path.join("include").join("llama.h").exists() {
        return download_path;
    }

    println!(
        "cargo:warning=Downloading llama.cpp {} from GitHub...",
        LLAMA_CPP_VERSION
    );
    download_llama_cpp(&download_path);

    if !download_path.join("include").join("llama.h").exists() {
        panic!(
            "Failed to download llama.cpp. Please either:\n\
             1. Clone with submodules: git clone --recurse-submodules {}\n\
             2. Initialize submodule: git submodule update --init --recursive\n\
             3. Set LLAMA_CPP_PATH environment variable to a llama.cpp checkout",
            env::var("CARGO_PKG_REPOSITORY").unwrap_or_default()
        );
    }

    download_path
}

/// Download llama.cpp from GitHub
fn download_llama_cpp(target_path: &PathBuf) {
    // Clean up any partial download
    if target_path.exists() {
        fs::remove_dir_all(target_path).ok();
    }

    // GitHub serves both commit SHAs and tags/branches under `/archive/<ref>.tar.gz`
    // (the `refs/tags/` form is only needed to disambiguate tags from branches of
    // the same name). A 40-char SHA is unambiguous, so the short form is correct.
    let archive_url = format!("{}/archive/{}.tar.gz", LLAMA_CPP_REPO, LLAMA_CPP_VERSION);

    let archive_path = target_path.parent().unwrap().join("llama-cpp.tar.gz");

    // Try curl first, then wget
    let download_result = Command::new("curl")
        .args(["-L", "-o"])
        .arg(&archive_path)
        .arg(&archive_url)
        .status()
        .or_else(|_| {
            Command::new("wget")
                .args(["-O"])
                .arg(&archive_path)
                .arg(&archive_url)
                .status()
        });

    if download_result.is_err() || !archive_path.exists() {
        panic!(
            "Failed to download llama.cpp. Please install curl or wget, or manually download from {}",
            archive_url
        );
    }

    // Extract the archive
    fs::create_dir_all(target_path).expect("Failed to create target directory");

    let extract_result = Command::new("tar")
        .args(["xzf"])
        .arg(&archive_path)
        .args(["--strip-components=1", "-C"])
        .arg(target_path)
        .status();

    // Clean up archive
    fs::remove_file(&archive_path).ok();

    if extract_result.is_err() {
        panic!("Failed to extract llama.cpp archive. Please ensure tar is installed.");
    }

    println!(
        "cargo:warning=Successfully downloaded llama.cpp {}",
        LLAMA_CPP_VERSION
    );
}

fn setup_platform_specific() {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap();

    match target_os.as_str() {
        "windows" => setup_windows(),
        "macos" => setup_macos(&target_arch),
        "linux" => setup_linux(),
        _ => println!("cargo:warning=Unsupported target OS: {}", target_os),
    }
}

fn setup_windows() {
    println!("cargo:rustc-cfg=target_platform=\"windows\"");

    // Link Windows-specific libraries
    println!("cargo:rustc-link-lib=ole32");
    println!("cargo:rustc-link-lib=oleaut32");
    println!("cargo:rustc-link-lib=winmm");
    println!("cargo:rustc-link-lib=dsound");
    println!("cargo:rustc-link-lib=dxguid");
    println!("cargo:rustc-link-lib=user32");
    println!("cargo:rustc-link-lib=kernel32");

    // A Developer Command Prompt sets VCINSTALLDIR; pick the library
    // directory for the target architecture, not always x64.
    if let Ok(vs_path) = env::var("VCINSTALLDIR") {
        let arch_dir = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
            Ok("aarch64") => "arm64",
            Ok("x86") => "x86",
            _ => "x64",
        };
        let lib_dir = Path::new(&vs_path).join("lib").join(arch_dir);
        if lib_dir.exists() {
            println!("cargo:rustc-link-search=native={}", lib_dir.display());
        }
    }
}

fn setup_macos(target_arch: &str) {
    println!("cargo:rustc-cfg=target_platform=\"macos\"");

    // Link macOS frameworks
    println!("cargo:rustc-link-lib=framework=CoreAudio");
    println!("cargo:rustc-link-lib=framework=AudioToolbox");
    println!("cargo:rustc-link-lib=framework=AudioUnit");
    println!("cargo:rustc-link-lib=framework=CoreFoundation");
    println!("cargo:rustc-link-lib=framework=CoreServices");
    println!("cargo:rustc-link-lib=framework=Accelerate");

    // Apple Silicon specific optimizations
    if target_arch == "aarch64" {
        println!("cargo:rustc-cfg=target_arch_apple_silicon");
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=MetalKit");
        println!("cargo:rustc-link-lib=framework=Foundation");

        // Enable Metal by default on Apple Silicon — but only when the Metal
        // shader compiler is actually usable. Building the ggml-metal backend
        // needs the Metal Toolchain (`xcrun -sdk macosx metal`); on machines
        // where it isn't installed the kernels fail to compile and the whole
        // build breaks. Detect it and fall back to a CPU-only build otherwise.
        if env::var("LLAMA_METAL").is_err() {
            if metal_toolchain_available() {
                env::set_var("LLAMA_METAL", "1");
            } else {
                println!(
                    "cargo:warning=Metal Toolchain not found; building llama.cpp CPU-only. \
                     Install it with `xcodebuild -downloadComponent MetalToolchain` and rebuild \
                     (or set LLAMA_METAL=1 to force)."
                );
            }
        }
    }
}

/// Returns true if the Metal shader compiler can actually run. `xcrun --find`
/// is not enough — the stub may exist while the toolchain component is not
/// installed — so we invoke the compiler and check it succeeds.
fn metal_toolchain_available() -> bool {
    std::process::Command::new("xcrun")
        .args(["-sdk", "macosx", "metal", "--version"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn setup_linux() {
    println!("cargo:rustc-cfg=target_platform=\"linux\"");

    // Check for audio libraries using pkg-config
    check_audio_libraries();

    // Check for NUMA support
    if pkg_config::probe_library("numa").is_ok() {
        println!("cargo:rustc-cfg=feature=\"numa\"");
        println!("cargo:rustc-link-lib=numa");
    }

    // Standard Linux libraries
    println!("cargo:rustc-link-lib=pthread");
    println!("cargo:rustc-link-lib=dl");
    println!("cargo:rustc-link-lib=m");
}

fn check_audio_libraries() {
    // Check for ALSA
    if pkg_config::probe_library("alsa").is_ok() {
        println!("cargo:rustc-cfg=feature=\"alsa\"");
        println!("cargo:rustc-link-lib=asound");
    } else {
        println!("cargo:warning=ALSA development libraries not found. Install libasound2-dev");
    }

    // Check for PulseAudio
    if pkg_config::probe_library("libpulse").is_ok() {
        println!("cargo:rustc-cfg=feature=\"pulseaudio\"");
        println!("cargo:rustc-link-lib=pulse");
    } else {
        println!("cargo:warning=PulseAudio development libraries not found. Install libpulse-dev");
    }

    // Check for JACK
    if pkg_config::probe_library("jack").is_ok() {
        println!("cargo:rustc-cfg=feature=\"jack\"");
        println!("cargo:rustc-link-lib=jack");
    }

    // Check for additional audio libraries
    for lib in &["flac", "vorbis", "vorbisenc", "opus"] {
        if pkg_config::probe_library(lib).is_ok() {
            println!("cargo:rustc-cfg=feature=\"{}\"", lib);
        }
    }
}

fn build_llama_cpp(llama_cpp_path: &PathBuf) -> PathBuf {
    let mut cmake_config = cmake::Config::new(llama_cpp_path);

    // Set build type
    if env::var("PROFILE").unwrap() == "release" {
        cmake_config.define("CMAKE_BUILD_TYPE", "Release");
    } else {
        cmake_config.define("CMAKE_BUILD_TYPE", "Debug");
    }

    // Platform-specific CMake configurations (by target, not host)
    if target_os() == "windows" {
        // A platform and a toolset only mean something to the Visual Studio
        // generators (the default on Windows); CMake rejects both with Ninja
        // or NMake (`CMAKE_GENERATOR=Ninja`), where the compiler comes from
        // CC/CXX or the environment instead.
        if visual_studio_generator() {
            let platform = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
                Ok("aarch64") => "ARM64",
                _ => "x64",
            };
            cmake_config.define("CMAKE_GENERATOR_PLATFORM", platform);
            // ggml-cpu refuses MSVC proper on ARM64 unless GGML_NATIVE=ON (a
            // build tied to the build machine's CPU): build llama.cpp with the
            // Visual Studio ClangCL toolset there, which takes portable flags.
            if platform == "ARM64" && env::var_os("CMAKE_GENERATOR_TOOLSET").is_none() {
                cmake_config.generator_toolset("ClangCL");
            }
        }
        // Match the C runtime Rust links: `-C target-feature=+crt-static`
        // gives a self-contained .exe that runs without the VC++ redistributable.
        cmake_config.define(
            "CMAKE_MSVC_RUNTIME_LIBRARY",
            if crt_static() {
                "MultiThreaded"
            } else {
                "MultiThreadedDLL"
            },
        );
        cmake_config.define("CMAKE_POLICY_DEFAULT_CMP0091", "NEW");
        // cmake-rs replaces CMake's default C++ flags, which carry /EHsc.
        // MSVC only warns about try/throw without it, but clang-cl (the
        // ARM64 toolset above) refuses them, and llama.cpp's vendored
        // cpp-httplib uses exceptions.
        cmake_config.cxxflag("/EHsc");
    } else {
        // The static llama.cpp/ggml libraries also go into mullama-ffi's
        // shared library, which needs position-independent objects (nvcc's
        // CUDA objects included).
        cmake_config.define("CMAKE_POSITION_INDEPENDENT_CODE", "ON");
        // GNUInstallDirs picks lib64 on RHEL-family systems (the manylinux
        // containers); the link paths below expect lib.
        cmake_config.define("CMAKE_INSTALL_LIBDIR", "lib");
    }

    // GPU acceleration configurations (using new GGML_* naming)
    if env::var("LLAMA_CUDA").is_ok() {
        println!("cargo:rustc-cfg=feature=\"cuda\"");
        cmake_config.define("GGML_CUDA", "ON");
        // NCCL (multi-GPU collectives) is picked up when the build machine
        // has it (e.g. NVIDIA's devel images), but mullama doesn't link it:
        // keep builds the same everywhere.
        cmake_config.define("GGML_CUDA_NCCL", "OFF");
        let cuda_archs = env::var("LLAMA_CUDA_ARCHS")
            .unwrap_or_else(|_| "60;61;70;75;80;86;89;90;90a".to_string());
        cmake_config.define("CMAKE_CUDA_ARCHITECTURES", &cuda_archs);

        // Additional CUDA options
        if env::var("LLAMA_CUDA_FORCE_MMQ").is_ok() {
            cmake_config.define("GGML_CUDA_FORCE_MMQ", "ON");
        }
        if env::var("LLAMA_CUDA_NO_PEER_COPY").is_ok() {
            cmake_config.define("GGML_CUDA_NO_PEER_COPY", "ON");
        }
        if env::var("LLAMA_CUDA_FA_ALL_QUANTS").is_ok() {
            cmake_config.define("GGML_CUDA_FA_ALL_QUANTS", "ON");
        }
        if env::var("LLAMA_CUDA_GRAPHS").is_ok() {
            cmake_config.define("GGML_CUDA_GRAPHS", "ON");
        }
        configure_cuda_linking();
    } else {
        cmake_config.define("GGML_CUDA", "OFF");
    }

    if env::var("LLAMA_METAL").is_ok() {
        println!("cargo:rustc-cfg=feature=\"metal\"");
        cmake_config.define("GGML_METAL", "ON");
    } else {
        cmake_config.define("GGML_METAL", "OFF");
    }

    if env::var("LLAMA_HIPBLAS").is_ok() {
        println!("cargo:rustc-cfg=feature=\"rocm\"");
        cmake_config.define("GGML_HIP", "ON");
        configure_rocm_linking();
    } else {
        cmake_config.define("GGML_HIP", "OFF");
    }

    if env::var("LLAMA_CLBLAST").is_ok() {
        println!("cargo:rustc-cfg=feature=\"opencl\"");
        cmake_config.define("GGML_OPENCL", "ON");
        configure_opencl_linking();
    } else {
        cmake_config.define("GGML_OPENCL", "OFF");
    }

    // Vulkan backend
    if env::var("LLAMA_VULKAN").is_ok() {
        println!("cargo:rustc-cfg=feature=\"vulkan\"");
        cmake_config.define("GGML_VULKAN", "ON");
        configure_vulkan_linking();
    } else {
        cmake_config.define("GGML_VULKAN", "OFF");
    }

    // SYCL backend (Intel Arc GPUs)
    if env::var("LLAMA_SYCL").is_ok() {
        println!("cargo:rustc-cfg=feature=\"sycl\"");
        cmake_config.define("GGML_SYCL", "ON");
        if let Ok(target) = env::var("LLAMA_SYCL_TARGET") {
            cmake_config.define("GGML_SYCL_TARGET", &target);
        }
        if env::var("LLAMA_SYCL_F16").is_ok() {
            cmake_config.define("GGML_SYCL_F16", "ON");
        }
    } else {
        cmake_config.define("GGML_SYCL", "OFF");
    }

    // RPC backend (distributed inference)
    if env::var("LLAMA_RPC").is_ok() {
        println!("cargo:rustc-cfg=feature=\"rpc\"");
        cmake_config.define("GGML_RPC", "ON");
    } else {
        cmake_config.define("GGML_RPC", "OFF");
    }

    // BLAS configuration
    if env::var("LLAMA_BLAS").is_ok() {
        cmake_config.define("GGML_BLAS", "ON");
        if let Ok(vendor) = env::var("LLAMA_BLAS_VENDOR") {
            cmake_config.define("GGML_BLAS_VENDOR", &vendor);
        }
    }

    // Disable Apple Accelerate if requested
    if env::var("LLAMA_NO_ACCELERATE").is_ok() {
        cmake_config.define("GGML_ACCELERATE", "OFF");
    }

    let shared = shared_llama();

    // Ollama uses runtime-dispatched x86 CPU variants. Native is incompatible
    // with GGML_BACKEND_DL; each shared variant supplies its own ISA flags.
    cmake_config.define(
        "GGML_NATIVE",
        if shared || env::var("LLAMA_PORTABLE").is_ok() {
            "OFF"
        } else {
            "ON"
        },
    );
    cmake_config.define(
        "GGML_LTO",
        if env::var("MULLAMA_LTO").is_ok() {
            "ON"
        } else {
            "OFF"
        },
    );
    let openmp = env::var("MULLAMA_OPENMP").is_ok();
    cmake_config.define("GGML_OPENMP", if openmp { "ON" } else { "OFF" });

    // AVX/FMA/F16C: ON by default, disable with =0
    let avx = env::var("LLAMA_AVX").map(|v| v != "0").unwrap_or(true);
    cmake_config.define("GGML_AVX", if avx { "ON" } else { "OFF" });

    let avx2 = env::var("LLAMA_AVX2").map(|v| v != "0").unwrap_or(true);
    cmake_config.define("GGML_AVX2", if avx2 { "ON" } else { "OFF" });

    let fma = env::var("LLAMA_FMA").map(|v| v != "0").unwrap_or(true);
    cmake_config.define("GGML_FMA", if fma { "ON" } else { "OFF" });

    let f16c = env::var("LLAMA_F16C").map(|v| v != "0").unwrap_or(true);
    cmake_config.define("GGML_F16C", if f16c { "ON" } else { "OFF" });

    // AVX-512 variants: OFF by default, enable with =1
    if env::var("LLAMA_AVX512").is_ok() {
        cmake_config.define("GGML_AVX512", "ON");
    }
    if env::var("LLAMA_AVX512_VNNI").is_ok() {
        cmake_config.define("GGML_AVX512_VNNI", "ON");
    }
    if env::var("LLAMA_AVX512_BF16").is_ok() {
        cmake_config.define("GGML_AVX512_BF16", "ON");
    }
    if env::var("LLAMA_AVX_VNNI").is_ok() {
        cmake_config.define("GGML_AVX_VNNI", "ON");
    }

    // Build configuration
    cmake_config.define("LLAMA_BUILD_TESTS", "OFF");
    cmake_config.define("LLAMA_BUILD_EXAMPLES", "OFF");
    cmake_config.define("LLAMA_CURL", "OFF");
    cmake_config.define("BUILD_SHARED_LIBS", if shared { "ON" } else { "OFF" });
    cmake_config.define("GGML_STATIC", if shared { "OFF" } else { "ON" });
    if shared {
        cmake_config.define("GGML_BACKEND_DL", "ON");
        cmake_config.define("GGML_BACKEND_SHARED", "ON");
        cmake_config.define("GGML_CPU_ALL_VARIANTS", "ON");
        cmake_config.define("GGML_SCHED_MAX_COPIES", "4");
        // Installed libraries find each other next to themselves
        // (RUNPATH $ORIGIN): libllama -> libggml, and the dlopen'ed
        // libggml-cpu-<isa>.so variants -> libggml-base. Without it the
        // copies in target/<profile>/ only resolve through the executable's
        // rpath, and AppImage tooling (linuxdeploy) refuses to bundle them.
        cmake_config.define("CMAKE_INSTALL_RPATH", "$ORIGIN");
        cmake_config.define("CMAKE_INSTALL_RPATH_USE_LINK_PATH", "OFF");
        // ggml_backend_load_all() only looks for the CPU variants next to the
        // executable and in the working directory. Test and example binaries
        // don't live next to the copies in target/<profile>/, so without this
        // they get no CPU backend at all (and every llama_supports_* call
        // rescans both directories). Also search the install dir; binaries
        // run from elsewhere fall back to the default search paths.
        let backend_dir =
            PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by Cargo")).join("bin");
        cmake_config.define("GGML_BACKEND_DIR", &backend_dir);
    } else {
        // Explicitly OFF so a CMake cache left by a shared build (same
        // OUT_DIR, different env) doesn't keep them on.
        cmake_config.define("GGML_BACKEND_DL", "OFF");
        cmake_config.define("GGML_BACKEND_SHARED", "OFF");
        cmake_config.define("GGML_CPU_ALL_VARIANTS", "OFF");
        cmake_config.define("GGML_BACKEND_DIR", "");
    }

    // The common library (chat templates / tool-call parsing, see
    // shim/mullama_chat_shim.cpp) and the mtmd (multimodal) library; none of
    // the llama.cpp tools, server or app binaries.
    cmake_config.define("LLAMA_BUILD_COMMON", "ON");
    cmake_config.define("LLAMA_BUILD_TOOLS", "OFF");
    cmake_config.define("LLAMA_BUILD_MTMD", "ON");
    cmake_config.define("LLAMA_BUILD_SERVER", "OFF");
    cmake_config.define("LLAMA_BUILD_APP", "OFF");
    cmake_config.define("LLAMA_BUILD_UI", "OFF");
    cmake_config.define("LLAMA_TOOLS_INSTALL", "OFF");
    cmake_config.define("LLAMA_OPENSSL", "OFF");

    // cmake-rs panics with only "command did not execute successfully" when
    // configuring or building llama.cpp fails: add what usually causes that
    // on this platform before passing the panic on.
    let dst = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmake_config.build()))
    {
        Ok(dst) => dst,
        Err(panic) => {
            print_cmake_failure_hints();
            std::panic::resume_unwind(panic);
        }
    };

    // Link the built library
    println!("cargo:rustc-link-search=native={}/lib", dst.display());

    // Platform-specific library linking
    // The ggml libraries have circular dependencies, so we use +whole-archive
    // to include all symbols (Rust 1.61+ feature)
    if shared {
        link_shared_llama(&dst);
    } else if target_os() == "windows" {
        println!("cargo:rustc-link-lib=static=llama");
        println!("cargo:rustc-link-lib=static=mtmd");
        println!("cargo:rustc-link-lib=static=ggml");
        // Backend libraries that were built (one .lib per enabled backend).
        for lib in [
            "ggml-cuda",
            "ggml-vulkan",
            "ggml-blas",
            "ggml-rpc",
            "ggml-sycl",
        ] {
            if dst.join("lib").join(format!("{}.lib", lib)).exists() {
                println!("cargo:rustc-link-lib=static={}", lib);
            }
        }
        println!("cargo:rustc-link-lib=static=ggml-cpu");
        println!("cargo:rustc-link-lib=static=ggml-base");
        // ggml-cpu / ggml-base use these Win32 APIs.
        println!("cargo:rustc-link-lib=advapi32");
        println!("cargo:rustc-link-lib=shell32");
    } else if target_os() == "macos" {
        // On macOS, use +whole-archive,-bundle for proper symbol inclusion
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml-base");
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml-cpu");
        // Link GPU/accelerator backend libraries when enabled
        if env::var("LLAMA_METAL").is_ok() {
            println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml-metal");
        }
        // Link BLAS backend (Accelerate framework on macOS)
        let blas_lib = dst.join("lib").join("libggml-blas.a");
        if blas_lib.exists() {
            println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml-blas");
        }
        if env::var("LLAMA_VULKAN").is_ok() {
            let vulkan_lib = dst.join("lib").join("libggml-vulkan.a");
            if vulkan_lib.exists() {
                println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml-vulkan");
            }
        }
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=ggml");
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=llama");
        // Link mtmd for multimodal support
        println!("cargo:rustc-link-lib=static:+whole-archive,-bundle=mtmd");
    } else {
        // On Linux, use linker group to handle circular dependencies between libraries
        // The order matters: llama depends on ggml, ggml depends on ggml-base
        // Using --start-group/--end-group ensures all symbols are resolved
        println!("cargo:rustc-link-arg=-Wl,--start-group");
        println!("cargo:rustc-link-lib=static:+whole-archive=llama");
        println!("cargo:rustc-link-lib=static:+whole-archive=mtmd");
        println!("cargo:rustc-link-lib=static:+whole-archive=ggml");
        // Link GPU/accelerator backend libraries when enabled
        if env::var("LLAMA_CUDA").is_ok() {
            let cuda_lib = dst.join("lib").join("libggml-cuda.a");
            if cuda_lib.exists() {
                println!("cargo:rustc-link-lib=static:+whole-archive=ggml-cuda");
            }
        }
        let blas_lib = dst.join("lib").join("libggml-blas.a");
        if blas_lib.exists() {
            println!("cargo:rustc-link-lib=static:+whole-archive=ggml-blas");
        }
        if env::var("LLAMA_VULKAN").is_ok() {
            let vulkan_lib = dst.join("lib").join("libggml-vulkan.a");
            if vulkan_lib.exists() {
                println!("cargo:rustc-link-lib=static:+whole-archive=ggml-vulkan");
            }
        }
        if env::var("LLAMA_RPC").is_ok() {
            let rpc_lib = dst.join("lib").join("libggml-rpc.a");
            if rpc_lib.exists() {
                println!("cargo:rustc-link-lib=static:+whole-archive=ggml-rpc");
            }
        }
        if env::var("LLAMA_SYCL").is_ok() {
            let sycl_lib = dst.join("lib").join("libggml-sycl.a");
            if sycl_lib.exists() {
                println!("cargo:rustc-link-lib=static:+whole-archive=ggml-sycl");
            }
        }
        println!("cargo:rustc-link-lib=static:+whole-archive=ggml-cpu");
        println!("cargo:rustc-link-lib=static:+whole-archive=ggml-base");
        println!("cargo:rustc-link-arg=-Wl,--end-group");
    }

    // Link standard libraries
    if target_os() == "linux" {
        println!("cargo:rustc-link-lib=stdc++");
        if openmp {
            println!("cargo:rustc-link-lib=gomp");
        }
    } else if target_os() == "macos" {
        println!("cargo:rustc-link-lib=c++");
    } else if target_os() == "windows" && !crt_static() {
        // Static CRT (`+crt-static`) links libcmt instead, implicitly.
        println!("cargo:rustc-link-lib=msvcrt");
    }

    dst
}

fn link_shared_llama(dst: &Path) {
    let lib_dir = dst.join("lib");
    let bin_dir = dst.join("bin");
    println!("cargo:rustc-link-search=native={}", lib_dir.display());
    println!("cargo:rustc-link-lib=dylib=llama");
    println!("cargo:rustc-link-lib=dylib=mtmd");
    println!("cargo:rustc-link-lib=dylib=ggml");
    println!("cargo:rustc-link-lib=dylib=ggml-base");
    println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
    println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib_dir.display());

    // OUT_DIR is target/<profile>/build/mullama-<hash>/out, or with Cargo's
    // newer build-dir layout target/<profile>/build/mullama/<hash>/out.
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let profile_dir = out_dir
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR is under target/<profile>/build");
    let mut installed = std::collections::HashSet::new();
    for src_dir in [&lib_dir, &bin_dir] {
        let Ok(entries) = fs::read_dir(src_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.contains(".so") {
                installed.insert(name.to_owned());
                let destination = profile_dir.join(name);
                if let Err(error) = fs::copy(&path, &destination) {
                    println!(
                        "cargo:warning=failed to copy {} to {}: {}",
                        path.display(),
                        destination.display(),
                        error
                    );
                }
            }
        }
    }

    // Cargo does not track these copied runtime modules. Remove variants left
    // by an older llama.cpp build so backend selection is reproducible.
    if let Ok(entries) = fs::read_dir(profile_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name.starts_with("libggml-cpu-")
                && name.ends_with(".so")
                && !installed.contains(name)
            {
                if let Err(error) = fs::remove_file(&path) {
                    println!(
                        "cargo:warning=failed to remove {}: {}",
                        path.display(),
                        error
                    );
                }
            }
        }
    }
}

fn configure_cuda_linking() {
    let cuda_path = env::var("CUDA_PATH")
        .or_else(|_| env::var("CUDA_ROOT"))
        .unwrap_or_else(|_| {
            if target_os() == "windows" {
                "C:\\Program Files\\NVIDIA GPU Computing Toolkit\\CUDA\\v12.0".to_string()
            } else {
                "/usr/local/cuda".to_string()
            }
        });

    let cuda_lib_path = if target_os() == "windows" {
        format!("{}\\lib\\x64", cuda_path)
    } else {
        format!("{}/lib64", cuda_path)
    };

    println!("cargo:rustc-link-search=native={}", cuda_lib_path);
    // ggml-cuda's VMM pool calls the driver API (cuMemCreate, cuMemMap, ...)
    // and its FP8 matmul uses cuBLASLt. The toolkit ships a link-time stub of
    // the driver library under lib64/stubs on Linux (the real libcuda.so.1
    // comes with the NVIDIA driver); on Windows cuda.lib is in lib\x64.
    if target_os() != "windows" {
        let stubs = format!("{}/stubs", cuda_lib_path);
        if Path::new(&stubs).exists() {
            println!("cargo:rustc-link-search=native={}", stubs);
        }
    }
    println!("cargo:rustc-link-lib=cudart");
    println!("cargo:rustc-link-lib=cublas");
    println!("cargo:rustc-link-lib=cublasLt");
    println!("cargo:rustc-link-lib=cuda");
    println!("cargo:rustc-link-lib=curand");

    // Check CUDA version
    if let Ok(output) = Command::new("nvcc").args(["--version"]).output() {
        let version_str = String::from_utf8_lossy(&output.stdout);
        if version_str.contains("release 12") {
            println!("cargo:rustc-cfg=cuda_version=\"12\"");
        } else if version_str.contains("release 11") {
            println!("cargo:rustc-cfg=cuda_version=\"11\"");
        }
    }
}

fn configure_rocm_linking() {
    let rocm_path = env::var("ROCM_PATH").unwrap_or_else(|_| "/opt/rocm".to_string());

    println!("cargo:rustc-link-search=native={}/lib", rocm_path);
    println!("cargo:rustc-link-lib=hipblas");
    println!("cargo:rustc-link-lib=rocblas");
    println!("cargo:rustc-link-lib=amdhip64");
}

fn configure_opencl_linking() {
    if target_os() == "windows" {
        println!("cargo:rustc-link-lib=OpenCL");
    } else if target_os() == "macos" {
        println!("cargo:rustc-link-lib=framework=OpenCL");
    } else if pkg_config::probe_library("OpenCL").is_ok() {
        println!("cargo:rustc-link-lib=OpenCL");
    } else {
        println!("cargo:warning=OpenCL not found. Install opencl-headers and ocl-icd-opencl-dev");
    }

    // CLBlast for improved OpenCL performance
    if pkg_config::probe_library("clblast").is_ok() {
        println!("cargo:rustc-link-lib=clblast");
    }
}

fn configure_vulkan_linking() {
    // Try VULKAN_SDK environment variable first
    if let Ok(vulkan_sdk) = env::var("VULKAN_SDK") {
        if target_os() == "windows" {
            // The SDK's ARM64 component installs its import libs separately.
            if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64") {
                let arm = Path::new(&vulkan_sdk).join("Lib-ARM64");
                if arm.exists() {
                    println!("cargo:rustc-link-search=native={}", arm.display());
                }
            }
            println!("cargo:rustc-link-search=native={}\\Lib", vulkan_sdk);
        } else {
            println!("cargo:rustc-link-search=native={}/lib", vulkan_sdk);
        }
    }

    if target_os() == "windows" {
        println!("cargo:rustc-link-lib=vulkan-1");
    } else if target_os() == "macos" {
        // MoltenVK on macOS
        println!("cargo:rustc-link-lib=MoltenVK");
        println!("cargo:rustc-link-lib=framework=IOSurface");
        println!("cargo:rustc-link-lib=framework=QuartzCore");
    } else {
        println!("cargo:rustc-link-lib=vulkan");
    }
}

// Print helpful error messages for missing dependencies
fn print_dependency_errors() {
    // The tools run on the build machine, so the install hints are per host OS.
    let host_os = env::consts::OS;

    // Ask the `cc` crate which C++ compiler it would use: on MSVC it finds
    // cl.exe through the Visual Studio installation, so this works outside a
    // Developer Command Prompt (where `cl` isn't on PATH).
    if !cxx_compiler_available() {
        let hint = match host_os {
            "windows" => {
                "Install Visual Studio 2022 Build Tools with the \"Desktop development with C++\" \
                 workload (scripts/setup-dev-windows.ps1 does this)."
            }
            "macos" => "Install the Xcode Command Line Tools: xcode-select --install",
            "linux" => "Install build-essential (or gcc-c++ / clang).",
            _ => "Install a C++ compiler or set CXX.",
        };
        println!(
            "cargo:warning=No C++ compiler found. {} See BUILDING.md.",
            hint
        );
    }

    if !cmake_available() {
        let hint = match host_os {
            "windows" => "winget install Kitware.CMake",
            "macos" => "brew install cmake",
            _ => "install cmake with your package manager",
        };
        println!(
            "cargo:warning=CMake not found on PATH ({}), or set CMAKE to its path. See BUILDING.md.",
            hint
        );
    }

    if target_os() == "linux" && !command_exists("pkg-config") {
        println!("cargo:warning=pkg-config not found. Install with your package manager.");
    }
}

/// Whether the C++ compiler the `cc` crate picks for this target can be found.
fn cxx_compiler_available() -> bool {
    let Ok(tool) = cc::Build::new()
        .cpp(true)
        .cargo_metadata(false)
        .cargo_warnings(false)
        .try_get_compiler()
    else {
        return false;
    };
    let path = tool.path();
    if path.components().count() > 1 {
        return path.exists();
    }
    // A bare name ("c++", or "cl.exe" when no Visual Studio was found):
    // look it up on PATH without running it.
    find_on_path(path.as_os_str()).is_some()
}

fn cmake_available() -> bool {
    let cmake = env::var_os("CMAKE").unwrap_or_else(|| "cmake".into());
    Command::new(cmake)
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// Find an executable on PATH (trying `.exe` too on Windows hosts).
fn find_on_path(name: &std::ffi::OsStr) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let exe = candidate.with_extension("exe");
            if exe.is_file() {
                return Some(exe);
            }
        }
        None
    })
}

// Helper function to check if a command exists
fn command_exists(command: &str) -> bool {
    Command::new(command)
        .arg("--version")
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// The CMake generator cmake-rs will use, looked up the way cmake-rs does
/// (`CMAKE_GENERATOR_<target>`, `<HOST|TARGET>_CMAKE_GENERATOR`, `CMAKE_GENERATOR`).
fn cmake_generator() -> Option<String> {
    let target = env::var("TARGET").unwrap_or_default();
    let host = env::var("HOST").unwrap_or_default();
    let kind = if host == target { "HOST" } else { "TARGET" };
    [
        format!("CMAKE_GENERATOR_{}", target),
        format!("CMAKE_GENERATOR_{}", target.replace('-', "_")),
        format!("{}_CMAKE_GENERATOR", kind),
        "CMAKE_GENERATOR".to_string(),
    ]
    .iter()
    .find_map(|var| env::var(var).ok())
}

/// Whether llama.cpp is configured with a Visual Studio generator: the
/// default on Windows (cmake-rs picks the installed Visual Studio), or one
/// named explicitly in CMAKE_GENERATOR.
fn visual_studio_generator() -> bool {
    match cmake_generator() {
        None => true,
        Some(generator) => generator.starts_with("Visual Studio"),
    }
}

/// Explain the usual causes of a failed llama.cpp CMake build (the CMake
/// output above the panic has the actual error).
fn print_cmake_failure_hints() {
    let mut hints: Vec<String> = Vec::new();
    if !cmake_available() {
        hints.push("CMake was not found: install it and make sure `cmake` is on PATH (or set CMAKE to its path).".into());
    }
    match target_os().as_str() {
        "macos" => {
            if env::var_os("LLAMA_METAL").is_some() && !metal_toolchain_available() {
                hints.push(
                    "LLAMA_METAL is set but the Metal shader compiler (`xcrun -sdk macosx metal`) \
                     does not run. Install it with `xcodebuild -downloadComponent MetalToolchain`, \
                     or unset LLAMA_METAL to build CPU-only."
                        .into(),
                );
            }
        }
        "windows" => {
            let out_dir = env::var("OUT_DIR").unwrap_or_default();
            hints.push(format!(
                "FTK1011 / MSB8066 / \"path too long\": the build tree under OUT_DIR ({} characters) \
                 is too deep. Enable long paths (LongPathsEnabled=1, `git config --global core.longpaths true`) \
                 and build with a short target directory, e.g. `$env:CARGO_TARGET_DIR = \"C:\\t\"`.",
                out_dir.len()
            ));
            if visual_studio_generator() {
                if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64")
                    && env::var_os("CMAKE_GENERATOR_TOOLSET").is_none()
                {
                    hints.push(
                        "Windows on Arm builds llama.cpp with the Visual Studio ClangCL toolset: \
                         add the components Microsoft.VisualStudio.Component.VC.Llvm.Clang and \
                         Microsoft.VisualStudio.Component.VC.Llvm.ClangToolset in the Visual Studio Installer."
                            .into(),
                    );
                }
                hints.push(
                    "\"No CMAKE_C_COMPILER could be found\" or an unknown generator: install Visual Studio \
                     2022 Build Tools with the C++ workload. Visual Studio 2026 needs CMake 4.2 or newer."
                        .into(),
                );
            } else {
                hints.push(
                    "With a non-Visual Studio generator (CMAKE_GENERATOR) the generator tool (e.g. ninja) must be \
                     on PATH; on Arm64 also set CC=clang-cl and CXX=clang-cl."
                        .into(),
                );
            }
        }
        _ => {}
    }
    hints.push("See BUILDING.md (Troubleshooting) for more.".into());
    eprintln!("\nmullama: building llama.cpp with CMake failed.");
    for hint in &hints {
        eprintln!("  - {}", hint);
    }
    eprintln!();
}

/// How to install libclang (needed by bindgen, which runs on the build machine).
fn print_libclang_hint() {
    let how = match env::consts::OS {
        "windows" => {
            "Install LLVM (`winget install LLVM.LLVM`) or the Visual Studio component \
             \"C++ Clang Compiler for Windows\"; both are found automatically. For LLVM \
             installed elsewhere, set LIBCLANG_PATH to the folder holding libclang.dll."
        }
        "macos" => {
            "Install the Xcode Command Line Tools (`xcode-select --install`), or \
             `brew install llvm` and set LIBCLANG_PATH=$(brew --prefix llvm)/lib."
        }
        _ => {
            "Install libclang (Debian/Ubuntu: `sudo apt install libclang-dev`; Fedora: \
             `sudo dnf install clang-devel`), or set LIBCLANG_PATH to the directory holding libclang.so."
        }
    };
    eprintln!("\nmullama: bindgen needs libclang to generate the llama.cpp bindings.");
    eprintln!("  {}", how);
    eprintln!("  See BUILDING.md for details.\n");
}

fn generate_bindings(llama_cpp_path: &Path, _build_path: &Path) {
    let include_path = llama_cpp_path.join("include");
    let ggml_include_path = llama_cpp_path.join("ggml").join("include");
    let mtmd_include_path = llama_cpp_path.join("tools").join("mtmd");

    let builder = bindgen::Builder::default()
        .header("wrapper.h")
        .clang_arg(format!("-I{}", include_path.display()))
        .clang_arg(format!("-I{}", ggml_include_path.display()))
        .clang_arg(format!("-I{}/ggml/src", llama_cpp_path.display()))
        .clang_arg(format!("-I{}", mtmd_include_path.display()))
        // Use C11 standard to ensure stdbool.h and other standard headers are available
        .clang_arg("-std=c11")
        .parse_callbacks(Box::new(bindgen::CargoCallbacks::new()))
        // Blocklist problematic types
        .blocklist_type("max_align_t")
        .blocklist_type("__off_t")
        .blocklist_type("__off64_t")
        .blocklist_type("_IO_lock_t")
        // Allow specific functions
        .allowlist_function("llama_.*")
        .allowlist_function("ggml_.*")
        .allowlist_function("mtmd_.*")
        .allowlist_function("clip_.*")
        // Allow specific types
        .allowlist_type("llama_.*")
        .allowlist_type("ggml_.*")
        .allowlist_type("mtmd_.*")
        .allowlist_type("clip_.*");

    let builder = add_linux_system_include_paths(builder);

    let bindings =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| builder.generate())) {
            Ok(result) => result.expect("Unable to generate bindings"),
            Err(panic) => {
                // bindgen panics when it can't load libclang.
                let message = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or_default();
                if message.contains("libclang") {
                    print_libclang_hint();
                }
                std::panic::resume_unwind(panic);
            }
        };

    let out_path = PathBuf::from(env::var("OUT_DIR").unwrap());
    bindings
        .write_to_file(out_path.join("bindings.rs"))
        .expect("Couldn't write bindings!");
}

#[cfg(target_os = "linux")]
fn add_linux_system_include_paths(builder: bindgen::Builder) -> bindgen::Builder {
    let mut builder = builder;

    // These are the host gcc's include dirs: wrong when cross-compiling
    // (bindgen then gets the target sysroot via BINDGEN_EXTRA_CLANG_ARGS).
    if env::var("HOST").ok() != env::var("TARGET").ok() {
        return builder;
    }

    if let Ok(output) = Command::new("gcc")
        .args(["-E", "-Wp,-v", "-xc", "/dev/null"])
        .output()
    {
        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stderr.lines() {
            let line = line.trim();
            if line.starts_with('/') && !line.contains(' ') && std::path::Path::new(line).exists() {
                builder = builder.clang_arg(format!("-isystem{}", line));
            }
        }
    }

    builder
}

#[cfg(not(target_os = "linux"))]
fn add_linux_system_include_paths(builder: bindgen::Builder) -> bindgen::Builder {
    builder
}

/// The target OS being built for (build scripts run on the host, so
/// `cfg!(target_os)` here describes the host, not the target).
fn target_os() -> String {
    env::var("CARGO_CFG_TARGET_OS").unwrap_or_default()
}

/// Whether the target links the C runtime statically (`+crt-static`).
fn crt_static() -> bool {
    env::var("CARGO_CFG_TARGET_FEATURE")
        .map(|f| f.split(',').any(|x| x == "crt-static"))
        .unwrap_or(false)
}

/// Compile the C/C++ shims in `shim/` against the llama.cpp headers and link
/// the llama.cpp `common` library the chat shim uses.
fn build_shim(llama_cpp_path: &Path, dst: &Path) {
    cc::Build::new()
        .file("shim/mullama_mtmd_shim.c")
        .include(llama_cpp_path.join("include"))
        .include(llama_cpp_path.join("ggml").join("include"))
        .include(llama_cpp_path.join("tools").join("mtmd"))
        .warnings(false)
        .compile("mullama_shim");

    let mut chat = cc::Build::new();
    chat.cpp(true)
        .file("shim/mullama_chat_shim.cpp")
        .include(llama_cpp_path.join("include"))
        .include(llama_cpp_path.join("ggml").join("include"))
        .include(llama_cpp_path.join("common"))
        .include(llama_cpp_path.join("vendor"))
        .warnings(false);
    if target_os() == "windows" {
        chat.flag_if_supported("/std:c++17")
            .flag_if_supported("/EHsc");
    } else {
        chat.flag_if_supported("-std=c++17");
    }
    chat.compile("mullama_chat_shim");

    // llama-common (installed) and its private static deps (build tree).
    let build = dst.join("build");
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("common").display()
    );
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("vendor").join("cpp-httplib").display()
    );
    for sub in ["Release", "Debug", "RelWithDebInfo"] {
        let common_dir = build.join("common").join(sub);
        if common_dir.exists() {
            println!("cargo:rustc-link-search=native={}", common_dir.display());
        }
        let httplib_dir = build.join("vendor").join("cpp-httplib").join(sub);
        if httplib_dir.exists() {
            println!("cargo:rustc-link-search=native={}", httplib_dir.display());
        }
    }
    if shared_llama() {
        println!("cargo:rustc-link-lib=dylib=llama-common");
    } else {
        println!("cargo:rustc-link-lib=static=llama-common");
        println!("cargo:rustc-link-lib=static=llama-common-base");
        println!("cargo:rustc-link-lib=static=cpp-httplib");
    }
    if target_os() == "windows" {
        println!("cargo:rustc-link-lib=ws2_32");
    }
}

/// Whether llama.cpp is built as shared libraries with runtime-selected CPU
/// variants (Linux x86_64 CPU-only builds, unless MULLAMA_STATIC is set).
fn shared_llama() -> bool {
    let gpu_backend = env::var("LLAMA_CUDA").is_ok()
        || env::var("LLAMA_METAL").is_ok()
        || env::var("LLAMA_HIPBLAS").is_ok()
        || env::var("LLAMA_CLBLAST").is_ok()
        || env::var("LLAMA_VULKAN").is_ok()
        || env::var("LLAMA_SYCL").is_ok();
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && env::var("MULLAMA_STATIC").is_err()
        && !gpu_backend
}
