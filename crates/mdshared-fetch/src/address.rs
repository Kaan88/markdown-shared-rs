//! The private-address rule: which addresses a document's image download may connect to.
//!
//! A document is untrusted, and an image URL in it makes the viewer connect wherever it points.
//! Without a rule that includes this machine (`http://127.0.0.1:631/`) and the local network (a
//! router's page at `http://192.168.1.1/`), so opening a document could probe both. So by default
//! a [`crate::Fetcher`] connects to no address that [`blocked`] names, judged on the address a
//! name resolves to, never on the name, and on every address of every hop: a redirect, or a name
//! that resolves to a public address and then to a private one, is refused like a literal.
//! [`crate::Fetcher::allow_private_addresses`] lifts the rule for an application whose users
//! want images from their own network.
//!
//! Where the check sits differs by transport, because it must judge the address that is actually
//! connected to:
//!
//! - libcurl (Linux, macOS) asks the crate to open every socket it connects
//!   (`CURLOPT_OPENSOCKETFUNCTION`), after its own name resolution, with the address in hand; a
//!   blocked one gets no socket. See `curl.rs`.
//! - WinHTTP has no such hook in its synchronous mode, so the name is resolved here
//!   ([`resolve`]), every address is checked, and WinHTTP is told to connect to a checked address
//!   (`WINHTTP_OPTION_RESOLUTION_HOSTNAME`) while it keeps the URL's name for the `Host` header
//!   and the certificate. See `winhttp.rs`, which also says what happens where Windows does not
//!   know that option.
//!
//! The update download (`crate::fetch_file`) is not a document's and has no such rule: its URL
//! is the application's own, or one the person gave on the command line.
//!
//! Deliberately not here: a rule on names (`localhost`, `*.local`), which resolution covers; and
//! anything about where a proxy connects, which the crate cannot see (see `curl.rs`, and
//! `proxy.rs` for the connection to a local proxy itself).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crate::Error;

/// Whether a document's download may not connect to `ip`: loopback (127.0.0.0/8, ::1), the
/// private ranges (RFC 1918: 10/8, 172.16/12, 192.168/16; RFC 4193 unique local fc00::/7, and the
/// retired site-local fec0::/10), link-local (169.254/16, fe80::/10), shared address space for
/// carrier-grade NAT (100.64/10), "this network" (0/8, which includes the unspecified 0.0.0.0) and
/// the unspecified `::`; the benchmarking range 198.18/15 and the protocol-assignment block
/// 192.0.0/24; multicast (224/4, ff00::/8) and the broadcast address 255.255.255.255. An IPv6 address that carries an IPv4 one (IPv4-mapped `::ffff:a.b.c.d`,
/// the old IPv4-compatible `::a.b.c.d`, and NAT64's `64:ff9b::/96`) is judged by the IPv4 address.
///
/// 6to4 (`2002::/16`) and Teredo (`2001::/32`) addresses also carry IPv4 ones and are left alone
/// on purpose: they are tunnels through relays on the internet, so a connection to one reaches the
/// internet, not this machine or the local network.
pub(crate) fn blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => blocked_v4(v4),
        IpAddr::V6(v6) => blocked_v6(v6),
    }
}

fn blocked_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    a == 0
        || a == 10
        || a == 127
        || (a == 100 && (64..128).contains(&b))
        || (a == 169 && b == 254)
        || (a == 172 && (16..32).contains(&b))
        || (a == 192 && b == 168)
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b))
        || ip.is_multicast()
        || ip.is_broadcast()
}

fn blocked_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    let embedded = match s {
        // IPv4-mapped, and IPv4-compatible (which includes :: and ::1, both blocked below).
        [0, 0, 0, 0, 0, 0xffff, ..] | [0, 0, 0, 0, 0, 0, ..] => true,
        // The NAT64 well-known prefix.
        [0x64, 0xff9b, 0, 0, 0, 0, ..] => true,
        _ => false,
    };
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return true;
    }
    if embedded {
        let [.., hi, lo] = s;
        return blocked_v4(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
    }
    // fc00::/7 unique local, fe80::/10 link-local, fec0::/10 site-local.
    (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xffc0) == 0xfec0
}

