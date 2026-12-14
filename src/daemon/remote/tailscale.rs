//! Tailscale detection and (optional) `tailscale serve` HTTPS fronting.
//!
//! Detection runs `tailscale status --json` and reads `BackendState`,
//! `Self.TailscaleIPs`, `Self.DNSName` and `CertDomains`. When the CLI is
//! missing or fails, it falls back to scanning interfaces for Tailscale
//! addresses (100.64.0.0/10, fd7a:115c:a1e0::/48).
//!
//! HTTPS fronting only ever touches the `--https=443` mapping it created
//! itself: it refuses when 443 is already configured, removes only that
//! mapping on shutdown (`tailscale serve --https=443 off`), never runs
//! `tailscale serve reset` and never enables Funnel.

use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::netif;

/// How long to wait for `tailscale status` / `serve status`.
const STATUS_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to wait for `tailscale serve --bg …` / `… off`.
const SERVE_TIMEOUT: Duration = Duration::from_secs(20);

/// Where the Tailscale information came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    /// `tailscale status --json`.
    #[default]
    Cli,
    /// Interface scan fallback (no CLI); only addresses are known.
    Interfaces,
}

/// The parts of `tailscale status --json` remote access needs.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TailscaleStatus {
    /// `BackendState` (`Running`, `Stopped`, `NeedsLogin`, …).
    pub backend_state: String,
    /// This node's Tailscale addresses, IPv4 first.
    pub ips: Vec<IpAddr>,
    /// MagicDNS name without the trailing dot (`host.tailnet.ts.net`).
    pub dns_name: Option<String>,
    /// Domains this node can get TLS certificates for (empty when HTTPS
    /// certificates are not enabled in the tailnet).
    pub cert_domains: Vec<String>,
    /// Whether MagicDNS is enabled, when known.
    pub magic_dns_enabled: Option<bool>,
    /// Where this information came from.
    pub source: Source,
}

impl TailscaleStatus {
    /// Whether this node is up on a tailnet with at least one address.
    pub fn is_usable(&self) -> bool {
        !self.ips.is_empty()
            && match self.source {
                Source::Cli => self.backend_state == "Running",
                Source::Interfaces => true,
            }
    }

    /// The node's Tailscale IPv4 address, if any.
    pub fn ipv4(&self) -> Option<IpAddr> {
        self.ips.iter().copied().find(IpAddr::is_ipv4)
    }

    /// Whether `tailscale serve` can terminate HTTPS for this node (MagicDNS
    /// on and HTTPS certificates enabled for its name).
    pub fn https_certs_available(&self) -> bool {
        match &self.dns_name {
            Some(name) => self.cert_domains.iter().any(|d| d == name),
            None => false,
        }
    }

    /// `https://<MagicDNS name>`.
    pub fn https_url(&self) -> Option<String> {
        self.dns_name.as_ref().map(|n| format!("https://{}", n))
    }
}

/// Parse `tailscale status --json`.
pub fn parse_status_json(json: &str) -> Result<TailscaleStatus, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid JSON: {e}"))?;
    let backend_state = v
        .get("BackendState")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let self_node = v.get("Self").unwrap_or(&Value::Null);

    let ip_values = self_node
        .get("TailscaleIPs")
        .or_else(|| v.get("TailscaleIPs"))
        .and_then(Value::as_array);
    let mut ips: Vec<IpAddr> = ip_values
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .filter_map(|s| s.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    ips.sort_by_key(|ip| !ip.is_ipv4());

    let dns_name = self_node
        .get("DNSName")
        .and_then(Value::as_str)
        .map(|s| s.trim_end_matches('.').to_string())
        .filter(|s| !s.is_empty());
    let cert_domains = v
        .get("CertDomains")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim_end_matches('.').to_string())
                .collect()
        })
        .unwrap_or_default();
    let magic_dns_enabled = v
        .get("CurrentTailnet")
        .and_then(|t| t.get("MagicDNSEnabled"))
        .and_then(Value::as_bool);

    Ok(TailscaleStatus {
        backend_state,
        ips,
        dns_name,
        cert_domains,
        magic_dns_enabled,
        source: Source::Cli,
    })
}

/// Parsed `tailscale serve status --json` (an `ipn.ServeConfig`).
#[derive(Debug, Clone, Default)]
pub struct ServeStatus {
    raw: Value,
}

impl ServeStatus {
    /// Every ServeConfig in the document: the top-level (background) one
    /// plus any per-session `Foreground` ones.
    fn configs(&self) -> Vec<&Value> {
        let mut out = vec![&self.raw];
        if let Some(fg) = self.raw.get("Foreground").and_then(Value::as_object) {
            out.extend(fg.values());
        }
        out
    }

