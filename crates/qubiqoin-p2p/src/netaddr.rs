// Derived from Genoryn Krypton (krypton-p2p/src/lib.rs: `routable`, `group`,
// `ip_key`); see NOTICE.

//! Address classification, network groups and the advertisement policy.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

/// What kind of address an IP is, for deciding whether a node may be pointed
/// at it by someone else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddrClass {
    /// A public internet address.
    Public,
    Loopback,
    /// RFC 1918, carrier-grade NAT (100.64.0.0/10) and IPv6 unique local.
    Private,
    LinkLocal,
    Multicast,
    Unspecified,
    /// Documentation, benchmarking, broadcast and other special ranges.
    Reserved,
}

pub fn classify(ip: IpAddr) -> AddrClass {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            if a.is_unspecified() {
                AddrClass::Unspecified
            } else if a.is_loopback() {
                AddrClass::Loopback
            } else if a.is_private() || (o[0] == 100 && (o[1] & 0xc0) == 64) {
                AddrClass::Private
            } else if a.is_link_local() {
                AddrClass::LinkLocal
            } else if a.is_multicast() {
                AddrClass::Multicast
            } else if a.is_broadcast()
                || a.is_documentation()
                || o[0] == 0
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (o[1] & 0xfe) == 18)
                || o[0] >= 240
            {
                AddrClass::Reserved
            } else {
                AddrClass::Public
            }
        }
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return classify(IpAddr::V4(v4));
            }
            let s = a.segments();
            if a.is_unspecified() {
                AddrClass::Unspecified
            } else if a.is_loopback() {
                AddrClass::Loopback
            } else if a.is_multicast() {
                AddrClass::Multicast
            } else if (s[0] & 0xfe00) == 0xfc00 {
                AddrClass::Private
            } else if (s[0] & 0xffc0) == 0xfe80 {
                AddrClass::LinkLocal
            } else if (s[0] == 0x2001 && s[1] == 0x0db8) || s[0] == 0 {
                AddrClass::Reserved
            } else {
                AddrClass::Public
            }
        }
    }
}

/// Whether `ip` is a public internet address.
pub fn routable(ip: IpAddr) -> bool {
    classify(ip) == AddrClass::Public
}

/// The same endpoint with an IPv4-mapped IPv6 address turned into IPv4.
pub fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

/// The unit that per-address limits and local bans apply to: an IPv4 address,
/// or an IPv6 /64 (one customer's prefix).
pub fn ip_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => {
            let s = v6.segments();
            IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0))
        }
        v4 => v4,
    }
}

/// The network group of an endpoint: IPv4 /16 or IPv6 /32 for public
/// addresses. A non-public address has no meaningful group, so each such
/// endpoint is its own group (they are only ever accepted where
/// configuration allows private addresses, or for inbound connections, which
/// are limited per address instead).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NetGroup {
    V4([u8; 2]),
    V6([u8; 4]),
    Local(IpAddr, u16),
}

impl NetGroup {
    pub fn of(a: SocketAddr) -> Self {
        let ip = a.ip().to_canonical();
        if !routable(ip) {
            return NetGroup::Local(ip, a.port());
        }
        match ip {
            IpAddr::V4(v4) => {
                let o = v4.octets();
                NetGroup::V4([o[0], o[1]])
            }
            IpAddr::V6(v6) => {
                let o = v6.octets();
                NetGroup::V6([o[0], o[1], o[2], o[3]])
            }
        }
    }

    /// True for the per-endpoint group of a non-public address.
    pub fn is_local(&self) -> bool {
        matches!(self, NetGroup::Local(..))
    }
}

/// Which addresses a node accepts from others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddrPolicy {
    /// Loopback, private and link-local addresses are accepted from
    /// advertisements. Only for development networks.
    pub allow_private: bool,
}

impl AddrPolicy {
    /// Whether an address advertised by an untrusted party (peer exchange,
    /// DNS, a node record, an inbound peer's claimed listening port) may be
    /// stored and dialed: a public address on an unprivileged port. Loopback,
    /// private and link-local addresses only where configuration allows;
    /// multicast, unspecified and reserved addresses never.
    pub fn accepts_advertised(&self, a: SocketAddr) -> bool {
        if a.port() < 1024 {
            return false;
        }
        match classify(a.ip()) {
            AddrClass::Public => true,
            AddrClass::Loopback | AddrClass::Private | AddrClass::LinkLocal => self.allow_private,
            AddrClass::Multicast | AddrClass::Unspecified | AddrClass::Reserved => false,
        }
    }