/// The addresses `host` (as the URL has it: an IPv6 literal without brackets) resolves to on
/// `port`, all of them allowed, or why not: [`Error::Private`] when any is blocked, so that a
/// name cannot pass with one public address and be connected on another, and [`Error::Resolve`]
/// when it resolves to nothing. It looks the name up with [`find`].
#[cfg(windows)]
pub(crate) fn resolve(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, Error> {
    allowed(find(host, port, deadline)?)
}

/// The most resolver threads that may be running at once, abandoned ones included.
const MAX_RESOLVERS: usize = 32;

/// How many resolver threads are running: started by [`find`], not yet returned from the system
/// resolver. A thread whose caller gave up at its deadline still counts until it ends.
static RESOLVING: AtomicUsize = AtomicUsize::new(0);

/// A place in `counter`, given back when it is dropped (by the resolver thread, when its lookup
/// returns, whether or not anyone still waits for the answer).
struct Place<'a>(&'a AtomicUsize);

impl<'a> Place<'a> {
    /// A place, or `None` when `limit` are taken.
    fn take(counter: &'a AtomicUsize, limit: usize) -> Option<Self> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < limit).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(counter))
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The addresses `host` resolves to on `port`, whatever they are, empty when it has none. A literal
/// address is not resolved. The system resolver blocks without a time limit of its own, so it runs
/// on a thread of its own and is abandoned with [`Error::Timeout`] at `deadline` (the thread ends
/// when the resolver returns). Abandoned threads are bounded: at most [`MAX_RESOLVERS`] run at
/// once, and a name asked for while that many are stuck (a DNS outage) is [`Error::Timeout`] at
/// once, without a new thread, so repeated fetches cannot pile threads up.
pub(crate) fn find(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, Error> {
    find_with(host, port, deadline, &RESOLVING, MAX_RESOLVERS, lookup)
}

/// [`find`] with its resolver, thread counter and limit given, so that a test can use its own.
fn find_with(
    host: &str,
    port: u16,
    deadline: Instant,
    counter: &'static AtomicUsize,
    limit: usize,
    resolver: fn(&str, u16) -> Vec<SocketAddr>,
) -> Result<Vec<SocketAddr>, Error> {
    let found = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            let place = Place::take(counter, limit).ok_or(Error::Timeout)?;
            let (tx, rx) = std::sync::mpsc::channel();
            let name = host.to_string();
            std::thread::Builder::new()
                .name("mdshared-fetch-resolve".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    let _place = place;
                    let _ = tx.send(resolver(&name, port));
                })
                .map_err(|_| Error::Unsupported)?;
            match rx.recv_timeout(left) {
                Ok(found) => found,
                Err(_) => return Err(Error::Timeout),
            }
        }
    };
    Ok(found)
}

/// The system resolver's answer for `name`, empty when it has none.
fn lookup(name: &str, port: u16) -> Vec<SocketAddr> {
    (name, port)
        .to_socket_addrs()
        .map(Iterator::collect)
        .unwrap_or_default()
}