    /// Whether anything (HTTPS, TCP forward, Funnel, foreground session)
    /// already listens on port 443.
    pub fn port_443_in_use(&self) -> bool {
        self.configs().into_iter().any(|cfg| {
            let tcp = cfg
                .get("TCP")
                .and_then(Value::as_object)
                .is_some_and(|m| m.contains_key("443"));
            let web = cfg
                .get("Web")
                .and_then(Value::as_object)
                .is_some_and(|m| m.keys().any(|k| k.ends_with(":443")));
            tcp || web
        })
    }

    /// Whether Funnel is enabled for any host on port 443.
    pub fn funnel_on_443(&self) -> bool {
        self.configs().into_iter().any(|cfg| {
            cfg.get("AllowFunnel")
                .and_then(Value::as_object)
                .is_some_and(|m| {
                    m.iter()
                        .any(|(k, on)| k.ends_with(":443") && on.as_bool() == Some(true))
                })
        })
    }

    /// The proxy target of the `/` handler on `<host>:443`, if any.
    pub fn https_root_proxy(&self, host: &str) -> Option<String> {
        let key = format!("{host}:443");
        self.configs().into_iter().find_map(|cfg| {
            cfg.get("Web")?
                .get(&key)?
                .get("Handlers")?
                .get("/")?
                .get("Proxy")?
                .as_str()
                .map(str::to_string)
        })
    }

    /// Number of path handlers on `<host>:443`.
    pub fn https_handler_count(&self, host: &str) -> usize {
        let key = format!("{host}:443");
        self.configs()
            .into_iter()
            .filter_map(|cfg| cfg.get("Web")?.get(&key)?.get("Handlers")?.as_object())
            .map(|m| m.len())
            .sum()
    }

    /// Whether `<host>:443` `/` proxies to this daemon on `port` over
    /// loopback.
    pub fn https_proxies_to(&self, host: &str, port: u16) -> bool {
        self.https_root_proxy(host)
            .is_some_and(|target| is_loopback_target(&target, port))
    }
}

/// Whether a serve proxy target (`http://127.0.0.1:8080`, `localhost:8080`,
/// `8080`, …) points at loopback `port`.
pub fn is_loopback_target(target: &str, port: u16) -> bool {
    let rest = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https+insecure://"))
        .or_else(|| target.strip_prefix("https://"))
        .unwrap_or(target)
        .trim_end_matches('/');
    let port_s = port.to_string();
    if rest == port_s {
        return true;
    }
    match rest.rsplit_once(':') {
        Some((host, p)) => {
            p == port_s && matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
        }
        None => false,
    }
}

/// Parse `tailscale serve status --json` (`{}` when nothing is served).
pub fn parse_serve_status(json: &str) -> Result<ServeStatus, String> {
    let trimmed = json.trim();
    if trimmed.is_empty() {
        return Ok(ServeStatus::default());
    }
    let raw: Value = serde_json::from_str(trimmed).map_err(|e| format!("invalid JSON: {e}"))?;
    if !raw.is_object() {
        return Err("expected a JSON object".to_string());
    }
    Ok(ServeStatus { raw })
}

/// Locate the `tailscale` CLI: `$PATH`, then the macOS app bundle.
pub fn find_cli() -> Option<PathBuf> {
    let exe = if cfg!(windows) {
        "tailscale.exe"
    } else {
        "tailscale"
    };
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let candidate = dir.join(exe);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let fallbacks: &[&str] = if cfg!(target_os = "macos") {
        &["/Applications/Tailscale.app/Contents/MacOS/Tailscale"]
    } else if cfg!(windows) {
        &["C:\\Program Files\\Tailscale\\tailscale.exe"]
    } else {
        &[]
    };
    fallbacks
        .iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.is_file())
}

/// Run a command with stdin closed, capturing output, killing it after
/// `timeout` (so an interactive prompt can never hang the daemon).
fn run_with_timeout(mut cmd: Command, timeout: Duration) -> Result<Output, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Drain pipes on threads: `status --json` on a large tailnet easily
    // exceeds the pipe buffer.
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let err_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(Output {
        status,
        stdout: out_t.join().unwrap_or_default(),
        stderr: err_t.join().unwrap_or_default(),
    })
}

fn run_cli(cli: &PathBuf, args: &[&str], timeout: Duration) -> Result<Output, String> {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    run_with_timeout(cmd, timeout)
}

