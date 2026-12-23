//! Shared helpers for tests that start a real `mullama serve` process.
//!
//! Such tests need a small GGUF model in `MULLAMA_TEST_MODEL` and skip
//! themselves when it isn't set. `scripts/fetch-test-model.sh` downloads the
//! one CI uses (SmolLM2-135M-Instruct Q4_0) and checks its sha256.

#![allow(dead_code)]

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// The model alias the test server registers the model under.
pub const MODEL: &str = "test-model";

/// Path of the test model, or `None` (the test should skip) when
/// `MULLAMA_TEST_MODEL` is unset or missing.
pub fn test_model() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("MULLAMA_TEST_MODEL")?);
    path.canonicalize().ok()
}

/// HTTP client without a request timeout: generation on a CPU-only debug
/// build can take well over reqwest's default 30 seconds.
pub fn client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .timeout(None)
        .build()
        .expect("HTTP client")
}

/// A `mullama serve` child process on a free local port, killed on drop.
pub struct TestServer {
    child: Child,
    pub base_url: String,
    _data_dir: tempfile::TempDir,
}

impl TestServer {
    /// Start the server with the test model and wait until it answers.
    pub fn start(model: &std::path::Path) -> Self {
        Self::start_with_env(model, &[])
    }

    /// Like [`Self::start`], with extra environment variables for the server.
    pub fn start_with_env(model: &std::path::Path, env: &[(&str, &str)]) -> Self {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .expect("free port");
        let data_dir = tempfile::tempdir().expect("temp dir");
        let child = Command::new(env!("CARGO_BIN_EXE_mullama"))
            .arg("serve")
            .arg("--model")
            .arg(format!("{}:{}", MODEL, model.display()))
            .args(["--http-port", &port.to_string()])
            .args(["--gpu-layers", "0", "--context-size", "2048"])
            .args(["--no-ipc", "--no-ui", "--exit-on-load-error"])
            .arg("--data-dir")
            .arg(data_dir.path())
            .envs(env.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("start mullama serve");
        let mut server = Self {
            child,
            base_url: format!("http://127.0.0.1:{}", port),
            _data_dir: data_dir,
        };
        server.wait_ready();
        server
    }

    fn wait_ready(&mut self) {
        let client = reqwest::blocking::Client::new();
        let deadline = Instant::now() + Duration::from_secs(120);
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().expect("child status") {
                panic!("mullama serve exited early: {}", status);
            }
            let ready = client
                .get(format!("{}/v1/models", self.base_url))
                .send()
                .ok()
                .filter(|r| r.status().is_success())
                .and_then(|r| r.text().ok())
                .is_some_and(|body| body.contains(MODEL));
            if ready {
                return;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        panic!("mullama serve did not become ready in time");
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
