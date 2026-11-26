//! The real client address behind a trusted reverse proxy (M08, contract client_sync_api
//! "Client IP"; threat TM-28).
//!
//! Behind cloudflared or Caddy every request reaches the Hub from the same TCP peer (the proxy,
//! or the docker-proxy address). Using that peer as "the client" turns the per-address login
//! limit into a global lockout and records the wrong address in sessions and audit rows.
//!
//! Rule: forwarded headers are honoured only when the TCP peer is inside
//! `REA_GW_TRUSTED_PROXIES`; otherwise (the default: an empty list trusts no one) the peer
//! address is the client. From a trusted peer, `REA_GW_CLIENT_IP_HEADER` says which header the
//! proxy controls:
//! - `x-forwarded-for` (default): the rightmost `X-Forwarded-For` entry that is not itself a
//!   trusted proxy. `CF-Connecting-IP` is ignored: a proxy that is not Cloudflare (the shipped
//!   Caddy profile, nginx, Traefik) passes a client's own `CF-Connecting-IP` through unchanged,
//!   so trusting it there would let any client choose its address (review finding, TM-05/TM-28).
//! - `cf-connecting-ip` (Cloudflare Tunnel in front, which sets it on every request): exactly one
//!   `CF-Connecting-IP` value first, then `X-Forwarded-For` as above (the contract's rule).
//!
//! A header that does not parse as one IP address is ignored, never guessed at.

use anyhow::{Result, bail};
use axum::http::HeaderMap;
use std::net::{IpAddr, SocketAddr};

/// One exact network: an address and a prefix length with no host bits set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    prefix: u8,
}

impl Cidr {
    /// `10.0.0.0/8`, `172.18.0.1/32`, `::1/128`, `fd00::/8`; a bare address means one host.
    /// Host bits must be zero (`10.0.0.5/24` is refused: say `10.0.0.0/24` or `10.0.0.5/32`).
    pub fn parse(s: &str) -> Result<Cidr> {
        let s = s.trim();
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let Ok(net) = addr.parse::<IpAddr>() else { bail!("not an IP network: {s:?}") };
        let net = net.to_canonical();
        let max = if net.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            None => max,
            Some(p) if !p.is_empty() && p.len() <= 3 && p.bytes().all(|c| c.is_ascii_digit()) => p.parse::<u8>().unwrap_or(u8::MAX),
            Some(_) => bail!("bad prefix length in {s:?}"),
        };
        if prefix > max {
            bail!("prefix length {prefix} is too long for {s:?}");
        }
        let c = Cidr { net, prefix };
        if mask(net, prefix) != net {
            bail!("{s:?} has host bits set: write the network address (or /{max} for one host)");
        }
        Ok(c)
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        ip.is_ipv4() == self.net.is_ipv4() && mask(ip, self.prefix) == self.net
    }
}

impl std::fmt::Display for Cidr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.net, self.prefix)
    }
}

fn mask(ip: IpAddr, prefix: u8) -> IpAddr {
    match ip {
        IpAddr::V4(a) => {
            let bits = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix as u32) };
            IpAddr::V4((u32::from(a) & bits).into())
        }
        IpAddr::V6(a) => {
            let bits = if prefix == 0 { 0 } else { u128::MAX << (128 - prefix as u32) };
            IpAddr::V6((u128::from(a) & bits).into())
        }
    }
}

/// `REA_GW_TRUSTED_PROXIES`: a comma-separated list; empty trusts no one.
pub fn parse_list(spec: &str) -> Result<Vec<Cidr>> {
    spec.split(',').map(str::trim).filter(|s| !s.is_empty()).map(Cidr::parse).collect()
}

fn trusted(list: &[Cidr], ip: IpAddr) -> bool {
    list.iter().any(|c| c.contains(ip))
}

/// One address as a header carries it: `203.0.113.7`, `2001:db8::1` or `[2001:db8::1]`.
fn parse_ip(s: &str) -> Option<IpAddr> {
    let s = s.trim();
    let s = s.strip_prefix('[').and_then(|r| r.strip_suffix(']')).unwrap_or(s);
    s.parse::<IpAddr>().ok().map(|ip| ip.to_canonical())
}

