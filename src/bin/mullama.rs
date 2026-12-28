//! # Mullama - Unified CLI
//!
//! A multi-model LLM server with IPC and OpenAI-compatible HTTP API.
//!
//! ## Commands
//!
//! ```bash
//! mullama serve       # Start the daemon server
//! mullama chat        # Interactive TUI client
//! mullama run "..."   # One-shot text generation
//! mullama models      # List loaded models
//! mullama load        # Load a model
//! mullama unload      # Unload a model
//! mullama status      # Show daemon status
//! mullama cache       # Manage model cache
//! mullama pull        # Download a model from HuggingFace
//! mullama remote      # Remote access (beta): token and pairing QR
//! ```
//!
//! ## HuggingFace Model Support
//!
//! ```bash
//! # Download and serve HuggingFace models
//! mullama serve --model hf:TheBloke/Llama-2-7B-GGUF:llama-2-7b.Q4_K_M.gguf
//!
//! # Auto-detect best quantization
//! mullama serve --model hf:TheBloke/Llama-2-7B-GGUF
//!
//! # With custom alias
//! mullama serve --model llama:hf:TheBloke/Llama-2-7B-GGUF
//!
//! # Pre-download model
//! mullama pull hf:TheBloke/Llama-2-7B-GGUF
//! ```

use clap::Parser;

#[path = "mullama/acp.rs"]
mod acp;
#[path = "mullama/args.rs"]
mod args;
#[path = "mullama/commands.rs"]
mod commands;
#[path = "mullama/daemon_cmds.rs"]
mod daemon_cmds;
#[path = "mullama/hf_cmds/mod.rs"]
mod hf_cmds;
#[path = "mullama/remote_cmds.rs"]
mod remote_cmds;
#[path = "mullama/runtime_cmds.rs"]
mod runtime_cmds;
#[path = "mullama/server_cmds.rs"]
mod server_cmds;
#[path = "mullama/shared.rs"]
mod shared;

pub(crate) use args::{CacheAction, Cli, Commands, DaemonAction, LogFormat};
use daemon_cmds::handle_daemon_action;
use hf_cmds::{
    copy_model, create_model, handle_cache_action, list_all_models, pull_model, remove_model,
    search_models, show_model_details, show_repo_info, show_running_models,
};
use runtime_cmds::{
    cli_stop_daemon, embed_text, list_models, load_model, ping_daemon, run_chat,
    run_model_with_prompt, set_default, show_status, tokenize_text, unload_model,
};
use server_cmds::run_server;

fn resolve_log_format(cli_format: Option<LogFormat>, env_val: Option<&str>) -> LogFormat {
    if let Some(fmt) = cli_format {
        return fmt;
    }
    match env_val {
        Some(val) if val.trim().eq_ignore_ascii_case("json") => LogFormat::Json,
        _ => LogFormat::Text,
    }
}

fn init_tracing(cli_format: Option<LogFormat>) {
    // Initialize tracing/logging with env-filter support
    // Use MULLAMA_LOG or RUST_LOG env vars to control log levels
    // e.g., MULLAMA_LOG=info or RUST_LOG=mullama=debug,tower_http=info
    let env_filter = tracing_subscriber::EnvFilter::try_from_env("MULLAMA_LOG")
        .or_else(|_| tracing_subscriber::EnvFilter::try_from_env("RUST_LOG"))
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("mullama=info,tower_http=info"));

    let env_format = std::env::var("MULLAMA_LOG_FORMAT").ok();
    match resolve_log_format(cli_format, env_format.as_deref()) {
        LogFormat::Json => {
            tracing_subscriber::fmt()
                .json()
                .with_target(true)
                .with_env_filter(env_filter)
                .init();
        }
        LogFormat::Text => {
            tracing_subscriber::fmt()
                .with_env_filter(env_filter)
                .with_target(false)
                .init();
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    // ACP owns stdout exclusively for newline-delimited JSON-RPC.
    if !matches!(cli.command, Commands::Acp { .. }) {
        init_tracing(cli.log_format);
    }

    // Print errors with Display (not the Debug form `main` would use), so
    // multi-line hints stay readable.
    if let Err(e) = Box::pin(commands::run(cli)).await {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct BufWriter(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for BufWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for BufWriter {
        type Writer = BufWriter;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    #[test]
    fn test_resolve_log_format_defaults_to_text() {
        assert_eq!(resolve_log_format(None, None), LogFormat::Text);
        assert_eq!(resolve_log_format(None, Some("")), LogFormat::Text);
        assert_eq!(resolve_log_format(None, Some("text")), LogFormat::Text);
        assert_eq!(resolve_log_format(None, Some("unknown")), LogFormat::Text);
    }

    #[test]
    fn test_resolve_log_format_env_json() {
        assert_eq!(resolve_log_format(None, Some("json")), LogFormat::Json);
        assert_eq!(resolve_log_format(None, Some("JSON")), LogFormat::Json);
        assert_eq!(resolve_log_format(None, Some(" json ")), LogFormat::Json);
    }

    #[test]
    fn test_resolve_log_format_cli_overrides_env() {
        assert_eq!(
            resolve_log_format(Some(LogFormat::Text), Some("json")),
            LogFormat::Text
        );
        assert_eq!(
            resolve_log_format(Some(LogFormat::Json), Some("text")),
            LogFormat::Json
        );
    }

    #[test]
    fn test_json_formatter_outputs_expected_fields() {
        let buf = BufWriter::default();
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_target(true)
            .with_writer(buf.clone())
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            let span = tracing::info_span!("request", method = "GET", path = "/health");
            let _enter = span.enter();
            tracing::error!("IPC server error: connection reset");
        });

        let output = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
        let line = output.lines().next().expect("expected one JSON log line");
        let parsed: serde_json::Value =
            serde_json::from_str(line).expect("log line should be valid JSON");

        assert!(parsed.get("timestamp").is_some(), "missing timestamp");
        assert_eq!(parsed.get("level").and_then(|v| v.as_str()), Some("ERROR"));
        assert!(parsed.get("target").is_some(), "missing target");
        assert_eq!(
            parsed
                .get("fields")
                .and_then(|f| f.get("message"))
                .and_then(|v| v.as_str()),
            Some("IPC server error: connection reset")
        );
        assert_eq!(
            parsed
                .get("span")
                .and_then(|s| s.get("path"))
                .and_then(|v| v.as_str()),
            Some("/health")
        );
    }
}
