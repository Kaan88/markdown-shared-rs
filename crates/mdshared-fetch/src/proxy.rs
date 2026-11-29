//! Which proxy libcurl takes from the environment for a URL, so the private-address rule can let
//! the connection to that proxy through (see `curl.rs`).
//!
//! The crate sets no proxy of its own, so libcurl's environment rules are the ones mirrored here:
//! `http_proxy` for an http URL (lowercase only, as libcurl has it), `https_proxy` or `HTTPS_PROXY`
//! for an https one, then `all_proxy` or `ALL_PROXY`; a variable that is empty counts as unset; and
//! `no_proxy` or `NO_PROXY` names the hosts that are connected to directly.
//!
//! Everything here is a pure function of the URL, the variables and addresses, so it is tested on
//! every system, though only the libcurl transport uses it. Deliberately not here: WinHTTP's proxy,
//! whose socket this crate never sees.

use std::net::{IpAddr, SocketAddr};

use crate::url::Url;

/// A proxy the environment names for a URL.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Proxy {
    /// The variable's value, as libcurl is to be given it.
    pub value: String,
    /// The proxy's host, an IPv6 literal without its brackets.
    pub host: String,
    /// Its port: 443 for an `https://` proxy that names none, 1080 for any other, as libcurl.
    pub port: u16,
}

/// The proxy for `url` under the variables `var` gives, or `None` when the connection is direct or
/// the value is not one this module reads (then the proxy gets no exemption).
pub(crate) fn for_url(url: &Url, var: impl Fn(&str) -> Option<String>) -> Option<Proxy> {
    let set = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| var(name).filter(|v| !v.is_empty()))
    };
    let own: &[&str] = if url.https {
        &["https_proxy", "HTTPS_PROXY"]
    } else {
        &["http_proxy"]
    };
    let value = set(own).or_else(|| set(&["all_proxy", "ALL_PROXY"]))?;
    if set(&["no_proxy", "NO_PROXY"]).is_some_and(|list| excluded(url.connect_host(), &list)) {
        return None;
    }
    parse(value)
}

fn parse(value: String) -> Option<Proxy> {
    let (scheme, rest) = value.split_once("://").unwrap_or(("http", &value));
    let scheme = scheme.to_ascii_lowercase();
    if !matches!(
        scheme.as_str(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, a)| a);
    let (host, port) = match authority.strip_prefix('[') {
        Some(inner) => {
            let (host, after) = inner.split_once(']')?;
            let port = match after {
                "" => None,
                after => Some(after.strip_prefix(':')?),
            };
            (host, port)
        }
        None => match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        },
    };
    let port = match port {
        None | Some("") => {
            if scheme == "https" {
                443
            } else {
                1080
            }
        }
        Some(port) => port.parse().ok().filter(|&p| p != 0)?,
    };
    if host.is_empty() {
        return None;
    }
    let host = host.to_string();
    Some(Proxy { value, host, port })
}

/// Whether a `no_proxy` list names `host`: `*` alone; or an entry, split at commas and spaces,
/// that is the host or a domain it is in (a leading dot is ignored), or, for a literal address,
/// that address or a CIDR block holding it.
fn excluded(host: &str, list: &str) -> bool {
    if list.trim() == "*" {
        return true;
    }
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    let address = host.parse::<IpAddr>().ok();
    list.split([',', ' ', '\t']).any(|entry| {
        let entry = entry.trim_start_matches('.').trim_end_matches('.');
        let entry = entry.trim_start_matches('[').trim_end_matches(']');
        if entry.is_empty() {
            return false;
        }
        match address {
            Some(address) => in_block(address, entry),
            None => {
                let entry = entry.to_ascii_lowercase();
                host.strip_suffix(&entry)
                    .is_some_and(|before| before.is_empty() || before.ends_with('.'))
            }
        }
    })
}

/// Whether `ip` is `entry`, an address or `address/bits`.
fn in_block(ip: IpAddr, entry: &str) -> bool {
    let (base, bits) = match entry.split_once('/') {
        Some((base, bits)) => (base, bits.parse::<u32>().ok()),
        None => (entry, Some(128)),
    };
    let (Ok(base), Some(bits)) = (base.parse::<IpAddr>(), bits) else {
        return false;
    };
    let (ip, base, width): (u128, u128, u32) = match (ip, base) {
        (IpAddr::V4(a), IpAddr::V4(b)) => (u32::from(a).into(), u32::from(b).into(), 32),
        (IpAddr::V6(a), IpAddr::V6(b)) => (a.into(), b.into(), 128),
        _ => return false,
    };
    let shift = width - bits.min(width);
    ip.checked_shr(shift).unwrap_or(0) == base.checked_shr(shift).unwrap_or(0)
}

/// Whether `host`, as a URL has it, says by itself that it is this machine or the local network:
/// a literal address the rule blocks, or a `localhost` name. A number that is not a standard
/// address but that a resolver may read as one (`127.1`, `2130706433`, `0x7f.0.0.1`) counts too,
/// whatever it would mean. Such a target gets no way through a local proxy either; any other name
/// is the proxy's to resolve.
pub(crate) fn plainly_private(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse() {
        Ok(address) => crate::address::blocked(address),
        Err(_) => host.rsplit('.').next().is_some_and(numeric),
    }
}