fn stderr_text(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if err.is_empty() {
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    } else {
        err
    }
}

/// `tailscale status --json` via the CLI.
pub fn status_from_cli() -> Result<TailscaleStatus, String> {
    let cli = find_cli().ok_or("tailscale CLI not found")?;
    let out = run_cli(&cli, &["status", "--json"], STATUS_TIMEOUT)?;
    // `status` exits non-zero when stopped/logged out but still prints JSON.
    let stdout = String::from_utf8_lossy(&out.stdout);
    if stdout.trim_start().starts_with('{') {
        return parse_status_json(&stdout);
    }
    Err(format!("tailscale status failed: {}", stderr_text(&out)))
}

/// Detect Tailscale: the CLI first, then an interface scan.
///
/// Returns `None` when neither finds anything.
pub fn detect() -> Option<TailscaleStatus> {
    if let Ok(status) = status_from_cli() {
        return Some(status);
    }
    let ips = netif::tailscale_addrs(&netif::scan());
    (!ips.is_empty()).then(|| TailscaleStatus {
        backend_state: "Unknown (interface scan)".to_string(),
        ips,
        source: Source::Interfaces,
        ..Default::default()
    })
}

/// `tailscale serve status --json` via the CLI.
pub fn serve_status() -> Result<ServeStatus, String> {
    let cli = find_cli().ok_or("tailscale CLI not found")?;
    let out = run_cli(&cli, &["serve", "status", "--json"], STATUS_TIMEOUT)?;
    if !out.status.success() {
        return Err(format!(
            "tailscale serve status failed: {}",
            stderr_text(&out)
        ));
    }
    parse_serve_status(&String::from_utf8_lossy(&out.stdout))
}

/// Result of [`enable_https`].
#[derive(Debug)]
pub enum HttpsServe {
    /// mullama created the `--https=443` mapping and must remove it on exit.
    Created(HttpsServeGuard),
    /// 443 already proxies to this daemon (configured by the user); it is
    /// used but left alone on exit.
    Existing {
        /// `https://<MagicDNS name>`.
        url: String,
    },
}

impl HttpsServe {
    /// The HTTPS base URL.
    pub fn url(&self) -> &str {
        match self {
            HttpsServe::Created(guard) => &guard.url,
            HttpsServe::Existing { url } => url,
        }
    }
}

/// A `tailscale serve --https=443` mapping created by mullama.
#[derive(Debug)]
pub struct HttpsServeGuard {
    cli: PathBuf,
    host: String,
    port: u16,
    /// `https://<MagicDNS name>`.
    pub url: String,
}

impl HttpsServeGuard {
    /// Remove the mapping (`tailscale serve --https=443 off`), but only if it
    /// still proxies to this daemon. Never `serve reset`.
    pub fn remove(&self) -> Result<(), String> {
        let status = serve_status()?;
        if !status.https_proxies_to(&self.host, self.port) {
            return Err(format!(
                "left the tailscale serve config alone: https://{}:443 no longer points at this daemon",
                self.host
            ));
        }
        if status.https_handler_count(&self.host) > 1 {
            return Err(format!(
                "left the tailscale serve config alone: https://{}:443 has handlers mullama did \
                 not create; remove mullama's with `tailscale serve --https=443 --set-path=/ off`",
                self.host
            ));
        }
        let out = run_cli(&self.cli, &["serve", "--https=443", "off"], SERVE_TIMEOUT)?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "`tailscale serve --https=443 off` failed: {}",
                stderr_text(&out)
            ))
        }
    }
}

/// Outcome of [`check_https`].
#[derive(Debug, Clone)]
pub struct HttpsCheck {
    cli: PathBuf,
    host: String,
    /// `https://<MagicDNS name>`.
    pub url: String,
    /// 443 already proxies to this daemon (nothing to create).
    pub already_ours: bool,
}

