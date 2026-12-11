//! `mullama serve --lan / --tailscale` and `mullama remote …` (beta).

use std::io::IsTerminal;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use mullama::daemon::remote::{
    self, mdns, netif, pairing, qr, tailscale, token, Pairing, RemoteState,
};

use crate::args::RemoteAction;

/// Remote-access flags of `mullama serve`.
#[derive(Debug, Clone, Default)]
pub(crate) struct RemoteOptions {
    pub lan: bool,
    pub tailscale: bool,
    pub tailscale_https: bool,
    pub name: Option<String>,
    pub no_mdns: bool,
}

impl RemoteOptions {
    pub fn enabled(&self) -> bool {
        self.lan || self.tailscale || self.tailscale_https
    }
}

/// Where the bearer token came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TokenSource {
    /// `--api-key` / `MULLAMA_API_KEY`.
    Provided,
    /// The persisted token file (just created when `true`).
    File { created: bool },
}

/// Everything decided before the listeners are bound.
#[derive(Debug)]
pub(crate) struct RemotePlan {
    pub opts: RemoteOptions,
    pub port: u16,
    pub name: String,
    pub token: String,
    pub token_source: TokenSource,
    /// Addresses to bind, in order.
    pub binds: Vec<SocketAddr>,
    /// Address reported as the daemon's HTTP address.
    pub display_addr: String,
    pub lan_ips: Vec<(String, Ipv4Addr)>,
    pub tailscale: Option<tailscale::TailscaleStatus>,
}

/// Validate flags, resolve the token and work out what to bind, before any
/// model is loaded (so mistakes fail fast).
pub(crate) fn plan(
    opts: RemoteOptions,
    port: u16,
    provided_key: Option<String>,
) -> Result<RemotePlan, String> {
    let mut opts = opts;
    if opts.tailscale_https {
        opts.tailscale = true;
    }
    if port == 0 {
        return Err("remote access needs the HTTP API; drop --http-port 0".to_string());
    }

    let (token, token_source) = match provided_key {
        Some(key) => {
            if key.len() < token::MIN_RECOMMENDED_TOKEN_LEN {
                eprintln!(
                    "Warning: the API key is shorter than {} characters; for remote access \
                     prefer the generated token (omit --api-key / MULLAMA_API_KEY).",
                    token::MIN_RECOMMENDED_TOKEN_LEN
                );
            }
            (key, TokenSource::Provided)
        }
        None => {
            let path = token::token_path();
            let (t, created) = token::load_or_create_token(&path).map_err(|e| {
                format!(
                    "refusing to listen beyond localhost without a token: could not read or \
                     create {}: {}",
                    path.display(),
                    e
                )
            })?;
            (t, TokenSource::File { created })
        }
    };

    // Tailscale: required with --tailscale, opportunistic with --lan (the
    // 0.0.0.0 listener is reachable on the tailnet too).
    let ts = tailscale::detect().filter(tailscale::TailscaleStatus::is_usable);
    if opts.tailscale && ts.is_none() {
        let state = tailscale::status_from_cli()
            .map(|s| format!("BackendState={}", s.backend_state))
            .unwrap_or_else(|e| e);
        return Err(format!(
            "--tailscale: Tailscale is not up on this machine ({state}).\n  Start it with \
             `tailscale up`, or use --lan only."
        ));
    }
    if opts.tailscale_https {
        let status = ts.as_ref().expect("checked above");
        tailscale::check_https(status, port).map_err(|e| format!("--tailscale-https: {e}"))?;
    }

    let lan_ips = if opts.lan {
        netif::lan_ipv4_addrs()
    } else {
        Vec::new()
    };
    if opts.lan && lan_ips.is_empty() {
        eprintln!("Warning: --lan found no private LAN IPv4 address; listening on 0.0.0.0 anyway.");
    }

    let (binds, display_addr) = if opts.lan {
        (
            vec![SocketAddr::from((Ipv4Addr::UNSPECIFIED, port))],
            "0.0.0.0".to_string(),
        )
    } else {
        let status = ts.as_ref().expect("tailscale-only mode has a status");
        let mut binds = vec![SocketAddr::from((Ipv4Addr::LOCALHOST, port))];
        binds.extend(status.ips.iter().map(|ip| SocketAddr::new(*ip, port)));
        let display = status
            .ipv4()
            .or_else(|| status.ips.first().copied())
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        (binds, display)
    };

    let name = opts
        .name
        .clone()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(remote::hostname);

    Ok(RemotePlan {
        opts,
        port,
        name,
        token,
        token_source,
        binds,
        display_addr,
        lan_ips,
        tailscale: ts,
    })
}

