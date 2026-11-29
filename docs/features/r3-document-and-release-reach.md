# What a document or a release build may reach (`updater`, `mdshared-md-render`, 2026-11-29, `fix/r3-app`, ROADMAP R3)

Four findings of the full review of 2026-11-27, which the owner decided to fix as behaviour
changes under one rule: a document or a release build does not reach outside its folder or the
user's machine, or honour a developer's hook, without saying so. Each is a change an
application can see; each section says what an application that relied on the old behaviour
does now. One commit each.

## Developer hooks in the environment (review minor 10)

**Before.** `updater::App::manifest_url` took the manifest from the environment variable named
by `App::manifest_env` in every build, and `mdshared-md-render`'s engine search took the
formula and diagram helper from `MDV_ENGINE` in every build. A variable left in the
environment, or set by another program that starts the application, chose what an installed
application downloads and runs, or which executable it hands a document's formulas to.

**After.** A debug build honours both as before. A release build honours them only after the
program says so in code:

- `mdshared_app::updater::allow_manifest_env()`: from then on `manifest_url` (and so `check`,
  `spawn_check`, `spawn_at_launch`) reads the variable. `updater::install_and_restart`, the
  `--install-update` entry point, calls it itself: the person typed that flag, and it is how the
  macOS runners try an installation against a trial manifest.
- `mdshared_md_render::allow_engine_env()`: from then on the engine search reads `MDV_ENGINE`
  again. `set_engine_path` still wins over it.

Both are process-wide, one-way, and additive; no signature changed. The alternative, debug
builds only with no opt-in, was rejected because two release uses are real: the macOS
installation trial (`tests/mac-update.sh` in mdedit sets `MDEDIT_UPDATE_MANIFEST` on a release
build run with `--install-update`), and mdedit's renderer build, which starts
`mdview --preview-server` with `MDV_ENGINE` set to the engine beside mdedit.

**Who is affected.**

- An application's normal update check in a release build ignores its `*_UPDATE_MANIFEST`
  variable and reads its own manifest. `--install-update` behaves as before. An application
  that wants a trial manifest in its window too calls `allow_manifest_env` behind a flag of its
  own. mdedit's `repair_manifest_url` reads the variable itself, so its Repair still honours it;
  that is mdedit's code to change if wanted.
- A release mdview started as `mdview --preview-server` by mdedit ignores the `MDV_ENGINE`
  mdedit sets, and looks for the engine beside mdview instead (none there: placeholders for
  formulas and diagrams), until mdview calls `allow_engine_env()` when it is started with
  `--preview-server`, or passes the path in code. mdedit's embedded preview calls
  `set_engine_path` and is not affected, except that a person's own `MDV_ENGINE` is no longer
  honoured there in a release build (it skips its own `set_engine_path` when the variable is
  set, so it then finds the engine by the sibling search, which is the same file).
- mdedit's CI preview test runs a release build with `MDV_ENGINE` set, and the toolkit's own
  `mdshared-md-render` integration tests did; their helper (`tests/common`) now hands the path
  over with `set_engine_path`.

**Tests.** `a_release_build_honours_the_named_manifest_only_once_it_is_allowed`,
`a_named_manifest_replaces_the_application_s_own_and_none_leaves_it` (`updater_tests.rs`),
`a_release_build_reads_mdv_engine_only_once_it_is_allowed` (`engine.rs`).

## One temporary per save (review minor 18)

**Before.** `settings::write_atomic` and `write_atomic_bytes` wrote every save of a file through
the one name `<name>.tmp`, created over whatever had that name. Two writers of one file (two
windows saving the session, two threads of the thumbnail cache storing one key) could write into
the same temporary at once and rename a mix of both into place.

**After.** Each save makes its own temporary, `<name>.<process id>.<number>.tmp` in the same
folder, with `File::create_new`: a name that is taken is left alone and the next number is
tried (up to 64), so no file is ever written over or removed. A failed write or rename removes
the temporary, as before. The last rename wins, whole. No signature changed.

**Leftovers.** A crash or a power cut between a save's creation of its temporary and its rename
leaves `<name>.<pid>.<n>.tmp` behind. A later successful save of `<name>` removes them: files in
its folder named `<name>.<digits>.<digits>.tmp` whose last change is more than 24 hours old, at
most 32 a save, errors ignored. Each successful save therefore lists its folder once. A leftover
of a file that is never saved again (a thumbnail cache key, say) stays.

**Who is affected.** Nothing that reads the saved files: the file at `<name>` is written as
before. Only the temporary's name changed. An application that looked for, or cleaned up,
`<name>.tmp` itself would no longer find it; none in the toolkit does (the runs folder lists
`.json` files, the thumbnail cache trims `.png` files). A file of the application's own that is
named like a temporary of a saved file would be removed by the sweep once a day old.

