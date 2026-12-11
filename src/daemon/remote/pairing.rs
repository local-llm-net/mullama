//! Pairing URI (shared spec v1, also implemented by clowd and the mobile app).
//!
//! ```text
//! localllm://pair?v=1&kind=mullama&name=<name>&token=<token>&u=<url>&u=<url>…
//! ```
//!
//! `u` is repeated, ordered by preference: LAN URL(s), then the Tailscale
//! MagicDNS HTTPS URL (when `tailscale serve` fronts this daemon), then the
//! Tailscale IP URL. Base URLs carry no trailing slash and no `/v1`.

use std::net::{IpAddr, Ipv4Addr};

use serde::{Deserialize, Serialize};

/// Pairing spec version written into `v=`.
pub const PAIRING_VERSION: u32 = 1;

/// The `kind` this server reports in pairing URIs, mDNS TXT and `/health`.
pub const KIND: &str = "mullama";

/// URI scheme and path of a pairing link.
pub const PAIRING_PREFIX: &str = "localllm://pair?";

/// Everything a client needs to connect to this server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pairing {
    /// Human-readable server name (the hostname by default).
    pub name: String,
    /// Bearer token for `Authorization: Bearer <token>`.
    pub token: String,
    /// Base URLs, most preferred first.
    pub urls: Vec<String>,
}

impl Pairing {
    /// Render the `localllm://pair?…` URI.
    pub fn to_uri(&self) -> String {
        let mut uri = format!(
            "{}v={}&kind={}&name={}&token={}",
            PAIRING_PREFIX,
            PAIRING_VERSION,
            KIND,
            urlencoding::encode(&self.name),
            urlencoding::encode(&self.token),
        );
        for url in &self.urls {
            uri.push_str("&u=");
            uri.push_str(&urlencoding::encode(url));
        }
        uri
    }

    /// Parse a pairing URI (any `kind`); unknown parameters are ignored.
    pub fn parse(uri: &str) -> Result<Self, String> {
        let query = uri
            .strip_prefix(PAIRING_PREFIX)
            .ok_or_else(|| format!("not a pairing URI (expected {PAIRING_PREFIX}…)"))?;
        let mut version = None;
        let mut name = None;
        let mut token = None;
        let mut urls = Vec::new();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = urlencoding::decode(&value.replace('+', " "))
                .map_err(|e| format!("bad encoding in '{key}': {e}"))?
                .into_owned();
            match key {
                "v" => version = Some(value),
                "name" => name = Some(value),
                "token" => token = Some(value),
                "u" => urls.push(value),
                _ => {}
            }
        }
        if version.as_deref() != Some("1") {
            return Err(format!(
                "unsupported pairing version {:?}",
                version.unwrap_or_default()
            ));
        }
        Ok(Self {
            name: name.ok_or("missing name")?,
            token: token.filter(|t| !t.is_empty()).ok_or("missing token")?,
            urls,
        })
    }
}

/// Normalize a base URL: no trailing slash and no trailing `/v1`.
pub fn normalize_base_url(url: &str) -> String {
    let mut url = url.trim().trim_end_matches('/');
    if let Some(stripped) = url.strip_suffix("/v1") {
        url = stripped.trim_end_matches('/');
    }
    url.to_string()
}

/// `http://<ip>:<port>`, bracketing IPv6 addresses.
pub fn http_url(ip: IpAddr, port: u16) -> String {
    match ip {
        IpAddr::V4(v4) => format!("http://{}:{}", v4, port),
        IpAddr::V6(v6) => format!("http://[{}]:{}", v6, port),
    }
}

