//! mDNS / DNS-SD advertisement of `_localllm._tcp` on the LAN.
//!
//! TXT records carry only non-secret metadata (`v`, `kind`, `name`, `tls`);
//! the token is never advertised.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};

use super::pairing::{KIND, PAIRING_VERSION};

/// DNS-SD service type (fully qualified).
pub const SERVICE_TYPE: &str = "_localllm._tcp.local.";

/// TXT values are limited to 255 bytes including the key.
const MAX_TXT_VALUE: usize = 200;

/// The TXT properties for this server (spec v1). Never includes the token.
pub fn txt_properties(name: &str, tls: bool) -> Vec<(String, String)> {
    let mut name = name.to_string();
    if name.len() > MAX_TXT_VALUE {
        let mut cut = MAX_TXT_VALUE;
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        name.truncate(cut);
    }
    vec![
        ("v".to_string(), PAIRING_VERSION.to_string()),
        ("kind".to_string(), KIND.to_string()),
        ("name".to_string(), name),
        ("tls".to_string(), if tls { "1" } else { "0" }.to_string()),
    ]
}

/// A DNS-SD host label derived from the display name (`<label>.local.`).
pub fn host_label(name: &str) -> String {
    let label: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let label = label.trim_matches('-');
    if label.is_empty() {
        "mullama".to_string()
    } else {
        label.chars().take(63).collect()
    }
}

/// The SRV target host label: [`host_label`] plus a `-mullama` suffix, so it
/// never collides with the `<hostname>.local` record the OS responder
/// (Avahi, Bonjour) already publishes (which would force a rename).
pub fn service_host_label(name: &str) -> String {
    let label = host_label(name);
    if label.ends_with("mullama") {
        return label;
    }
    let base: String = label.chars().take(63 - "-mullama".len()).collect();
    format!("{}-mullama", base.trim_end_matches('-'))
}

/// A running advertisement; dropping it without [`MdnsAdvertiser::shutdown`]
/// stops the responder without sending goodbye packets.
pub struct MdnsAdvertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl std::fmt::Debug for MdnsAdvertiser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MdnsAdvertiser")
            .field("fullname", &self.fullname)
            .finish()
    }
}

impl MdnsAdvertiser {
    /// The advertised instance's full DNS-SD name.
    pub fn fullname(&self) -> &str {
        &self.fullname
    }

    /// Unregister (sending goodbye packets) and stop the responder.
    pub fn shutdown(self) {
        if let Ok(rx) = self.daemon.unregister(&self.fullname) {
            let _ = rx.recv_timeout(Duration::from_secs(1));
        }
        if let Ok(rx) = self.daemon.shutdown() {
            let _ = rx.recv_timeout(Duration::from_secs(1));
        }
    }
}

/// Advertise `instance` (the display name) on `port`, answering only on the
/// interfaces that own `lan_ips` so container bridges are never announced.
pub fn advertise(
    instance: &str,
    port: u16,
    lan_ips: &[Ipv4Addr],
    tls: bool,
) -> Result<MdnsAdvertiser, String> {
    if lan_ips.is_empty() {
        return Err("no LAN IPv4 address to advertise".to_string());
    }
    let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS responder: {e}"))?;
    // Last matching selection wins: start from nothing, then enable exactly
    // the LAN addresses.
    let mut kinds = vec![];
    for ip in lan_ips {
        kinds.push(IfKind::Addr(IpAddr::V4(*ip)));
    }
    daemon
        .disable_interface(IfKind::All)
        .and_then(|_| daemon.enable_interface(kinds))
        .map_err(|e| format!("mDNS interface selection: {e}"))?;

    let host = format!("{}.local.", service_host_label(instance));
    let addrs: Vec<IpAddr> = lan_ips.iter().map(|ip| IpAddr::V4(*ip)).collect();
    let info = ServiceInfo::new(
        SERVICE_TYPE,
        instance,
        &host,
        &addrs[..],
        port,
        &txt_properties(instance, tls)[..],
    )
    .map_err(|e| format!("mDNS service info: {e}"))?;
    let fullname = info.get_fullname().to_string();
    daemon
        .register(info)
        .map_err(|e| format!("mDNS register: {e}"))?;
    Ok(MdnsAdvertiser { daemon, fullname })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn txt_has_spec_keys_and_no_token() {
        let txt = txt_properties("devbox", false);
        assert_eq!(
            txt,
            vec![
                ("v".into(), "1".into()),
                ("kind".into(), "mullama".into()),
                ("name".into(), "devbox".into()),
                ("tls".into(), "0".into()),
            ]
        );
        assert!(txt.iter().all(|(k, _)| k != "token"));
        assert_eq!(txt_properties("x", true)[3].1, "1");
        let long = "é".repeat(300);
        assert!(txt_properties(&long, false)[2].1.len() <= MAX_TXT_VALUE);
    }

    #[test]
    fn host_labels_are_dns_safe() {
        assert_eq!(host_label("devbox"), "devbox");
        assert_eq!(host_label("Dev Box (home)"), "Dev-Box--home");
        assert_eq!(host_label("!!!"), "mullama");
        assert_eq!(host_label(&"a".repeat(80)).len(), 63);
        assert_eq!(service_host_label("pop-os"), "pop-os-mullama");
        assert_eq!(service_host_label("!!!"), "mullama");
        assert_eq!(service_host_label(&"a".repeat(80)).len(), 63);
    }

    #[test]
    fn service_info_accepts_spec_txt() {
        let addrs = [IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))];
        let info = ServiceInfo::new(
            SERVICE_TYPE,
            "Dev Box",
            "Dev-Box.local.",
            &addrs[..],
            8080,
            &txt_properties("Dev Box", false)[..],
        )
        .unwrap();
        assert_eq!(info.get_fullname(), "Dev Box._localllm._tcp.local.");
        assert_eq!(info.get_property_val_str("kind"), Some("mullama"));
        assert_eq!(info.get_property_val_str("token"), None);
    }
}
