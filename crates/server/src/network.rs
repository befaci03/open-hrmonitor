//! What the server knows about the network it sits in.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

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
    fn a_private_server_has_no_reachable_address() {
        assert!(reachable_addresses("127.0.0.1:7373".parse().unwrap()).is_empty());
        let fixed = "192.168.1.4:7373".parse().unwrap();
        assert_eq!(reachable_addresses(fixed), [fixed]);
    }
}
