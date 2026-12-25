//! Standalone entry point for package-manager archives. No runtime downloads.
use std::{env, io, path::Path, process::Command};

fn run() -> io::Result<i32> {
    // WinGet may invoke the launcher through a symlink in its Links directory.
    let exe = env::current_exe()?.canonicalize()?;
    let root = exe
        .parent()
        .ok_or_else(|| io::Error::other("Missing package directory"))?;
    let vulkan = root.join("vulkan/mullama.exe");
    let cpu = root.join("cpu/mullama.exe");
    let loader = env::var_os("SystemRoot")
        .is_some_and(|dir| Path::new(&dir).join("System32/vulkan-1.dll").is_file());
    let backend = env::var("MULLAMA_BACKEND")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let auto = matches!(backend.as_str(), "" | "auto");
    let binary = match backend.as_str() {
        "cpu" => &cpu,
        "vulkan" if !loader || !vulkan.is_file() => {
            return Err(io::Error::other(
                "Vulkan runtime or packaged backend missing",
            ));
        }
        "vulkan" => &vulkan,
        "" | "auto" if loader && vulkan.is_file() => &vulkan,
        "" | "auto" => &cpu,
        _ => {
            return Err(io::Error::other(
                "MULLAMA_BACKEND must be auto, cpu or vulkan",
            ))
        }
    };
    let launch = |path: &Path| Command::new(path).args(env::args_os().skip(1)).status();
    let status = match launch(binary) {
        // Never replay a command after a child has started: it may have side effects.
        Err(_) if auto && binary == &vulkan => launch(&cpu)?,
        result => result?,
    };
    Ok(status.code().unwrap_or(1))
}

fn main() {
    std::process::exit(run().unwrap_or_else(|e| {
        eprintln!("mullama: {e}");
        1
    }));
}
