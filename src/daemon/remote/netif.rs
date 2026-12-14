//! Network interface discovery for remote access.
//!
//! Picks the addresses a phone on the same LAN can reach (private IPv4 on a
//! physical-looking interface) and recognises Tailscale addresses
//! (100.64.0.0/10 and fd7a:115c:a1e0::/48). Container, VM and VPN bridges
//! (docker0, br-*, veth*, virbr*, …) are skipped: their addresses are not
//! reachable from other devices and would only clutter the pairing QR.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, UdpSocket};

/// One address on one interface, as seen by the scanner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IfaceAddr {
    /// Interface name (`en0`, `wlan0`, `Ethernet`, …).
    pub name: String,
    /// The address.
    pub ip: IpAddr,
    /// `false` only when the OS reports the interface as down.
    pub up: bool,
}

/// Whether `ip` is a Tailscale address (CGNAT 100.64.0.0/10 or the Tailscale
/// ULA prefix fd7a:115c:a1e0::/48).
pub fn is_tailscale_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 100 && (o[1] & 0b1100_0000) == 64
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0
        }
    }
}

/// Interface-name prefixes of virtual bridges/tunnels that other devices on
/// the LAN cannot reach (containers, VMs, VPNs, Tailscale itself).
const VIRTUAL_PREFIXES: &[&str] = &[
    "docker",
    "br-",
    "veth",
    "virbr",
    "vnet",
    "vmnet",
    "vboxnet",
    "cni",
    "flannel",
    "cali",
    "weave",
    "kube",
    "podman",
    "lxc",
    "lxd",
    "incus",
    "tailscale",
    "utun",
    "tun",
    "tap",
    "wg",
    "zt",
    "ham",
    "awdl",
    "llw",
    "anpi",
    "bridge",
    "vethernet",
    "virtualbox",
    "vmware",
    "hyper-v",
    "loopback",
];

/// Whether an interface name looks like a virtual bridge/tunnel (see
/// [`VIRTUAL_PREFIXES`]). Case-insensitive.
pub fn is_virtual_interface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower == "lo" || VIRTUAL_PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn is_private_v4(ip: &Ipv4Addr) -> bool {
    ip.is_private()
}

/// LAN IPv4 addresses worth advertising, best first.
///
/// Keeps private (RFC 1918) IPv4 addresses on interfaces that are not down,
/// not loopback/link-local, not Tailscale and not a virtual bridge. The
/// `primary` address (the one the default route uses) goes first when it
/// qualifies; the rest keep the OS order.
pub fn lan_ipv4_candidates(
    ifaces: &[IfaceAddr],
    primary: Option<Ipv4Addr>,
) -> Vec<(String, Ipv4Addr)> {
    let mut out: Vec<(String, Ipv4Addr)> = Vec::new();
    for iface in ifaces {
        let IpAddr::V4(v4) = iface.ip else { continue };
        if !iface.up
            || v4.is_loopback()
            || v4.is_link_local()
            || v4.is_unspecified()
            || !is_private_v4(&v4)
            || is_tailscale_ip(&iface.ip)
            || is_virtual_interface(&iface.name)
            || out.iter().any(|(_, ip)| *ip == v4)
        {
            continue;
        }
        out.push((iface.name.clone(), v4));
    }
    if let Some(primary) = primary {
        if let Some(pos) = out.iter().position(|(_, ip)| *ip == primary) {
            let entry = out.remove(pos);
            out.insert(0, entry);
        }
    }
    out
}

/// Tailscale addresses among `ifaces` (IPv4 first), for when the
/// `tailscale` CLI is unavailable.
pub fn tailscale_addrs(ifaces: &[IfaceAddr]) -> Vec<IpAddr> {
    let mut v4: Vec<IpAddr> = Vec::new();
    let mut v6: Vec<IpAddr> = Vec::new();
    for iface in ifaces.iter().filter(|i| i.up && is_tailscale_ip(&i.ip)) {
        let bucket = if iface.ip.is_ipv4() { &mut v4 } else { &mut v6 };
        if !bucket.contains(&iface.ip) {
            bucket.push(iface.ip);
        }
    }
    v4.extend(v6);
    v4
}

