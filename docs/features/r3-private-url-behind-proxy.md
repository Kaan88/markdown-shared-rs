# A local URL is refused before a proxy is chosen (review finding A4)

A review (GPT-6.2 Astra, 2026-12-01) found a gap in the libcurl transport (`curl.rs`, Linux
and macOS). Under the private-address rule, a URL that plainly names a local address
(`http://10.0.0.5/`, `localhost`, `2130706433`, ...) was refused only by the socket check.
When the environment set a proxy on an allowed (public) address, that check saw only the
proxy's socket and let it through. The proxy then fetched the local address from its own
network, for example a company's internal network.

`Session::get` now refuses such a URL with `Error::Private` before it does anything else,
including picking a proxy. `download` calls it for every redirect, so every hop is checked. A
URL allowed to reach private addresses (`allow_private`) is unchanged.

**Still open, and written in the module doc:** a public name that the proxy's own DNS resolves
to an address on the proxy's network is fetched. This module never sees that address. Only a
direct connection, or a proxy that applies its own policy, closes that gap. WinHTTP was not
changed: it connects to the address it checked itself.

**Verified:** `a_plainly_private_url_is_refused_before_any_proxy_or_connection` (Unix only)
calls `get` after its deadline has passed. With the fix it gets `Private`; without the fix it
gets `Timeout`. So it shows that the check comes first, but not what a real proxy would have
done. On Windows the crate was only checked with clippy for `x86_64-unknown-linux-gnu`. The
test runs in CI on Linux and macOS. No proxy was run.