/// Check, without changing anything, whether [`enable_https`] can front
/// `http://127.0.0.1:<port>`: CLI present, node running with a MagicDNS
/// name, HTTPS certificates enabled, and port 443 free (or already ours).
pub fn check_https(status: &TailscaleStatus, port: u16) -> Result<HttpsCheck, String> {
    let cli = find_cli()
        .ok_or("--tailscale-https needs the `tailscale` CLI, which was not found on PATH")?;
    if status.source != Source::Cli || !status.is_usable() {
        return Err("Tailscale is not running on this machine".to_string());
    }
    let host = status.dns_name.clone().ok_or(
        "this node has no MagicDNS name; enable MagicDNS in the Tailscale admin console (DNS page)",
    )?;
    if !status.https_certs_available() {
        return Err(format!(
            "HTTPS certificates are not enabled for this tailnet, so `tailscale serve` cannot \
             terminate TLS for {host}.\n  Enable them in the Tailscale admin console: DNS -> \
             HTTPS Certificates (https://login.tailscale.com/admin/dns), then restart mullama.\n  \
             Plain http://<tailscale-ip>:{port} keeps working without it (WireGuard already \
             encrypts tailnet traffic)."
        ));
    }
    let url = format!("https://{host}");
    let current = serve_status()?;
    if current.https_proxies_to(&host, port) {
        return Ok(HttpsCheck {
            cli,
            host,
            url,
            already_ours: true,
        });
    }
    if current.port_443_in_use() {
        return Err(format!(
            "port 443 is already configured in `tailscale serve` (see `tailscale serve status`); \
             mullama will not touch it. Either free it, or front mullama yourself with \
             `tailscale serve --bg --https=<port> http://127.0.0.1:{port}`."
        ));
    }
    Ok(HttpsCheck {
        cli,
        host,
        url,
        already_ours: false,
    })
}