    /// Whether an address named by the operator (a manual peer, a built-in
    /// fallback address) may be dialed: anything that can be a destination.
    pub fn accepts_configured(&self, a: SocketAddr) -> bool {
        a.port() != 0
            && !matches!(
                classify(a.ip()),
                AddrClass::Multicast | AddrClass::Unspecified
            )
    }

    /// Whether per-address and per-group limits apply to `ip`. They do not
    /// apply to non-public addresses on a network that allows them (many
    /// nodes of a development network share one loopback address).
    pub fn limits_apply(&self, ip: IpAddr) -> bool {
        routable(ip) || !self.allow_private
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peers_cannot_point_a_node_at_local_or_special_addresses() {
        for bad in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.9",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "0.1.2.3",
            "255.255.255.255",
            "224.0.0.1",
            "192.0.2.7",
            "198.51.100.7",
            "203.0.113.7",
            "198.18.0.1",
            "240.0.0.1",
            "::1",
            "::",
            "::2",
            "fc00::1",
            "fd12::1",
            "fe80::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:192.168.1.1",
            "::ffff:127.0.0.1",
        ] {
            let ip: IpAddr = bad.parse().unwrap();
            assert!(!routable(ip), "{bad}");
            let public = AddrPolicy {
                allow_private: false,
            };
            assert!(
                !public.accepts_advertised(SocketAddr::new(ip, 40333)),
                "{bad}"
            );
        }
        for good in [
            "2.24.162.163",
            "8.8.8.8",
            "2a01:4f8::1",
            "::ffff:2.24.162.163",
        ] {
            assert!(routable(good.parse().unwrap()), "{good}");
        }
    }

    #[test]
    fn a_development_network_accepts_local_addresses_but_never_special_ones() {
        let dev = AddrPolicy {
            allow_private: true,
        };
        for ok in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "fe80::1", "fd12::1"] {
            let a = SocketAddr::new(ok.parse().unwrap(), 42333);
            assert!(dev.accepts_advertised(a), "{ok}");
        }
        for never in ["0.0.0.0", "224.0.0.1", "255.255.255.255", "ff02::1", "::"] {
            let a = SocketAddr::new(never.parse().unwrap(), 42333);
            assert!(!dev.accepts_advertised(a), "{never}");
        }
        // Privileged ports are never accepted from an advertisement.
        assert!(!dev.accepts_advertised("127.0.0.1:22".parse().unwrap()));
        assert!(!dev.accepts_advertised("8.8.8.8:443".parse().unwrap()));
        assert!(!dev.accepts_configured("8.8.8.8:0".parse().unwrap()));
        assert!(dev.accepts_configured("192.168.1.9:443".parse().unwrap()));
    }

    #[test]
    fn groups_are_ipv4_16_and_ipv6_32() {
        let g = |s: &str| NetGroup::of(s.parse().unwrap());
        assert_eq!(g("5.6.7.8:1"), g("5.6.200.1:2"));
        assert_ne!(g("5.6.7.8:1"), g("5.7.7.8:1"));
        assert_eq!(g("[2a01:4f8:1::1]:1"), g("[2a01:4f8:ffff::9]:2"));
        assert_ne!(g("[2a01:4f8::1]:1"), g("[2a01:4f9::1]:1"));
        assert_eq!(g("[::ffff:5.6.7.8]:1"), g("5.6.1.1:9"));
        // Non-public endpoints are each their own group.
        assert_ne!(g("127.0.0.1:1000"), g("127.0.0.1:1001"));
        assert!(g("127.0.0.1:1000").is_local());
        assert!(!g("5.6.7.8:1").is_local());
    }

    #[test]
    fn mapped_ipv4_counts_as_itself() {
        let mapped: IpAddr = "::ffff:2.24.162.163".parse().unwrap();
        let plain: IpAddr = "2.24.162.163".parse().unwrap();
        assert_eq!(ip_key(mapped), ip_key(plain));
        assert_ne!(
            ip_key(mapped),
            ip_key("::ffff:2.24.162.164".parse().unwrap())
        );
        assert_eq!(
            ip_key("2a01:4f8:1:2:3:4:5:6".parse().unwrap()),
            ip_key("2a01:4f8:1:2::".parse().unwrap())
        );
        assert_eq!(
            canonical("[::ffff:8.8.8.8]:5".parse().unwrap()),
            "8.8.8.8:5".parse::<SocketAddr>().unwrap()
        );
    }
}