/// `found` if it is not empty and none of it is [`blocked`].
#[cfg(windows)]
fn allowed(found: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, Error> {
    if found.is_empty() {
        Err(Error::Resolve)
    } else if found.iter().any(|a| blocked(a.ip())) {
        Err(Error::Private)
    } else {
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v4(s: &str) -> bool {
        blocked(s.parse().unwrap())
    }

    static STUCK: AtomicUsize = AtomicUsize::new(0);
    static STARTED: AtomicUsize = AtomicUsize::new(0);
    static OPEN: std::sync::Mutex<bool> = std::sync::Mutex::new(false);

    fn stuck_resolver(_: &str, _: u16) -> Vec<SocketAddr> {
        STARTED.fetch_add(1, Ordering::SeqCst);
        // Held until the test lets go; the lock is the gate.
        while !*OPEN.lock().unwrap() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Vec::new()
    }

    /// A resolver that never answers (a DNS outage) leaves its thread running after the caller's
    /// deadline; but no more than the limit of them are ever started, and a place is given back
    /// when the resolver returns.
    #[test]
    fn stuck_resolvers_are_bounded_and_a_finished_one_gives_its_place_back() {
        const LIMIT: usize = 3;
        let soon = || Instant::now() + std::time::Duration::from_millis(30);
        for _ in 0..LIMIT + 5 {
            let r = find_with("stuck.invalid", 80, soon(), &STUCK, LIMIT, stuck_resolver);
            assert!(matches!(r, Err(Error::Timeout)));
        }
        assert_eq!(STUCK.load(Ordering::SeqCst), LIMIT);
        // The outage ends: the threads return and the places come back.
        *OPEN.lock().unwrap() = true;
        let end = Instant::now() + std::time::Duration::from_secs(10);
        while STUCK.load(Ordering::SeqCst) != 0 {
            assert!(Instant::now() < end, "the stuck threads did not end");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Read here: a place is given back only after its resolver ran, so this is exact.
        assert_eq!(
            STARTED.load(Ordering::SeqCst),
            LIMIT,
            "no thread past the limit"
        );
        let r = find_with(
            "ok.invalid",
            80,
            Instant::now() + std::time::Duration::from_secs(5),
            &STUCK,
            LIMIT,
            stuck_resolver,
        );
        assert_eq!(r.expect("resolved"), Vec::new());
    }

    #[test]
    fn the_private_ranges_are_blocked_and_their_neighbours_are_not() {
        for ip in [
            "0.0.0.0",
            "0.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "127.0.0.1",
            "127.255.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.0.1",
            "192.168.255.255",
            "192.0.0.0",
            "192.0.0.255",
            "198.18.0.0",
            "198.19.255.255",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
        ] {
            assert!(v4(ip), "{ip}");
        }
        for ip in [
            "1.1.1.1",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "169.253.255.255",
            "169.255.0.0",
            "172.15.255.255",
            "172.32.0.0",
            "192.167.255.255",
            "192.169.0.0",
            "8.8.8.8",
            "191.255.255.255",
            "192.0.1.0",
            "198.17.255.255",
            "198.20.0.0",
            "223.255.255.255",
            "240.0.0.0",
            "255.255.255.254",
        ] {
            assert!(!v4(ip), "{ip}");
        }
    }

    #[test]
    fn ipv6_is_judged_by_its_ranges_and_by_any_ipv4_address_it_carries() {
        for ip in [
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "febf::1",
            "fec0::1",
            "::ffff:127.0.0.1",
            "::ffff:192.168.1.1",
            "::10.0.0.1",
            "64:ff9b::a9fe:a9fe",
            "ff00::",
            "ff02::1",
            "::ffff:224.0.0.1",
        ] {
            assert!(blocked(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "2001:db8::1",
            "2606:4700::1111",
            "fbff::1",
            "fe00::1",
            // 6to4 and Teredo, which carry 127.0.0.1 here and are left alone.
            "2002:7f00:1::1",
            "2001:0:7f00:1::1",
            "::ffff:8.8.8.8",
            "64:ff9b::808:808",
        ] {
            assert!(!blocked(ip.parse().unwrap()), "{ip}");
        }
    }

    /// Every IPv4 address against a plain list of the ranges, by their prefix lengths.
    #[test]
    fn the_ipv4_rule_agrees_with_the_ranges_as_prefixes() {
        let ranges: [(u32, u32); 11] = [
            (0x0000_0000, 8),
            (0x0A00_0000, 8),
            (0x6440_0000, 10),
            (0x7F00_0000, 8),
            (0xA9FE_0000, 16),
            (0xAC10_0000, 12),
            (0xC0A8_0000, 16),
            (0xC000_0000, 24),
            (0xC612_0000, 15),
            (0xE000_0000, 4),
            (0xFFFF_FFFF, 32),
        ];
        let in_ranges = |ip: u32| {
            ranges
                .iter()
                .any(|&(base, len)| ip >> (32 - len) == base >> (32 - len))
        };
        let mut ip: u32 = 0;
        loop {
            assert_eq!(blocked_v4(Ipv4Addr::from(ip)), in_ranges(ip), "{ip:#x}");
            match ip.checked_add(0x1_0001) {
                Some(next) => ip = next,
                None => break,
            }
        }
    }

    #[test]
    fn this_machine_s_names_resolve_to_blocked_addresses() {
        // Whatever the resolver gives for `localhost`, all of it is this machine.
        for addr in lookup("localhost", 80) {
            assert!(blocked(addr.ip()), "{addr}");
        }
        assert!(lookup("name.invalid", 80).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn resolving_refuses_a_blocked_address_and_a_name_with_none() {
        use std::time::Duration;
        let soon = || Instant::now() + Duration::from_secs(5);
        assert_eq!(resolve("127.0.0.1", 80, soon()), Err(Error::Private));
        assert_eq!(resolve("::1", 80, soon()), Err(Error::Private));
        assert_eq!(resolve("localhost", 80, soon()), Err(Error::Private));
        assert_eq!(
            resolve("8.8.8.8", 443, soon()),
            Ok(vec!["8.8.8.8:443".parse().unwrap()])
        );
        assert_eq!(resolve("name.invalid", 80, soon()), Err(Error::Resolve));
        assert_eq!(
            resolve("example.com", 80, Instant::now()),
            Err(Error::Timeout)
        );
        assert_eq!(allowed(Vec::new()), Err(Error::Resolve));
    }
}