/// Whether a host's label is a decimal or `0x` hexadecimal number.
fn numeric(label: &str) -> bool {
    match label.strip_prefix("0x") {
        Some(hex) => hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()),
    }
}

/// Whether a connection to `peer` is a connection to the proxy whose addresses (with its port)
/// are `proxy`.
pub(crate) fn is_proxy(peer: SocketAddr, proxy: &[SocketAddr]) -> bool {
    proxy
        .iter()
        .any(|p| p.port() == peer.port() && p.ip().to_canonical() == peer.ip().to_canonical())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(url: &str, vars: &[(&str, &str)]) -> Option<(String, u16)> {
        let url = Url::parse(url).unwrap();
        for_url(&url, |name| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| v.to_string())
        })
        .map(|p| (p.host, p.port))
    }

    fn at(host: &str, port: u16) -> Option<(String, u16)> {
        Some((host.to_string(), port))
    }

    #[test]
    fn the_variables_are_read_as_libcurl_reads_them() {
        let local = [("https_proxy", "http://127.0.0.1:7890")];
        assert_eq!(pick("https://e.com/a", &local), at("127.0.0.1", 7890));
        assert_eq!(pick("http://e.com/a", &local), None);
        let upper = [("HTTP_PROXY", "a:1"), ("HTTPS_PROXY", "b:2")];
        assert_eq!(
            pick("http://e.com/", &upper),
            None,
            "HTTP_PROXY is not read"
        );
        assert_eq!(pick("https://e.com/", &upper), at("b", 2));
        let all = [
            ("http_proxy", ""),
            ("ALL_PROXY", "socks5h://u:p@w@[::1]:9/"),
        ];
        assert_eq!(pick("http://e.com/", &all), at("::1", 9));
        assert_eq!(pick("http://e.com/", &[]), None);
    }

    #[test]
    fn a_proxy_value_has_a_default_port_and_nonsense_names_none() {
        let one = |v: &str| pick("http://e.com/", &[("http_proxy", v)]);
        assert_eq!(one("proxy.lan"), at("proxy.lan", 1080));
        assert_eq!(one("https://proxy.lan"), at("proxy.lan", 443));
        assert_eq!(one("http://[fd00::1]"), at("fd00::1", 1080));
        for bad in [
            "ftp://h:1",
            "http://",
            "h:0",
            "h:99999",
            "h:x",
            "[::1",
            "[::1]x",
            "::::",
        ] {
            assert_eq!(one(bad), None, "{bad}");
        }
    }

    #[test]
    fn no_proxy_hosts_are_connected_to_directly() {
        let via = |url: &str, list: &str| {
            pick(url, &[("http_proxy", "127.0.0.1:1"), ("no_proxy", list)]).is_some()
        };
        for (url, list) in [
            ("http://e.com/", "*"),
            ("http://e.com/", "a.org, e.com"),
            ("http://img.e.com/", ".e.com"),
            ("http://img.E.com./", "e.com"),
            ("http://127.0.0.1:1/", "localhost,127.0.0.1"),
            ("http://192.168.4.5/", "192.168.0.0/16"),
            ("http://[::1]/", "[::1]"),
            ("http://[fd00::2]/", "fd00::/8"),
        ] {
            assert!(!via(url, list), "{url} {list}");
        }
        for (url, list) in [
            ("http://nore.com/", "e.com"),
            ("http://e.com/", "img.e.com"),
            ("http://e.com/", ""),
            ("http://e.com/", ", ,."),
            ("http://10.0.0.1/", "192.168.0.0/16"),
            ("http://10.0.0.1/", "10.0.0.0/x"),
            ("http://10.0.0.1/", "::/0"),
        ] {
            assert!(via(url, list), "{url} {list}");
        }
    }

    #[test]
    fn only_the_proxy_s_own_address_and_port_are_the_proxy() {
        let proxy: Vec<SocketAddr> = ["127.0.0.1:7890", "[::1]:7890"]
            .iter()
            .map(|a| a.parse().unwrap())
            .collect();
        let is = |a: &str| is_proxy(a.parse().unwrap(), &proxy);
        assert!(is("127.0.0.1:7890"));
        assert!(is("[::1]:7890"));
        assert!(is("[::ffff:127.0.0.1]:7890"));
        assert!(!is("127.0.0.1:7891"));
        assert!(!is("127.0.0.2:7890"));
        assert!(!is("192.168.1.1:7890"));
        assert!(!is_proxy("127.0.0.1:7890".parse().unwrap(), &[]));
    }

    #[test]
    fn a_target_that_says_it_is_local_is_known_without_resolving() {
        for host in [
            "127.0.0.1",
            "::1",
            "192.168.1.1",
            "LocalHost.",
            "a.localhost",
            "127.1",
            "2130706433",
            "0x7f.0.0.1",
            "0x7f000001",
            "0177.0.0.01",
        ] {
            assert!(plainly_private(host), "{host}");
        }
        for host in ["e.com", "8.8.8.8", "notlocalhost", "1.e.com", "e.0xg", ""] {
            assert!(!plainly_private(host), "{host}");
        }
    }
}