/// Front `http://127.0.0.1:<port>` with HTTPS on the node's MagicDNS name via
/// `tailscale serve --bg --https=443`.
///
/// Refuses (with an explanation) when HTTPS certificates are not enabled in
/// the tailnet, or when port 443 is already configured for something else.
pub fn enable_https(status: &TailscaleStatus, port: u16) -> Result<HttpsServe, String> {
    let HttpsCheck {
        cli,
        host,
        url,
        already_ours,
    } = check_https(status, port)?;
    if already_ours {
        return Ok(HttpsServe::Existing { url });
    }

    let target = format!("http://127.0.0.1:{port}");
    let out = run_cli(
        &cli,
        &["serve", "--bg", "--https=443", &target],
        SERVE_TIMEOUT,
    )
    .map_err(|e| {
        format!(
            "`tailscale serve` did not finish ({e}); it may be waiting for Serve to be enabled \
             for your tailnet - run `tailscale serve --bg --https=443 {target}` once by hand to \
             see the prompt"
        )
    })?;
    if !out.status.success() {
        let err = stderr_text(&out);
        let hint = if (err.contains("Access denied") || err.contains("permission"))
            && !err.contains("--operator")
        {
            "\n  On Linux, allow your user to manage serve: sudo tailscale set --operator=$USER"
        } else {
            ""
        };
        return Err(format!("`tailscale serve` failed: {err}{hint}"));
    }
    Ok(HttpsServe::Created(HttpsServeGuard {
        cli,
        host,
        port,
        url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS_RUNNING: &str = r#"{
      "Version": "1.104.7-t1234567-gabcdef",
      "TUN": true,
      "BackendState": "Running",
      "HaveNodeKey": true,
      "AuthURL": "",
      "TailscaleIPs": ["100.101.102.103", "fd7a:115c:a1e0::1234:5678"],
      "Self": {
        "ID": "nExample",
        "HostName": "devbox",
        "DNSName": "devbox.example-tailnet.ts.net.",
        "OS": "linux",
        "TailscaleIPs": ["fd7a:115c:a1e0::1234:5678", "100.101.102.103"],
        "Online": true
      },
      "Health": [],
      "MagicDNSSuffix": "example-tailnet.ts.net",
      "CurrentTailnet": {
        "Name": "user@example.com",
        "MagicDNSSuffix": "example-tailnet.ts.net",
        "MagicDNSEnabled": true
      },
      "CertDomains": ["devbox.example-tailnet.ts.net"],
      "Peer": {}
    }"#;

    const STATUS_STOPPED: &str = r#"{
      "BackendState": "Stopped",
      "TailscaleIPs": null,
      "Self": {"DNSName": "", "TailscaleIPs": null},
      "CertDomains": null
    }"#;

    const STATUS_NO_CERTS: &str = r#"{
      "BackendState": "Running",
      "Self": {"DNSName": "devbox.example-tailnet.ts.net.", "TailscaleIPs": ["100.101.102.103"]},
      "CurrentTailnet": {"MagicDNSEnabled": true}
    }"#;

    #[test]
    fn parses_running_status() {
        let s = parse_status_json(STATUS_RUNNING).unwrap();
        assert_eq!(s.backend_state, "Running");
        assert!(s.is_usable());
        assert_eq!(
            s.ips,
            vec![
                "100.101.102.103".parse::<IpAddr>().unwrap(),
                "fd7a:115c:a1e0::1234:5678".parse().unwrap()
            ]
        );
        assert_eq!(s.ipv4(), Some("100.101.102.103".parse().unwrap()));
        assert_eq!(s.dns_name.as_deref(), Some("devbox.example-tailnet.ts.net"));
        assert_eq!(s.magic_dns_enabled, Some(true));
        assert!(s.https_certs_available());
        assert_eq!(
            s.https_url().as_deref(),
            Some("https://devbox.example-tailnet.ts.net")
        );
    }

    #[test]
    fn parses_stopped_and_certless_status() {
        let s = parse_status_json(STATUS_STOPPED).unwrap();
        assert_eq!(s.backend_state, "Stopped");
        assert!(!s.is_usable());
        assert!(s.ips.is_empty());
        assert_eq!(s.dns_name, None);

        let s = parse_status_json(STATUS_NO_CERTS).unwrap();
        assert!(s.is_usable());
        assert!(!s.https_certs_available());

        assert!(parse_status_json("not json").is_err());
    }

    #[test]
    fn interface_fallback_is_usable_with_addresses() {
        let s = TailscaleStatus {
            ips: vec!["100.101.102.103".parse().unwrap()],
            source: Source::Interfaces,
            ..Default::default()
        };
        assert!(s.is_usable());
        assert!(!s.https_certs_available());
    }

    #[test]
    fn empty_serve_status_frees_443() {
        let s = parse_serve_status("{}").unwrap();
        assert!(!s.port_443_in_use());
        assert!(!s.funnel_on_443());
        assert_eq!(s.https_root_proxy("devbox.example-tailnet.ts.net"), None);
        assert!(!parse_serve_status("").unwrap().port_443_in_use());
        assert!(parse_serve_status("[]").is_err());
    }

    #[test]
    fn serve_status_detects_our_mapping() {
        let json = r#"{
          "TCP": {"443": {"HTTPS": true}},
          "Web": {"devbox.example-tailnet.ts.net:443": {
            "Handlers": {"/": {"Proxy": "http://127.0.0.1:18431"}}
          }}
        }"#;
        let s = parse_serve_status(json).unwrap();
        assert!(s.port_443_in_use());
        assert!(!s.funnel_on_443());
        assert!(s.https_proxies_to("devbox.example-tailnet.ts.net", 18431));
        assert!(!s.https_proxies_to("devbox.example-tailnet.ts.net", 8080));
        assert!(!s.https_proxies_to("other.example-tailnet.ts.net", 18431));
        assert_eq!(s.https_handler_count("devbox.example-tailnet.ts.net"), 1);
        assert_eq!(s.https_handler_count("other.example-tailnet.ts.net"), 0);
    }

    #[test]
    fn serve_status_detects_foreign_443_and_funnel() {
        let tcp_forward = r#"{"TCP": {"443": {"TCPForward": "127.0.0.1:5432"}}}"#;
        assert!(parse_serve_status(tcp_forward).unwrap().port_443_in_use());

        let funnel = r#"{
          "TCP": {"443": {"HTTPS": true}},
          "Web": {"devbox.example-tailnet.ts.net:443": {"Handlers": {"/": {"Path": "/srv/www"}}}},
          "AllowFunnel": {"devbox.example-tailnet.ts.net:443": true}
        }"#;
        let s = parse_serve_status(funnel).unwrap();
        assert!(s.port_443_in_use());
        assert!(s.funnel_on_443());
        assert!(!s.https_proxies_to("devbox.example-tailnet.ts.net", 18431));

        let other_port = r#"{"TCP": {"8443": {"HTTPS": true}},
          "Web": {"devbox.example-tailnet.ts.net:8443": {"Handlers": {"/": {"Proxy": "http://127.0.0.1:3000"}}}}}"#;
        assert!(!parse_serve_status(other_port).unwrap().port_443_in_use());

        let foreground = r#"{"Foreground": {"session1": {"TCP": {"443": {"HTTPS": true}}}}}"#;
        assert!(parse_serve_status(foreground).unwrap().port_443_in_use());
    }

    #[test]
    fn loopback_targets() {
        assert!(is_loopback_target("http://127.0.0.1:18431", 18431));
        assert!(is_loopback_target("http://localhost:18431/", 18431));
        assert!(is_loopback_target("18431", 18431));
        assert!(!is_loopback_target("http://127.0.0.1:18432", 18431));
        assert!(!is_loopback_target("http://192.168.1.2:18431", 18431));
    }
}
