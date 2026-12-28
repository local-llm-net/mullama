use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use mullama::daemon::{DEFAULT_HTTP_PORT, DEFAULT_SOCKET};

fn default_layers() -> &'static str {
    match mullama::daemon::hardware::default_layers() {
        -1 => "-1",
        0 => "0",
        _ => "auto",
    }
}

fn parse_layers(value: &str) -> Result<i32, String> {
    if value.eq_ignore_ascii_case("auto") {
        return Ok(mullama::daemon::hardware::AUTO_GPU_LAYERS);
    }
    value
        .parse::<i32>()
        .ok()
        .filter(|n| *n >= -1)
        .ok_or_else(|| "expected auto, -1 (all), 0 (CPU), or a positive layer count".into())
}

#[cfg(test)]
mod hardware_tests {
    use super::*;

    #[test]
    fn automatic_and_explicit_gpu_settings() {
        let parse = |args: &[&str]| {
            let cli = Cli::try_parse_from(args).unwrap();
            let Commands::Serve(opts) = cli.command else {
                unreachable!()
            };
            opts.gpu_layers
        };
        assert_eq!(
            parse(&["mullama", "serve"]),
            mullama::daemon::hardware::default_layers()
        );
        assert_eq!(
            parse(&["mullama", "serve", "--gpu-layers=auto"]),
            mullama::daemon::hardware::AUTO_GPU_LAYERS
        );
        for value in ["0", "-1", "9"] {
            assert_eq!(
                parse(&["mullama", "serve", "--gpu-layers", value]),
                value.parse::<i32>().unwrap()
            );
        }
        assert!(Cli::try_parse_from(["mullama", "serve", "--gpu-layers", "-3"]).is_err());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum LogFormat {
    Text,
    Json,
}

#[derive(Parser)]
#[command(name = "mullama")]
#[command(author, version, about = "Multi-model LLM server and client")]
#[command(propagate_version = true)]
pub(crate) struct Cli {
    /// Log output format (defaults to text, or MULLAMA_LOG_FORMAT env var)
    #[arg(long, global = true, value_enum, ignore_case = true)]
    pub log_format: Option<LogFormat>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    /// Serve Agent Client Protocol v1 over stdio using a local Mullama server
    Acp {
        /// Loaded model alias (defaults to the server's default model)
        #[arg(short, long)]
        model: Option<String>,
        /// HTTP port on 127.0.0.1
        #[arg(short, long, default_value_t = DEFAULT_HTTP_PORT)]
        port: u16,
    },
    /// Show available inference devices and automatic settings.
    Hardware,
    #[command(alias = "ls")]
    List {
        #[arg(short, long)]
        verbose: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(alias = "delete")]
    Rm {
        name: String,
        #[arg(short, long)]
        force: bool,
    },
    Ps {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(long)]
        json: bool,
    },
    Show {
        name: String,
        #[arg(long)]
        modelfile: bool,
        #[arg(long)]
        json: bool,
    },
    #[command(alias = "start")]
    Serve(Box<ServeArgs>),
    /// Remote access (beta): pairing token and QR code for phones and other
    /// devices (see `mullama serve --lan / --tailscale`).
    Remote {
        #[command(subcommand)]
        action: RemoteAction,
    },
    #[command(alias = "tui")]
    Chat {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(short, long, default_value = "10")]
        timeout: u64,
    },
    Run {
        model: String,
        prompt: Option<String>,
        #[arg(short = 'n', long, default_value = "512")]
        max_tokens: u32,
        #[arg(short, long, default_value = "0.7")]
        temperature: f32,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(short, long)]
        image: Option<PathBuf>,
        #[arg(long, default_value = "8080")]
        http_port: u16,
        #[arg(short, long, default_value = default_layers(), value_parser = parse_layers, allow_negative_numbers = true)]
        gpu_layers: i32,
        #[arg(short, long, default_value = "4096")]
        context_size: u32,
        #[arg(long)]
        stats: bool,
        #[arg(long)]
        flash_attn: bool,
        #[arg(long)]
        cache_type_k: Option<String>,
        #[arg(long)]
        cache_type_v: Option<String>,
        #[arg(long)]
        no_mmap: bool,
        #[arg(long)]
        mlock: bool,
        #[arg(long)]
        batch_size: Option<u32>,
    },
    Models {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(short, long)]
        verbose: bool,
    },
    Load {
        spec: String,
        #[arg(short, long, default_value = default_layers(), value_parser = parse_layers, allow_negative_numbers = true)]
        gpu_layers: i32,
        #[arg(short, long, default_value = "4096")]
        context_size: u32,
        #[arg(long)]
        mmproj: Option<PathBuf>,
        #[arg(long)]
        flash_attn: bool,
        #[arg(long)]
        cache_type_k: Option<String>,
        #[arg(long)]
        cache_type_v: Option<String>,
        #[arg(long)]
        no_mmap: bool,
        #[arg(long)]
        mlock: bool,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Unload {
        alias: String,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Default {
        alias: String,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Status {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(long)]
        json: bool,
    },
    Ping {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Stop {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(short, long)]
        force: bool,
    },
    Tokenize {
        text: String,
        #[arg(short, long)]
        model: Option<String>,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Embed {
        text: Vec<String>,
        #[arg(short, long)]
        model: Option<String>,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(long)]
        json: bool,
    },
    #[command(alias = "download")]
    Pull {
        spec: String,
        #[arg(short, long)]
        quiet: bool,
    },
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
    #[command(alias = "find")]
    Search {
        query: String,
        #[arg(short = 'n', long, default_value = "10")]
        limit: usize,
        #[arg(long)]
        all: bool,
        #[arg(short, long)]
        files: bool,
    },
    Info {
        repo: String,
    },
    Create {
        name: String,
        #[arg(short, long)]
        file: Option<PathBuf>,
        #[arg(long, default_value = "true")]
        download: bool,
        #[arg(short, long)]
        quiet: bool,
    },
    #[command(alias = "copy")]
    Cp {
        source: String,
        destination: String,
    },
    Daemon {
        #[command(subcommand)]
        action: DaemonAction,
    },
}

// Boxed in `Commands::Serve`: it is by far the largest variant.
#[derive(Args)]
pub(crate) struct ServeArgs {
    #[arg(short, long, value_name = "SPEC")]
    pub model: Vec<String>,
    #[arg(long)]
    pub mmproj: Option<PathBuf>,
    /// IPC socket for the `mullama` CLI/TUI clients. Defaults to
    /// `ipc:///tmp/mullama.sock` (`ipc://mullama` on Windows), or to
    /// `ipc://<data-dir>/mullama.sock` when a data dir is set.
    #[arg(short, long)]
    pub socket: Option<String>,
    /// Don't open the IPC socket at all (HTTP only).
    #[arg(long)]
    pub no_ipc: bool,
    /// HTTP port (0 disables HTTP).
    #[arg(short = 'p', long, visible_alias = "port", default_value_t = DEFAULT_HTTP_PORT)]
    pub http_port: u16,
    /// HTTP bind address [default: 127.0.0.1]. For phones and other
    /// devices prefer --lan / --tailscale, which also handle the token,
    /// pairing QR and discovery.
    #[arg(long, visible_alias = "host", value_name = "ADDR")]
    pub http_addr: Option<String>,
    /// Keep every file mullama writes (state, caches, downloads, log, pid)
    /// under this directory. Same as setting MULLAMA_HOME.
    #[arg(long, value_name = "DIR")]
    pub data_dir: Option<PathBuf>,
    /// Don't serve the web UI under /ui.
    #[arg(long)]
    pub no_ui: bool,
    /// Exit with status 1 if any --model fails to load (instead of
    /// logging it and serving the rest).
    #[arg(long)]
    pub exit_on_load_error: bool,
    #[arg(long)]
    pub api_key: Option<String>,
    #[arg(long)]
    pub require_api_key: bool,
    #[arg(long, default_value = "4096")]
    pub max_tokens_limit: u32,
    #[arg(long, default_value = "2")]
    pub max_request_body_mb: u32,
    #[arg(long, default_value = "64")]
    pub max_concurrent_requests: usize,
    #[arg(long, default_value = "200")]
    pub max_requests_per_second: u64,
    /// GPU layer budget: auto, -1 for all, 0 for CPU, or an exact count.
    #[arg(short, long, default_value = default_layers(), value_parser = parse_layers, allow_negative_numbers = true)]
    pub gpu_layers: i32,
    #[arg(short, long, default_value = "4096")]
    pub context_size: u32,
    #[arg(long, default_value_t = mullama::daemon::DEFAULT_CONTEXT_POOL_SIZE)]
    pub context_pool_size: usize,
    #[arg(short, long)]
    pub threads: Option<i32>,
    #[arg(short, long)]
    pub verbose: bool,
    #[arg(long)]
    pub tls_cert: Option<String>,
    #[arg(long)]
    pub tls_key: Option<String>,
    #[arg(long)]
    pub flash_attn: bool,
    #[arg(long)]
    pub cache_type_k: Option<String>,
    #[arg(long)]
    pub cache_type_v: Option<String>,
    #[arg(long)]
    pub no_mmap: bool,
    #[arg(long)]
    pub mlock: bool,
    #[arg(long)]
    pub batch_size: Option<u32>,
    /// Physical micro-batch size (`n_ubatch`). Kernel dispatch granularity
    /// on Metal/CUDA; defaults to llama.cpp's 512. Tune per-device with a
    /// bench sweep.
    #[arg(long)]
    pub ubatch_size: Option<u32>,
    /// Max concurrent sequences per context (`n_seq_max`). Phase-C
    /// scaffolding; today the daemon still serves one request per context,
    /// but a higher value enables cheap `kv_cache_seq_cp` for branching
    /// agentic patterns and is the substrate for batched concurrent decode.
    #[arg(long)]
    pub n_seq_max: Option<u32>,
    #[arg(long)]
    pub rope_freq_base: Option<f32>,
    #[arg(long)]
    pub rope_freq_scale: Option<f32>,
    #[arg(long)]
    pub split_mode: Option<String>,
    #[arg(long)]
    pub defrag_thold: Option<f32>,
    /// Session pre-warm mode: `off`, `idle` (only when no requests are in
    /// flight), or `active` (parallel-fill — pre-warm during live decodes;
    /// best on Apple Silicon). Defaults to `active` on macOS, `idle` else.
    #[arg(long)]
    pub hydration: Option<String>,
    /// Remote access (beta): listen on all interfaces (0.0.0.0) so phones
    /// and other devices on this network can connect, and advertise via
    /// mDNS. Requires a token: --api-key, or one generated and persisted
    /// on first use (see `mullama remote token`). LAN traffic is plain
    /// HTTP; prefer --tailscale on untrusted networks.
    #[arg(
        long,
        help_heading = "Remote access (beta)",
        conflicts_with = "http_addr"
    )]
    pub lan: bool,
    /// Remote access (beta): listen on this machine's Tailscale address
    /// (plus 127.0.0.1) so devices on your tailnet can connect. Same token
    /// as --lan. Combine with --lan for both.
    #[arg(
        long,
        help_heading = "Remote access (beta)",
        conflicts_with = "http_addr"
    )]
    pub tailscale: bool,
    /// With --tailscale: also serve HTTPS on this machine's MagicDNS name
    /// via `tailscale serve --https=443` (only if 443 is unused there;
    /// the mapping is removed again on exit). Needs HTTPS certificates
    /// enabled in the tailnet. Implies --tailscale.
    #[arg(
        long,
        help_heading = "Remote access (beta)",
        conflicts_with = "http_addr"
    )]
    pub tailscale_https: bool,
    /// Name shown on paired devices and in mDNS [default: hostname].
    #[arg(long, value_name = "NAME", help_heading = "Remote access (beta)")]
    pub remote_name: Option<String>,
    /// With --lan: don't advertise this server via mDNS/DNS-SD.
    #[arg(long, help_heading = "Remote access (beta)")]
    pub no_mdns: bool,
}