/// Enumerate the host's interface addresses.
pub fn scan() -> Vec<IfaceAddr> {
    match if_addrs::get_if_addrs() {
        Ok(list) => list
            .into_iter()
            .map(|i| IfaceAddr {
                up: !matches!(i.oper_status, if_addrs::IfOperStatus::Down),
                ip: i.ip(),
                name: i.name,
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// The local IPv4 address the default route would use, found by
/// "connecting" a UDP socket (no packet is sent).
pub fn primary_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

/// Scan the host and return LAN IPv4 candidates, best first.
pub fn lan_ipv4_addrs() -> Vec<(String, Ipv4Addr)> {
    lan_ipv4_candidates(&scan(), primary_ipv4())
}

/// Whether an address is loopback (127.0.0.0/8 or ::1).
pub fn is_loopback(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => *v6 == Ipv6Addr::LOCALHOST,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(name: &str, ip: &str, up: bool) -> IfaceAddr {
        IfaceAddr {
            name: name.into(),
            ip: ip.parse().unwrap(),
            up,
        }
    }

    #[test]
    fn recognises_tailscale_ranges() {
        for ip in [
            "100.64.0.1",
            "100.94.1.2",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
        ] {
            assert!(is_tailscale_ip(&ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "100.63.255.255",
            "100.128.0.1",
            "192.168.1.1",
            "fd7a:115c:a1e1::1",
        ] {
            assert!(!is_tailscale_ip(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn virtual_interfaces_are_detected() {
        for name in [
            "docker0",
            "br-a62f5635fa73",
            "veth8cf56f4@if2",
            "virbr0",
            "tailscale0",
            "utun3",
            "wg0",
            "lo",
            "vEthernet (WSL)",
            "bridge100",
        ] {
            assert!(is_virtual_interface(name), "{name}");
        }
        for name in [
            "eth0", "enp2s0", "wlp3s0f0", "wlan0", "en0", "Wi-Fi", "Ethernet",
        ] {
            assert!(!is_virtual_interface(name), "{name}");
        }
    }

    #[test]
    fn lan_candidates_skip_virtual_tailscale_and_down() {
        let ifaces = vec![
            a("lo", "127.0.0.1", true),
            a("enp2s0", "192.168.50.9", false),
            a("wlp3s0f0", "192.168.68.65", true),
            a("wlp3s0f0", "fe80::1", true),
            a("tailscale0", "100.94.157.51", true),
            a("br-3e30a19b2a53", "172.30.0.1", true),
            a("docker0", "172.17.0.1", true),
            a("eth1", "10.1.2.3", true),
            a("eth2", "169.254.3.4", true),
            a("eth3", "8.8.4.4", true),
        ];
        assert_eq!(
            lan_ipv4_candidates(&ifaces, None),
            vec![
                ("wlp3s0f0".to_string(), "192.168.68.65".parse().unwrap()),
                ("eth1".to_string(), "10.1.2.3".parse().unwrap()),
            ]
        );
        // The default-route address goes first.
        let primary = Some("10.1.2.3".parse().unwrap());
        assert_eq!(lan_ipv4_candidates(&ifaces, primary)[0].0, "eth1");
        // A primary that doesn't qualify (Tailscale exit node) changes nothing.
        let primary = Some("100.94.157.51".parse().unwrap());
        assert_eq!(lan_ipv4_candidates(&ifaces, primary)[0].0, "wlp3s0f0");
    }

    #[test]
    fn tailscale_fallback_scan_prefers_ipv4() {
        let ifaces = vec![
            a("tailscale0", "fd7a:115c:a1e0::8a32:9d35", true),
            a("tailscale0", "100.94.157.51", true),
            a("wlan0", "192.168.1.4", true),
        ];
        assert_eq!(
            tailscale_addrs(&ifaces),
            vec![
                "100.94.157.51".parse::<IpAddr>().unwrap(),
                "fd7a:115c:a1e0::8a32:9d35".parse().unwrap()
            ]
        );
    }
}