/// `REA_GW_CLIENT_IP_HEADER`: which forwarded header a trusted proxy controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClientIpHeader {
    /// `x-forwarded-for` (default): only `X-Forwarded-For`; `CF-Connecting-IP` is ignored.
    #[default]
    XForwardedFor,
    /// `cf-connecting-ip`: Cloudflare in front; `CF-Connecting-IP`, then `X-Forwarded-For`.
    CfConnectingIp,
}

/// `REA_GW_CLIENT_IP_HEADER`: unset or `x-forwarded-for`, or `cf-connecting-ip` (any ASCII
/// case); anything else stops the Hub.
pub fn parse_header(v: Option<&str>) -> Result<ClientIpHeader> {
    match v.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("x-forwarded-for") => Ok(ClientIpHeader::XForwardedFor),
        Some("cf-connecting-ip") => Ok(ClientIpHeader::CfConnectingIp),
        Some(other) => bail!("REA_GW_CLIENT_IP_HEADER must be x-forwarded-for or cf-connecting-ip, not {other:?}"),
    }
}

/// The client address of a request as the configuration says (`REA_GW_TRUSTED_PROXIES`,
/// `REA_GW_CLIENT_IP_HEADER`).
pub fn of(cfg: &crate::config::Config, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    client_ip(&cfg.trusted_proxies, cfg.client_ip_header, peer, headers)
}

/// The key the per-address failure and request limits count under: the address itself, but an
/// IPv6 address's /64 (one subscriber or LAN gets a whole /64, so per-address limits on single
/// IPv6 addresses would be free to dodge).
pub fn rate_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(a) => IpAddr::V6((u128::from(a) & (u128::MAX << 64)).into()),
        v4 => v4,
    }
}