#[derive(Subcommand)]
pub(crate) enum DaemonAction {
    Start {
        #[arg(short = 'p', long, default_value = "8080")]
        http_port: u16,
        #[arg(long, default_value = "127.0.0.1")]
        http_addr: String,
        #[arg(long)]
        api_key: Option<String>,
        #[arg(long)]
        require_api_key: bool,
        #[arg(short, long, default_value = default_layers(), value_parser = parse_layers, allow_negative_numbers = true)]
        gpu_layers: i32,
        #[arg(short, long, default_value = "4096")]
        context_size: u32,
        #[arg(long, default_value_t = mullama::daemon::DEFAULT_CONTEXT_POOL_SIZE)]
        context_pool_size: usize,
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Stop {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(short, long)]
        force: bool,
    },
    Restart {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
    },
    Status {
        #[arg(short, long, default_value = DEFAULT_SOCKET)]
        socket: String,
        #[arg(long)]
        json: bool,
    },
    Logs {
        #[arg(short = 'n', long, default_value = "50")]
        lines: usize,
        #[arg(short, long)]
        follow: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum RemoteAction {
    /// Show the remote-access token (created on first use), or rotate it.
    Token {
        /// Replace the token with a new one. Paired devices must pair again
        /// and a running server keeps the old token until restarted.
        #[arg(long)]
        regenerate: bool,
        /// mullama data directory (same as `serve --data-dir` / MULLAMA_HOME).
        #[arg(long, value_name = "DIR")]
        data_dir: Option<PathBuf>,
    },
    /// Show the pairing QR code and link of the running
    /// `mullama serve --lan/--tailscale`.
    Pair {
        /// Print the pairing as JSON (uri, name, urls) instead of a QR code.
        #[arg(long)]
        json: bool,
        /// mullama data directory (same as `serve --data-dir` / MULLAMA_HOME).
        #[arg(long, value_name = "DIR")]
        data_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum CacheAction {
    List {
        #[arg(short, long)]
        verbose: bool,
    },
    Path,
    Size,
    Remove {
        repo_id: String,
        #[arg(short, long)]
        filename: Option<String>,
    },
    Clear {
        #[arg(short, long)]
        force: bool,
    },
}