**Tests.** `two_writers_of_one_file_never_publish_half_a_file` (two threads saving 256 KiB
files twenty times each while a third reads),
`a_file_with_the_temporary_s_name_is_left_alone`,
`a_save_removes_old_temporaries_of_its_file_and_nothing_else`,
`one_save_removes_at_most_thirty_two_leftovers`, and the existing save tests now check that the
folder holds only the file. Two runs tests made a save fail by putting a folder at
`<record>.tmp`, which no longer blocks anything; they now refuse the write with a test-only
guard, `settings::refused::writes_to(path)` (`#[cfg(test)]`, this crate only).

## Hand-over paths without loss (review minor 13)

**Before.** The single-instance hand-over (`single::forward`, `Request::encode`, so
`single::forward_request`, `deliver_request`, `sister::send` and `deliver`) wrote each path as
a UTF-8 line through `to_string_lossy()` or `display()`. A Linux or macOS name that is not UTF-8,
or a Windows name with an unpaired surrogate, arrived garbled: the receiver answered `ok` and
opened nothing. `forward` skipped a name with a line feed, but `Request::encode` wrote it, so the
rest of the name was read as more lines: another path, or an option such as `?line=`.

**After.** A path that is valid Unicode with no line feed is sent byte for byte as before (one
ending in a carriage return now ends its line with CRLF in `Request::encode` too, as `forward`
already did). Any other goes as `?raw=<percent-escaped bytes>`: the path's own bytes on Unix,
its UTF-16 units as WTF-8 on Windows, written and read by hand in `sister::raw` rather than
through `OsStr::as_encoded_bytes`, whose form is not promised. `Request::parse` reads `?raw=`
as a path. A receiver that reads it answers `ok raw` (`ok doc raw` with a document); the full
protocol, including how a mixed selection first asks with a `?raw` line alone, is in
[SISTER.md](../SISTER.md#paths-a-line-cannot-carry). No signature changed; nothing was added to
the public API.

**Who is affected.** Between two builds with this change, such a path now opens. A new sender
and an older running receiver: the receiver opens nothing for such a path (it did not open the
garbled one either), and the sender is told, where before it got `ok`: `forward` returns false
(the application then opens the paths itself, so a selection with one such path opens in a new
window), and `deliver_request` / `sister::deliver` return `Older` (`send` false). A request for a
document beside such a path asks the receiver first and sends an older one nothing, so one that
knows documents and not `?raw=` never takes the document without its path. A selection
with ordinary paths beside such a path is not split: the older receiver gets none of it. An
older sender and a new receiver: nothing changes, since an older sender never writes `?raw`. A
`forward` of a path with a line feed now delivers it where it used to skip it (the test that
pinned the skip now pins the delivery). An application that builds or reads the message with
`Request::encode` and `Request::parse` itself gets the same: `?raw=` lines out, paths in.

**Tests.** `single/raw_tests.rs`: the encoding and that a Unicode path's message is unchanged
byte for byte; a name that is not Unicode reaching a new receiver unchanged, alone, in a mixed
selection, with options and in a 300-path selection sent in batches; a line feed that can no
longer add a path or an option; an older receiver (the old payload reader, which skips `?raw`)
that opens nothing, with `forward` false, `deliver_request` `Older` and the ordinary half not
sent. `sister/raw.rs`: escaping and WTF-8 against their inverses and malformed input. The names
are `cfg`'d: bytes `caf\xe9 \xff` on Unix, an unpaired U+D800 on Windows.

## No image downloads to this machine or the local network (review minor 5)

**Before.** `mdshared_fetch::Fetcher` had no rule on addresses: an image URL in a document made
the viewer GET `http://127.0.0.1:<port>/`, a router's page at `http://192.168.1.1/`, or any
host on the local network, directly, by a redirect or by a name that resolves there. The module
doc called it a product decision.

**After.** By default a `Fetcher` connects to no loopback (127/8, ::1), private (RFC 1918;
RFC 4193 fc00::/7 and the retired fec0::/10), link-local (169.254/16, fe80::/10), carrier-grade
NAT (100.64/10), "this network" (0/8), unspecified (::), benchmarking (198.18/15),
protocol-assignment (192.0.0/24), multicast (224/4, ff00::/8) or broadcast (255.255.255.255)
address, nor to an IPv6 address that carries such an IPv4 one (mapped, compatible, NAT64
`64:ff9b::/96`). 6to4 and Teredo addresses are not judged by the IPv4 one inside: they go through
relays on the internet, not to the local network. The rule judges addresses
after name resolution, on every hop, so a redirect or a name that resolves to such an address
fails like an unreachable server (`State::Failed`, retried after the usual delay). New:
`Fetcher::allow_private_addresses(&self, allowed: bool)`, which turns the rule off (and on again)
for downloads that start after it; call `retry_failed` after it to try failed URLs at once.
`fetch_file`, the updater's download, has no rule (its URL is the application's own, or one
the person typed; the macOS installation trial uses `https://localhost`).

