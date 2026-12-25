//! What the server knows about the network it sits in.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use if_addrs::IfAddr;

use hrm_protocol::DEFAULT_PORT;

/// Virtual networks of containers and machines. No watch will ever knock from there.
const VIRTUAL: [&str; 10] =
    ["docker", "br-", "veth", "virbr", "vmnet", "vEthernet", "lxcbr", "lxdbr", "incusbr", "podman"];

/// Understand `--bind`: a full address, or just one half of it.
pub fn parse_bind(text: &str) -> Result<SocketAddr, String> {
    let text = text.trim();
    if let Ok(address) = text.parse() {
        return Ok(address);
    }
    let text = text.replacen("localhost", "127.0.0.1", 1);
    if let Ok(port) = text.strip_prefix(':').unwrap_or(&text).parse() {
        return Ok(SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)));
    }
    if let Ok(ip) = text.trim_matches(['[', ']']).parse::<IpAddr>() {
        return Ok(SocketAddr::from((ip, DEFAULT_PORT)));
    }
    text.parse().map_err(|_| "use an address and a port, for example 0.0.0.0:7373".to_owned())
}

/// Addresses other devices can type to reach a server that listens on `bind`.
pub fn reachable_addresses(bind: SocketAddr) -> Vec<SocketAddr> {
    if bind.ip().is_loopback() {
        return Vec::new();
    }
    if !bind.ip().is_unspecified() {
        return vec![bind];
    }
    let mut found: Vec<SocketAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !VIRTUAL.iter().any(|prefix| interface.name.starts_with(prefix)))
        // IPv6 works as well, but nobody wants to type that on a watch.
        .filter(|interface| matches!(interface.ip(), IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local()))
        .map(|interface| SocketAddr::new(interface.ip(), bind.port()))
        .collect();
    // Home networks first, VPNs and the like after that.
    found.sort_by_key(|address| !matches!(address.ip(), IpAddr::V4(ip) if ip.is_private()));
    found.dedup();
    found
}

/// Whether an address belongs to a home network or a VPN, and not to the internet.
pub fn is_nearby(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    let private = match ip {
        IpAddr::V4(v4) => {
            let [a, b, ..] = v4.octets();
            // 100.64.0.0/10 is what Tailscale and similar VPNs hand out.
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    };
    // With IPv6, and on some campuses, even the neighbours have public addresses.
    private || shares_a_network(ip)
}

fn shares_a_network(ip: IpAddr) -> bool {
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    interfaces.into_iter().any(|interface| match (ip, interface.addr) {
        (IpAddr::V4(ip), IfAddr::V4(own)) => {
            let mask = u32::from(own.netmask);
            mask != 0 && u32::from(ip) & mask == u32::from(own.ip) & mask
        }
        (IpAddr::V6(ip), IfAddr::V6(own)) => {
            let mask = u128::from(own.netmask);
            mask != 0 && u128::from(ip) & mask == u128::from(own.ip) & mask
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_accepts_halves() {
        let parsed = |text| parse_bind(text).map(|address| address.to_string()).ok();
        assert_eq!(parsed("127.0.0.1:80").as_deref(), Some("127.0.0.1:80"));
        assert_eq!(parsed("192.168.1.4").as_deref(), Some("192.168.1.4:7373"));
        assert_eq!(parsed("8080").as_deref(), Some("0.0.0.0:8080"));
        assert_eq!(parsed(":8080").as_deref(), Some("0.0.0.0:8080"));
        assert_eq!(parsed("localhost").as_deref(), Some("127.0.0.1:7373"));
        assert_eq!(parsed("localhost:90").as_deref(), Some("127.0.0.1:90"));
        assert_eq!(parsed("::1").as_deref(), Some("[::1]:7373"));
        assert_eq!(parsed("nonsense"), None);
        assert_eq!(parsed("99999"), None);
    }

    #[test]
    fn neighbours_are_told_from_the_internet() {
        let nearby = |ip: &str| is_nearby(ip.parse().unwrap());
        let home = ["127.0.0.1", "192.168.1.4", "10.0.0.9", "172.17.0.1", "100.100.1.2", "::1", "fd00::1", "fe80::1"];
        for ip in home.into_iter().chain(["::ffff:192.168.1.4"]) {
            assert!(nearby(ip), "{ip}");
        }
        for ip in ["203.0.113.7", "8.8.8.8", "100.128.0.1", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!nearby(ip), "{ip}");
        }
    }

    #[test]
    fn a_private_server_has_no_reachable_address() {
        assert!(reachable_addresses("127.0.0.1:7373".parse().unwrap()).is_empty());
        let fixed = "192.168.1.4:7373".parse().unwrap();
        assert_eq!(reachable_addresses(fixed), [fixed]);
    }
}
