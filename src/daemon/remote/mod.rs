//! Remote access (beta): LAN and Tailscale access for phones and other
//! devices, using the shared local-llm.net pairing spec v1.
//!
//! - [`token`]: bearer token generation, persistence (0600) and
//!   constant-time comparison.
//! - [`pairing`]: the `localllm://pair?…` URI and URL ordering.
//! - [`netif`]: LAN / Tailscale address discovery.
//! - [`tailscale`]: `tailscale status` / `serve status` parsing and the
//!   optional `tailscale serve --https=443` mapping.
//! - [`mdns`]: `_localllm._tcp` DNS-SD advertisement.
//! - [`qr`]: terminal QR rendering.
//!
//! The `mullama serve --lan / --tailscale` CLI wires these together.

pub mod mdns;
pub mod netif;
pub mod pairing;
pub mod qr;
pub mod tailscale;
pub mod token;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub use pairing::Pairing;

/// What a running `mullama serve` with remote access records so that
/// `mullama remote pair` can show the pairing again. Stored 0600 because the
/// pairing contains the token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteState {
    /// PID of the serving process.
    pub pid: u32,
    /// HTTP port.
    pub port: u16,
    /// Whether LAN access (0.0.0.0 bind + mDNS) is on.
    pub lan: bool,
    /// Whether Tailscale access is on.
    pub tailscale: bool,
    /// The pairing shown at startup.
    pub pairing: Pairing,
}

impl RemoteState {
    /// `<data dir>/remote/state.json`.
    pub fn path() -> PathBuf {
        token::remote_dir().join("state.json")
    }

    /// Persist to [`RemoteState::path`] (0600).
    pub fn save(&self) -> std::io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        token::write_private_file(&Self::path(), &json)
    }

    /// Load the recorded state, if any.
    pub fn load() -> Option<Self> {
        let content = std::fs::read_to_string(Self::path()).ok()?;
        serde_json::from_str(&content).ok()
    }

    /// Remove the state file if it still belongs to `pid`.
    pub fn remove_if_owned(pid: u32) {
        if Self::load().is_some_and(|s| s.pid == pid) {
            let _ = std::fs::remove_file(Self::path());
        }
    }
}

/// This machine's hostname (short form), used as the default display name.
pub fn hostname() -> String {
    let raw = system_hostname().unwrap_or_default();
    let short = raw.split('.').next().unwrap_or("").trim().to_string();
    if short.is_empty() {
        "mullama".to_string()
    } else {
        short
    }
}

#[cfg(unix)]
fn system_hostname() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: the buffer is valid for `buf.len()` bytes; gethostname writes a
    // NUL-terminated name (truncated if needed) into it.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) };
    if rc != 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}

#[cfg(not(unix))]
fn system_hostname() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostname_is_short_and_non_empty() {
        let h = hostname();
        assert!(!h.is_empty());
        assert!(!h.contains('.'));
    }

    #[test]
    fn state_round_trips_through_json() {
        let state = RemoteState {
            pid: 42,
            port: 18431,
            lan: true,
            tailscale: false,
            pairing: Pairing {
                name: "devbox".into(),
                token: "t".into(),
                urls: vec!["http://192.168.1.2:18431".into()],
            },
        };
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<RemoteState>(&json).unwrap(), state);
    }
}