Where the check sits, per transport (`address.rs`, `curl.rs`, `winhttp.rs`):

- **libcurl (Linux, macOS):** `CURLOPT_OPENSOCKETFUNCTION`. libcurl calls back after its own
  resolution, once per address it tries, with the address; a blocked one gets no socket, so no
  connection is made. Sound against DNS rebinding: there is no second lookup to win. A name with
  both kinds of address can load from the allowed one. The callback makes the socket itself
  (close-on-exec), which is why `libc` (`=0.2.191`, already in `Cargo.lock` for
  `mdshared-pty` and `mdshared-app`) is now a dependency of `mdshared-fetch` off Windows.
- **WinHTTP (Windows):** synchronous WinHTTP resolves, connects and sends in one call with no
  hook between, so the crate resolves the name itself (the system resolver, on a thread bounded
  by the download's deadline), refuses the name if any of its addresses is blocked, and pins the
  connection to one checked address with `WINHTTP_OPTION_RESOLUTION_HOSTNAME`, trying the next on
  a failed or timed-out connection. WinHTTP then never looks the name up; the `Host` header, SNI
  and the certificate check keep the URL's name. Sound against rebinding. While more than one
  address is left, an attempt's connect timeout is its share of what is left (at least 2 s), so a
  dead first address does not take the whole deadline; send and receive timeouts stay at the
  deadline. WinHTTP rounds the connect timeout up coarsely (measured: up to 4 s took 4 s, up to
  8 s took 8 s), so with several dead addresses fewer are tried than the shares suggest.
  Where setting the option fails (not every Windows build has it; the Windows 11 build these
  changes ran on does), the request fails with `Error::Unsupported` and nothing is sent: it never
  goes on unpinned while the rule is on. The earlier gap (a request checked on the crate's own
  resolution only) is closed, at the cost of every document image failing on such a build unless
  the application allows private addresses, which skips the check and the pin.
- **Proxies.** Through libcurl's environment proxy, the socket is the proxy's, and the proxy
  reaches the target by name where the crate cannot see it. A proxy on a blocked address (a local
  one such as `http://127.0.0.1:7890` is common) is let through: `proxy.rs` reads the variables
  libcurl reads (`http_proxy`, `https_proxy`, `all_proxy`, `no_proxy`; the crate sets no proxy of
  its own), resolves the proxy's host once per transfer, and the socket callback allows exactly
  those addresses on the proxy's port. For such a transfer the crate also sets `CURLOPT_PROXY` and
  an empty `CURLOPT_NOPROXY`, so libcurl cannot go direct and use the exemption to reach the
  proxy's port for a document. The target behind the proxy cannot be judged. A URL that itself says
  it is local (a blocked literal address, a `localhost` name) gets no exemption and so still fails.
  WinHTTP's own proxy setting (`netsh winhttp`) likewise reaches the target itself; the
  check is then on the crate's resolution of the name. A network where only the proxy can resolve
  names gets no document images on Windows unless the application allows private addresses.

**Who is affected.** An application that shows documents with images served from the user's
own machine or network (a local image server, an intranet wiki's pictures, a NAS) now shows the
failed placeholder for them until it calls `allow_private_addresses(true)`, for example behind a
setting. Images from public servers load as before. On Windows each download now resolves its
name once more on a short-lived thread before WinHTTP connects.

**Tests.** `address.rs`: every range and its neighbours, IPv6 with carried IPv4 addresses, a sweep
of the IPv4 space against the ranges written as prefixes, `localhost`, and (Windows) resolution
refusing a blocked address, a name with no address and a passed deadline. `tests.rs`: a document
URL to the loopback test server, by address and by `localhost`, fails with no connection made,
loads once allowed and fails again once disallowed; the update download has no rule;
(Windows) WinHTTP pinned to 127.0.0.1 reaches the server for the unresolvable `pinned.invalid`,
which shows the pin is honoured, and keeps the name in `Host`. Not run: the libcurl transport
(it was only compiled here; CI's Linux and macOS runners run the same tests), https through the
pin (no TLS server in the tests), a Windows build without the option (so its failure path is
untested), and any proxy. The proxy
decisions are pure functions tested on Windows (`proxy.rs`); no transfer through a real proxy was
made.

## Run and not run

Run on Windows 11: `cargo fmt --all --check`; the clippy and release test commands listed in
AGENTS.md (results in the report of 2026-11-29); `check-catalogue.sh` and `check-unsafe.sh`.
Type-checked, not run, for `x86_64-unknown-linux-gnu` and `x86_64-apple-darwin` with a stub
`pkg-config`: `mdshared-app` and `mdshared-fetch`. Not run on Linux or macOS. mdview and mdedit
were not built against these changes; each section says what they would have to do.