/// Bind every planned address. The first (primary) bind must succeed; extra
/// IPv6 Tailscale binds are best effort.
pub(crate) async fn bind_all(plan: &RemotePlan) -> Result<Vec<tokio::net::TcpListener>, String> {
    let mut listeners = Vec::new();
    for addr in &plan.binds {
        match tokio::net::TcpListener::bind(addr).await {
            Ok(l) => listeners.push(l),
            Err(e) if addr.is_ipv6() && !listeners.is_empty() => {
                eprintln!("Warning: could not listen on {}: {} (continuing)", addr, e);
            }
            Err(e) => {
                return Err(format!("failed to bind HTTP listener at {}: {}", addr, e));
            }
        }
    }
    Ok(listeners)
}

/// Things to undo on shutdown.
pub(crate) struct RemoteSession {
    mdns: Option<mdns::MdnsAdvertiser>,
    https: Option<tailscale::HttpsServe>,
    pid: u32,
}

impl RemoteSession {
    /// Start mDNS / `tailscale serve`, record the state and print the banner.
    pub fn start(plan: &RemotePlan) -> Result<Self, String> {
        let https = if plan.opts.tailscale_https {
            let status = plan.tailscale.as_ref().expect("checked in plan");
            Some(
                tailscale::enable_https(status, plan.port)
                    .map_err(|e| format!("--tailscale-https: {e}"))?,
            )
        } else {
            None
        };

        let lan_v4: Vec<Ipv4Addr> = plan.lan_ips.iter().map(|(_, ip)| *ip).collect();
        let mut mdns_status = None;
        let mdns = if plan.opts.lan && !plan.opts.no_mdns && !lan_v4.is_empty() {
            match mdns::advertise(&plan.name, plan.port, &lan_v4, false) {
                Ok(adv) => {
                    mdns_status = Some(Ok(adv.fullname().to_string()));
                    Some(adv)
                }
                Err(e) => {
                    mdns_status = Some(Err(e));
                    None
                }
            }
        } else {
            None
        };

        let ts_ips: Vec<IpAddr> = plan
            .tailscale
            .as_ref()
            .map(|s| s.ips.clone())
            .unwrap_or_default();
        let urls =
            pairing::ordered_urls(&lan_v4, plan.port, https.as_ref().map(|h| h.url()), &ts_ips);
        let pairing = Pairing {
            name: plan.name.clone(),
            token: plan.token.clone(),
            urls,
        };

        let pid = std::process::id();
        let state = RemoteState {
            pid,
            port: plan.port,
            lan: plan.opts.lan,
            tailscale: plan.opts.tailscale,
            pairing: pairing.clone(),
        };
        if let Err(e) = state.save() {
            eprintln!(
                "Warning: could not record remote state for `mullama remote pair`: {}",
                e
            );
        }

        print_banner(plan, &pairing, https.as_ref(), mdns_status.as_ref());
        Ok(Self { mdns, https, pid })
    }

    /// Undo everything `start` did.
    pub fn shutdown(self) {
        if let Some(adv) = self.mdns {
            adv.shutdown();
        }
        if let Some(tailscale::HttpsServe::Created(guard)) = self.https {
            match guard.remove() {
                Ok(()) => println!("Removed tailscale serve mapping {}", guard.url),
                Err(e) => eprintln!("Warning: {}", e),
            }
        }
        RemoteState::remove_if_owned(self.pid);
    }
}

fn use_ansi() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn style(ansi: bool, code: &str, text: &str) -> String {
    if ansi {
        format!("\x1b[{}m{}\x1b[0m", code, text)
    } else {
        text.to_string()
    }
}