/// Build the ordered, de-duplicated `u` list.
///
/// Order: LAN URLs, Tailscale HTTPS URL, Tailscale IP URL (IPv4 preferred;
/// IPv6 only when the node has no IPv4 address).
pub fn ordered_urls(
    lan_ips: &[Ipv4Addr],
    port: u16,
    tailscale_https: Option<&str>,
    tailscale_ips: &[IpAddr],
) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut push = |url: String| {
        let url = normalize_base_url(&url);
        if !url.is_empty() && !urls.contains(&url) {
            urls.push(url);
        }
    };
    for ip in lan_ips {
        push(http_url(IpAddr::V4(*ip), port));
    }
    if let Some(https) = tailscale_https {
        push(https.to_string());
    }
    let ts_ip = tailscale_ips
        .iter()
        .find(|ip| ip.is_ipv4())
        .or_else(|| tailscale_ips.first());
    if let Some(ip) = ts_ip {
        push(http_url(*ip, port));
    }
    urls
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Pairing {
        Pairing {
            name: "Dev Box (home)".into(),
            token: "AbC-123_xyz".into(),
            urls: vec![
                "http://192.168.1.20:8080".into(),
                "https://devbox.example-tailnet.ts.net".into(),
                "http://100.101.102.103:8080".into(),
            ],
        }
    }

    #[test]
    fn uri_encodes_fields_in_spec_order() {
        assert_eq!(
            sample().to_uri(),
            "localllm://pair?v=1&kind=mullama&name=Dev%20Box%20%28home%29&token=AbC-123_xyz\
             &u=http%3A%2F%2F192.168.1.20%3A8080\
             &u=https%3A%2F%2Fdevbox.example-tailnet.ts.net\
             &u=http%3A%2F%2F100.101.102.103%3A8080"
        );
    }

    #[test]
    fn uri_round_trips() {
        let p = sample();
        assert_eq!(Pairing::parse(&p.to_uri()).unwrap(), p);
        let odd = Pairing {
            name: "naïve & co=1".into(),
            token: "t".into(),
            urls: vec!["http://[fd7a:115c:a1e0::1]:9".into()],
        };
        assert_eq!(Pairing::parse(&odd.to_uri()).unwrap(), odd);
    }

    #[test]
    fn parse_rejects_bad_input() {
        assert!(Pairing::parse("https://example.com").is_err());
        assert!(Pairing::parse("localllm://pair?v=2&name=a&token=b").is_err());
        assert!(Pairing::parse("localllm://pair?v=1&name=a").is_err());
        assert!(Pairing::parse("localllm://pair?v=1&name=a&token=").is_err());
    }

    #[test]
    fn urls_are_ordered_lan_https_tailscale_ip() {
        let urls = ordered_urls(
            &["192.168.1.20".parse().unwrap(), "10.0.0.5".parse().unwrap()],
            18431,
            Some("https://devbox.example-tailnet.ts.net/"),
            &[
                "fd7a:115c:a1e0::1".parse().unwrap(),
                "100.101.102.103".parse().unwrap(),
            ],
        );
        assert_eq!(
            urls,
            vec![
                "http://192.168.1.20:18431",
                "http://10.0.0.5:18431",
                "https://devbox.example-tailnet.ts.net",
                "http://100.101.102.103:18431",
            ]
        );
    }

    #[test]
    fn urls_handle_missing_parts_and_ipv6_only_tailscale() {
        assert!(ordered_urls(&[], 1, None, &[]).is_empty());
        assert_eq!(
            ordered_urls(&[], 8080, None, &["fd7a:115c:a1e0::1".parse().unwrap()]),
            vec!["http://[fd7a:115c:a1e0::1]:8080"]
        );
        let dup: Ipv4Addr = "192.168.1.2".parse().unwrap();
        assert_eq!(ordered_urls(&[dup, dup], 80, None, &[]).len(), 1);
    }

    #[test]
    fn base_urls_are_normalized() {
        assert_eq!(normalize_base_url("http://h:1/"), "http://h:1");
        assert_eq!(normalize_base_url("http://h:1/v1"), "http://h:1");
        assert_eq!(normalize_base_url("http://h:1/v1/"), "http://h:1");
        assert_eq!(normalize_base_url("https://h.ts.net"), "https://h.ts.net");
    }
}