/// The client address of a request whose TCP peer is `peer`.
pub fn client_ip(trusted_proxies: &[Cidr], header: ClientIpHeader, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    let peer_ip = peer.ip().to_canonical();
    if !trusted(trusted_proxies, peer_ip) {
        return peer_ip;
    }
    // Exactly one CF-Connecting-IP value (Cloudflare sets one; two mean someone else added one),
    // and only when Cloudflare is the proxy in front.
    if header == ClientIpHeader::CfConnectingIp {
        let mut cf = headers.get_all("cf-connecting-ip").iter();
        if let (Some(v), None) = (cf.next(), cf.next())
            && let Some(ip) = v.to_str().ok().and_then(parse_ip)
        {
            return ip;
        }
    }
    // X-Forwarded-For, possibly split over several headers: entries in order, rightmost last.
    let mut entries: Vec<&str> = Vec::new();
    for v in headers.get_all("x-forwarded-for") {
        let Ok(v) = v.to_str() else { return peer_ip };
        entries.extend(v.split(','));
    }
    let mut last_trusted = None;
    for e in entries.iter().rev() {
        // A malformed entry breaks the chain: nothing left of it can be attributed.
        let Some(ip) = parse_ip(e) else { return last_trusted.unwrap_or(peer_ip) };
        if !trusted(trusted_proxies, ip) {
            return ip;
        }
        last_trusted = Some(ip);
    }
    // Every hop was a trusted proxy: the leftmost is the origin.
    last_trusted.unwrap_or(peer_ip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn h(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.append(*k, HeaderValue::from_static(v));
        }
        m
    }
    fn peer(s: &str) -> SocketAddr {
        SocketAddr::new(s.parse().unwrap(), 40000)
    }
    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn cidr_lists_are_exact() {
        let l = parse_list(" 127.0.0.1/32, 172.18.0.0/16 ,::1, fd00::/8").unwrap();
        assert_eq!(l.len(), 4);
        assert!(l[0].contains(ip("127.0.0.1")) && !l[0].contains(ip("127.0.0.2")));
        assert!(l[1].contains(ip("172.18.200.3")) && !l[1].contains(ip("172.19.0.1")));
        assert!(l[2].contains(ip("::1")) && !l[2].contains(ip("::2")));
        assert!(l[3].contains(ip("fd12::5")));
        // An IPv4-mapped peer (dual-stack listener) matches its IPv4 network.
        assert!(l[0].contains(ip("::ffff:127.0.0.1")));
        assert!(parse_list("").unwrap().is_empty());
        for bad in ["10.0.0.5/24", "10.0.0.0/33", "::/129", "example.com", "10.0.0.0/", "10.0.0.0/-1", "10.0.0.0/8x", "*"] {
            assert!(Cidr::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(Cidr::parse("0.0.0.0/0").unwrap().to_string(), "0.0.0.0/0");
    }

    const XFF: ClientIpHeader = ClientIpHeader::XForwardedFor;
    const CF: ClientIpHeader = ClientIpHeader::CfConnectingIp;

    #[test]
    fn the_header_choice_is_strict_and_defaults_to_x_forwarded_for() {
        assert_eq!(parse_header(None).unwrap(), XFF);
        assert_eq!(parse_header(Some("")).unwrap(), XFF);
        assert_eq!(parse_header(Some("X-Forwarded-For")).unwrap(), XFF);
        assert_eq!(parse_header(Some(" cf-connecting-ip ")).unwrap(), CF);
        for bad in ["forwarded", "x-real-ip", "true-client-ip", "cf", "1"] {
            assert!(parse_header(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn headers_from_an_untrusted_peer_are_ignored() {
        let none: Vec<Cidr> = vec![];
        let hs = h(&[("cf-connecting-ip", "203.0.113.7"), ("x-forwarded-for", "198.51.100.1")]);
        for mode in [XFF, CF] {
            assert_eq!(client_ip(&none, mode, peer("172.18.0.1"), &hs), ip("172.18.0.1"), "empty list trusts no one");
            let list = parse_list("10.9.0.0/16").unwrap();
            assert_eq!(client_ip(&list, mode, peer("172.18.0.1"), &hs), ip("172.18.0.1"), "peer not in the list");
        }
    }

    #[test]
    fn behind_cloudflare_a_trusted_peer_sets_the_client_address() {
        let list = parse_list("172.18.0.1/32").unwrap();
        let p = peer("172.18.0.1");
        assert_eq!(client_ip(&list, CF, p, &h(&[("cf-connecting-ip", "203.0.113.7")])), ip("203.0.113.7"));
        assert_eq!(client_ip(&list, CF, p, &h(&[("cf-connecting-ip", "2001:db8::7")])), ip("2001:db8::7"));
        // CF-Connecting-IP wins over X-Forwarded-For.
        assert_eq!(client_ip(&list, CF, p, &h(&[("x-forwarded-for", "198.51.100.1"), ("cf-connecting-ip", "203.0.113.7")])), ip("203.0.113.7"));
        // Without it, X-Forwarded-For as below.
        assert_eq!(client_ip(&list, CF, p, &h(&[("x-forwarded-for", "6.6.6.6, 198.51.100.1")])), ip("198.51.100.1"));
    }

    #[test]
    fn a_trusted_peer_sets_the_client_address_with_x_forwarded_for() {
        let list = parse_list("172.18.0.1/32").unwrap();
        let p = peer("172.18.0.1");
        // XFF: the rightmost entry that is not a trusted proxy (a client-supplied left part is ignored).
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "6.6.6.6, 198.51.100.1")])), ip("198.51.100.1"));
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "6.6.6.6"), ("x-forwarded-for", "198.51.100.1, 172.18.0.1")])), ip("198.51.100.1"));
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "[2001:db8::9]")])), ip("2001:db8::9"));
        // Only trusted hops: the leftmost one.
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "172.18.0.1")])), ip("172.18.0.1"));
    }

    #[test]
    fn a_client_supplied_cf_connecting_ip_through_a_non_cloudflare_proxy_is_ignored() {
        // The shipped Caddy profile (or nginx, Traefik) is trusted and sets X-Forwarded-For, but
        // passes the client's own CF-Connecting-IP through: in the default mode it never counts.
        let list = parse_list("172.18.0.0/16").unwrap();
        let caddy = peer("172.18.0.3");
        let spoof = h(&[("cf-connecting-ip", "203.0.113.66"), ("x-forwarded-for", "192.168.1.20")]);
        assert_eq!(client_ip(&list, XFF, caddy, &spoof), ip("192.168.1.20"), "the XFF address Caddy wrote");
        assert_eq!(client_ip(&list, XFF, caddy, &h(&[("cf-connecting-ip", "203.0.113.66")])), ip("172.18.0.3"), "no XFF: the peer");
        // Each spoofed value is a different address only in the Cloudflare mode.
        let a = client_ip(&list, XFF, caddy, &h(&[("cf-connecting-ip", "203.0.113.1"), ("x-forwarded-for", "192.168.1.20")]));
        let b = client_ip(&list, XFF, caddy, &h(&[("cf-connecting-ip", "203.0.113.2"), ("x-forwarded-for", "192.168.1.20")]));
        assert_eq!(a, b, "one client cannot rotate its rate-limit key by rotating CF-Connecting-IP");
    }

    #[test]
    fn malformed_or_duplicated_headers_fall_back_safely() {
        let list = parse_list("172.18.0.1/32").unwrap();
        let p = peer("172.18.0.1");
        assert_eq!(client_ip(&list, CF, p, &HeaderMap::new()), ip("172.18.0.1"), "no header: the peer");
        assert_eq!(client_ip(&list, CF, p, &h(&[("cf-connecting-ip", "not-an-ip")])), ip("172.18.0.1"));
        assert_eq!(client_ip(&list, CF, p, &h(&[("cf-connecting-ip", "1.1.1.1"), ("cf-connecting-ip", "2.2.2.2")])), ip("172.18.0.1"), "two values: ignored");
        assert_eq!(client_ip(&list, CF, p, &h(&[("cf-connecting-ip", "1.1.1.1, 2.2.2.2")])), ip("172.18.0.1"), "a list is not one address");
        // A broken entry stops the walk: nothing to its left is trusted.
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "6.6.6.6, garbage")])), ip("172.18.0.1"));
        assert_eq!(client_ip(&list, XFF, p, &h(&[("x-forwarded-for", "1.2.3.4:5678")])), ip("172.18.0.1"), "host:port is not accepted");
    }

    #[test]
    fn per_address_lockout_follows_the_real_client_behind_the_proxy() {
        // TM-28: the same proxy peer, two real clients → two different rate-limit keys.
        let list = parse_list("127.0.0.1/32").unwrap();
        let p = peer("127.0.0.1");
        for (mode, name) in [(CF, "cf-connecting-ip"), (XFF, "x-forwarded-for")] {
            let a = client_ip(&list, mode, p, &h(&[(name, "198.51.100.10")]));
            let b = client_ip(&list, mode, p, &h(&[(name, "198.51.100.11")]));
            assert_ne!(a, b);
            // Without the list both are the proxy (the M07 behaviour: one key for everyone).
            assert_eq!(client_ip(&[], mode, p, &h(&[(name, "198.51.100.10")])), client_ip(&[], mode, p, &h(&[(name, "198.51.100.11")])));
        }
    }

    #[test]
    fn ipv6_clients_are_limited_per_64() {
        assert_eq!(rate_key(ip("2001:db8:1:2:aaaa::1")), ip("2001:db8:1:2::"));
        assert_eq!(rate_key(ip("2001:db8:1:2:ffff:ffff:ffff:ffff")), rate_key(ip("2001:db8:1:2::9")));
        assert_ne!(rate_key(ip("2001:db8:1:2::1")), rate_key(ip("2001:db8:1:3::1")));
        assert_eq!(rate_key(ip("198.51.100.7")), ip("198.51.100.7"), "IPv4 unchanged");
        assert_eq!(rate_key(ip("::ffff:198.51.100.7")), ip("198.51.100.7"), "IPv4-mapped is IPv4");
    }
}
