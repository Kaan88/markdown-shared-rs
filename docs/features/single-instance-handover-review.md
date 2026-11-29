# Single-instance hand-over review (`mdshared-app`)

File selections commit once across batches of at most 256 paths and 1 MiB, with an
8 MiB limit for the whole selection. The sender skips paths it cannot frame; an
empty selection is acknowledged as a no-op. The authenticated endpoint keeps its
private directory checks, with a fallback in the user's runtime area when the
settings folder cannot hold it. `single::port_file` again names the legacy decimal
record. `Delivery::Older` does not imply a fileless document.

An owned Unix decimal port and a live bare connection can detect an unmodified
legacy build without ever sending it a payload. A deferred listener reserves its
lifetime lock without making senders wait on the publication gate. When it
publishes, it attempts to remove the legacy Unix record it replaced. The startup
and wire deadline tests advance a manual clock rather than waiting for seconds
to pass. See [SISTER.md](../SISTER.md#the-wire-format) for the limits and locations.

Verified on Windows with Rust 1.99.1: 723 unit tests and the crash-hook integration
test for `mdshared-app`, including the simulated private-directory fallback; 41
unit tests passed with default features off. Formatting, catalogue, workspace
release Clippy and tests, and the separate CI feature checks passed.
Linux and macOS `mdshared-app` code and tests were type-checked from Windows.
Unix runtime fallback, lockless legacy detection and record retirement were not
run locally. Neither real applications nor FAT/exFAT, drvfs or SMB mounts were tested.

Follow-up: an unavailable publication or lifetime lock now tries the private runtime
fallback; contention never does. Both endpoint locations are keyed by settings folder.
Unix checks the same `/run/user/<uid>` and `/tmp` locations across launch environments.
Idle `/tmp` registrations can be cleaned by the system; there is no keepalive thread.
A nonempty selection with no frameable paths now returns false. Larger selections get
one millisecond of acknowledgement time per path above 256, up to ten seconds total.
Windows passed 725 `mdshared-app` unit tests and the crash-hook integration test,
including injected errors at both registration locks and the contention check.
Formatting, catalogue, workspace release Clippy and tests, and the separate CI
feature checks passed. Linux and macOS were type-checked; the Unix environment
and symlink regressions are for native CI. No real network filesystem was used.

Re-review: a primary record or a lock that might still be held prevents fallback
after a claim error. macOS uses its system-provided private user temp directory.
Linux builds with a sandbox-private `/tmp` cannot share that fallback with the
host. Unix runtime-base tests exercise mode, link and owner checks with scratch
directories, without changing the process's privileges. The injected primary
failure and clear-primary fallback tests passed on Windows, as did formatting,
catalogue, the 2,557 workspace release tests and the separate CI feature checks.
Linux and macOS code and tests were type-checked, not run. No real network
filesystem was used.