fn print_banner(
    plan: &RemotePlan,
    pairing: &Pairing,
    https: Option<&tailscale::HttpsServe>,
    mdns_status: Option<&Result<String, String>>,
) {
    let ansi = use_ansi();
    println!();
    println!("{}", style(ansi, "1;36", "Remote access (beta)"));
    println!("  Name:       {}", plan.name);
    let port = plan.port;
    for (i, (iface, ip)) in plan.lan_ips.iter().enumerate() {
        let label = if i == 0 { "LAN:" } else { "" };
        println!("  {:<11} http://{}:{}  ({})", label, ip, port, iface);
    }
    if let Some(ts) = &plan.tailscale {
        let mut first = true;
        let mut label = || {
            if std::mem::take(&mut first) {
                "Tailscale:"
            } else {
                ""
            }
        };
        if let Some(h) = https {
            let how = match h {
                tailscale::HttpsServe::Created(_) => "tailscale serve, removed on exit",
                tailscale::HttpsServe::Existing { .. } => "existing tailscale serve",
            };
            println!("  {:<11} {}  ({})", label(), h.url(), how);
        }
        if let Some(ip) = ts.ipv4().or_else(|| ts.ips.first().copied()) {
            println!("  {:<11} {}", label(), pairing::http_url(ip, port));
        }
        if https.is_none() {
            if let Some(dns) = &ts.dns_name {
                println!("  {:<11} (https://{} with --tailscale-https)", "", dns);
            }
        }
    }
    match mdns_status {
        Some(Ok(_)) => println!(
            "  mDNS:       advertising {} as \"{}\"",
            mdns::SERVICE_TYPE.trim_end_matches(".local."),
            plan.name
        ),
        Some(Err(e)) => println!("  mDNS:       not advertised ({})", e),
        None if plan.opts.lan && plan.opts.no_mdns => println!("  mDNS:       off (--no-mdns)"),
        None => {}
    }
    match plan.token_source {
        TokenSource::Provided => println!("  Token:      from --api-key / MULLAMA_API_KEY"),
        TokenSource::File { created } => {
            println!(
                "  Token:      {} ({})",
                token::token_path().display(),
                if created { "new" } else { "persisted" }
            );
            println!("              rotate with: mullama remote token --regenerate");
        }
    }
    if plan.opts.lan {
        for line in [
            "  Warning:    LAN access is plain HTTP: prompts, replies and the token",
            "              are unencrypted on this network. Prefer --tailscale.",
        ] {
            println!("{}", style(ansi, "33", line));
        }
    }
    println!();
    print_pairing(pairing, ansi);
}

/// Print the QR code and the pairing link.
pub(crate) fn print_pairing(pairing: &Pairing, ansi: bool) {
    let uri = pairing.to_uri();
    println!("  Scan with the mobile companion app to pair:");
    println!();
    match qr::render(&uri, ansi) {
        Ok(code) => {
            for line in code.lines() {
                println!("  {}", line);
            }
        }
        Err(e) => println!("  (QR code unavailable: {})", e),
    }
    println!();
    println!("  Pairing link (contains the token - share it like a password):");
    println!("  {}", uri);
    println!();
}

fn apply_data_dir(data_dir: Option<PathBuf>) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(dir) = data_dir {
        std::fs::create_dir_all(&dir)?;
        let dir = dir.canonicalize().unwrap_or(dir);
        std::env::set_var(mullama::paths::HOME_ENV, &dir);
    }
    Ok(())
}

/// `mullama remote …`
pub(crate) async fn handle_remote_action(
    action: RemoteAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        RemoteAction::Token {
            regenerate,
            data_dir,
        } => {
            apply_data_dir(data_dir)?;
            let path = token::token_path();
            if regenerate {
                let t = token::regenerate_token(&path)?;
                println!("{}", t);
                eprintln!("New token written to {}.", path.display());
                eprintln!(
                    "Restart `mullama serve --lan/--tailscale` to use it, then pair your devices again."
                );
            } else {
                let (t, created) = token::load_or_create_token(&path)?;
                println!("{}", t);
                if created {
                    eprintln!("Created a new token at {}.", path.display());
                } else {
                    eprintln!("Token file: {}", path.display());
                }
            }
        }
        RemoteAction::Pair { json, data_dir } => {
            apply_data_dir(data_dir)?;
            let state = RemoteState::load().ok_or_else(|| {
                format!(
                    "no running `mullama serve --lan/--tailscale` found (no {}).",
                    RemoteState::path().display()
                )
            })?;
            if !server_is_up(state.port).await {
                return Err(format!(
                    "the server recorded in {} (pid {}, port {}) is not answering; start it \
                     with `mullama serve --lan` or `--tailscale`.",
                    RemoteState::path().display(),
                    state.pid,
                    state.port
                )
                .into());
            }
            if json {
                let out = serde_json::json!({
                    "uri": state.pairing.to_uri(),
                    "name": state.pairing.name,
                    "urls": state.pairing.urls,
                });
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("Remote access (beta): {}", state.pairing.name);
                for url in &state.pairing.urls {
                    println!("  {}", url);
                }
                println!();
                print_pairing(&state.pairing, use_ansi());
            }
        }
    }
    Ok(())
}

/// Whether a mullama server answers `/health` on loopback `port`.
async fn server_is_up(port: u16) -> bool {
    let url = format!("http://127.0.0.1:{}/health", port);
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    match client.get(&url).send().await {
        Ok(resp) if resp.status().is_success() => resp
            .json::<serde_json::Value>()
            .await
            .map(|v| v["kind"] == pairing::KIND)
            .unwrap_or(false),
        _ => false,
    }
}
