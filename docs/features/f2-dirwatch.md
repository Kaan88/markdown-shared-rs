# A watcher that says what changed (`mdshared_app::dirwatch`)

`watch::FileWatcher` says only "something in this folder". A file manager needs one change per
entry, so `dirwatch` watches one folder (not its subfolders) and reports `dirlist::Change`
values that `Listing::apply` takes directly, a `Signal::Rescan` after an overflow, or a
`Signal::Lost` when the folder itself is gone. It is built on the `notify` crate the workspace
already names; no dependency was added.

**The model, and the edge.** `Coalescer` has no clock and no disk. Raw events arrive through
`push(RawChange, Instant)` and leave through `flush(now)` as `Verdict`s that name paths;
`deadline()` says when the open burst may be reported (the last event plus the debounce, and at
most `MAX_WAIT` after its first event), and a flush before it gives nothing. The rules are the
ones the roadmap asked for:

- create then modifies is one `Created`;
- create then remove is nothing (the list never saw it);
- remove then create (or remove then modify) is one `Modified`;
- a rename chain `a` to `b` to `c` is one `Renamed { from: a, to: c }`;
- a burst of modifies is one `Modified`;
- a rescan or a lost watch clears what was pending and reports only itself.

A report is ordered for application, not by path: whatever takes a name away (a rename's old
name, or a removal) comes before whatever puts an entry under that name (a creation, a
modification, or a rename's new name). A backup on save (`f` to `f~`, then a new `f`) is
therefore the rename followed by the creation; log rotation moves the oldest file first; a
rename onto an existing name removes that name where the platform reports no removal. When the
verdicts form a cycle — two renames that swap their names through a temporary one — only the
renames in the cycle are broken into a removal and a modification, and the disk decides whether
each name is there; an unrelated rename stays a rename, so the selection can follow it. The
order is the same for the same events: among the verdicts that can go next, the first one seen
goes. The puts are indexed by path and the next verdict comes from a heap. A pure test checks
that a report preserves 20,000 removals and renames; it does not assert a runtime.

Windows reports separate, untracked rename halves, paired oldest first. The Linux adapter keeps
inotify's cookies and ignores the redundant tracked `Both` notification from notify 8.2.1.
A tracked half never pairs with a different cookie or an untracked half. An old name still
waiting at flush is removed; a new name without its old name is created. An explicit complete
rename does not consume a waiting old name. The public coalescer ignores an immediate echo
of just-paired untracked halves if nothing has brought the old name back. An ambiguous match
later in the same burst requests a rescan instead of guessing which names to remove. Repeated
complete renames without untracked halves are processed in order. FSEvents can report
a rename without saying which side it is. That requests a rescan, so a case-only rename is
resolved using directory names, not two successful metadata lookups.

**The watcher.** `DirWatcher::new(folder, wake)` waits for registration. A backend owner holds
the native watcher; a separate worker waits on a condition variable, detaches batches before
coalescing them, reads metadata, and publishes signals. Each queue and the worker's accumulated
burst have a limit of 4,096 items. Overflow collapses to a rescan; a lost watch supersedes a
pending rescan. Waking is `FileWatcher`'s: call `woken()` before `take()` to re-arm it.
`with_debounce` takes a quiet period of the caller's choice; `MAX_WAIT` (one second) caps the
coalescer's deadline from the first callback, not OS delivery or filesystem I/O.

The root the OS watcher is given is worked out once, at start: `std::path::absolute` on Windows
and Linux, `canonicalize` on macOS. Every event path is compared against that root as it is and
rewritten as the caller's folder joined with the event's own file name, so the list's exact
matching works where the platform spells paths another way (macOS FSEvents reports
`/private/var/...` for a folder given as `/var/...`). The callback does no disk I/O. The worker
reads under the captured root and rewrites only the reported path, so changing the working
directory cannot redirect its metadata reads. A path whose parent is not the root is dropped.

Drop stops delivery, then signals native teardown without waiting for either thread. A
filesystem call already in progress may keep its thread occupied. At most 64 watcher worker
pairs may be outstanding per process. Each pair keeps its slot until **both** the backend
owner and the metadata worker exit, including after drop. The builder returns
`WouldBlock` at the limit; the older constructors still return `None`. Only `NotFound` counts as
absence in a metadata read: a creation that vanished is dropped, and a modification or rename
whose destination vanished becomes a removal. Other errors invalidate the incremental batch
and request a rescan.

The watched folder itself being deleted or renamed is a lost watch: Linux reports it on the
folder's own path (`DELETE_SELF`, `MOVE_SELF`). The callback only says the folder may be gone;
the worker confirms it before the application hears anything — the folder is not there, or it
is not the same folder on Unix (the device and inode of the followed directory, checked on
both sides of registration) — and reports `Signal::Lost`. The application can drop that
watcher and start a fresh one if the folder is available again. If the original folder is
still present, a rescan is the fallback. Without periodic reconciliation this is event-driven.

**Periodic reconciliation.** On Windows the default is 30 seconds: missed changes are
eventually found without constantly reading large or remote folders. It is off by default
on other platforms. `reconcile_interval(None)` or zero disables it; positive intervals
below one second are rounded up to one second. The worker waits for the native owner to
acknowledge its re-registration attempt before doing a strict directory read. It can still
handle native events while waiting. On a reported restart failure or after two seconds
without acknowledgement, the worker continues with scans only. A late acknowledgement
does not schedule another restart. A slow read cannot stack up more reads. A pending native
burst settles first. If callbacks arrive during the read or diff, the worker reconciles
untouched paths and leaves the touched paths (both ends of a rename) to native events or
a later scan. This lets a native rename transfer selection without hiding missed changes
to unrelated paths. The event queue bounds how many paths can be tracked; overflow falls
back to one plain `Rescan` without installing a racing snapshot. Confirmed `Lost` takes
precedence over that reset. When an exact snapshot races a rename, the worker reports the
settled native changes followed by a plain `Rescan`, without waiting for a rename-free scan.

With `initial_entries` from the caller's unfiltered list, the worker starts with that
baseline and keeps it in step with the changes it reports. When it needs a new baseline,
the first complete read queues `Rescan` with the exact entries used for comparison.
Call `woken()` and `take_with_snapshot()` to drain both atomically; install the snapshot
for that `Rescan` and then apply later signals in order. As before, an unaccompanied `Rescan`
requires an independent read. Legacy `take()` discards a supplied snapshot and returns a
standalone `Rescan`; recovery does not assume that the independent read installed the worker's
entries, and the next complete scan offers a fresh snapshot. That can mean two directory
reads every interval even when nothing changed: the worker's scan and the caller's reread.
Use `take_with_snapshot()` to avoid the second read when a snapshot is available.
Once a baseline is shared, later reads report removals, creations and metadata changes
through `Changed`. No rename
identity is inferred from a snapshot.
An incomplete read is never used as a snapshot. If opening the root says it no longer
exists or is not a directory, the worker reports `Lost`. Native notification failures are
still not observable as such, and snapshots cannot recover changes that happen and undo
themselves between reads.

**Public API.** `DirWatcher` (`new`, `with_debounce`, `builder`, `folder`, `take`,
`take_with_snapshot`, `woken`),
`DirWatcherBuilder` (`debounce`, `reconcile_interval`, `initial_entries`, `start`), `Signal`
(`Changed(Change)`, `Rescan`, `Lost`), `Coalescer` (`new`, `with_max_wait`, `push`, `flush`,
`deadline`, `is_idle`), `RawChange`, `Verdict`, `DEBOUNCE` and `MAX_WAIT`. No existing public
signature, field or variant changed.

Tests: `dirwatch_tests.rs`, `dirwatch_model_tests.rs` and
`dirwatch_watcher_tests.rs`. The pure tests cover the coalescing rules, the debounce and
the longest wait, a burst that cancels out leaving no stale wait, order and deduplication,
unpaired renames, a name created where another was renamed away, two renames onto one name, a
cycle beside an unrelated rename, the folder itself, paths outside the folder, lost and rescan,
the `notify` translation of every event kind (rescan, create, remove, modify, the two rename
halves, a pair, macOS' single path, access, an error, the folder itself), the path rewriting
(the root the watcher was given versus the folder the caller named, macOS' canonical root, a
path outside), the verdict to `Change` reading, the wake contract, and 20,000 removals and
renames in one report. The model tests are the cases a review asked for: backup on save, log
rotation, a swap through a temporary name, a rename onto an existing name then removed, a name
created and renamed onto an existing one then removed, a name moved in onto an existing one
then removed, an inotify rename onto an existing name that moves again, a chain that leaves the
folder, and a random model: 2,000 seeds per style with the operations of create, remove,
modify, rename, swap, backup, chain, move in and move out on a made-up disk; each run advances
a clock so reports are split by the quiet period and the longest wait; Windows reports the
removal of an overwritten name, the legacy untracked path can receive echoes, and the model
also exercises modifications of touched paths; every verdict is resolved through the made-up
disk and applied to a `Listing`. The list must equal the disk in names and generations. Separate
synthetic adapter tests cover tracked inotify moves and ambiguous spellings. Channel gates
check teardown and metadata-worker shutdown, and the Windows real-disk test waits for the
expected listing until its outer deadline, then compares with a fresh read.

Initial implementation's fail-before evidence, each test seen failing under a change with the file
restored afterwards. Before the ordering fix, the model's first seed, backup, rotation and swap
failed; before the displaced-name fix, the rename-onto-then-removed and chain tests failed; the
inotify chain test requires the chain's verdict shape. Under mutations of this round: no
dependency ordering failed the backup, rotation, swap, random and created-beside-rename tests;
no cycle split failed the swap and the random test; no removal for a landed-on name failed the
rename-onto-then-removed, chain and random tests; no removal for a renamed-away created name
failed the created-at-the-new-name and random tests; no rename pair remembered failed the
inotify chain and random tests; macOS' pair read as removal plus creation failed its adapter
test; a path not rewritten as the folder failed the canonicalised-folder test; no stop check
between reads failed the two-reads test; a drop that waits failed the drop test; reporting after
the stop failed the drop test's wake assertion; an ignored error failed the rescan test; an
ignored folder event failed the lost test; and an ignored longest wait failed the wait test.
This round: the two hole-2 tests and the random model failed before the fix that keeps a landing
name's removal; a chain leaving the folder failed before the first name's removal was reported;
the burst-that-cancels test failed before the wait was reset; the random model also found a
rename chain whose last hop left the folder and lost the first name; the 20,000-verdict test
took 27 s with the quadratic edge loop and is held to a few seconds; splitting every rename
with a cycle failed the cycle-only test; per-event canonicalisation failed the path-rewriting
tests; always-lost and never-lost failed the two folder-loss tests.

Run on Windows 11, debug profile: `cargo fmt --all --check`, `cargo clippy --workspace
--all-targets --features mdshared-ui/host,mdshared-ui/a11y -- -D warnings`, `cargo test
--workspace --features mdshared-ui/host,mdshared-ui/a11y --no-fail-fast -- --skip
explorer_tests`, and `cargo clippy --target x86_64-unknown-linux-gnu -p mdshared-app
--all-targets -- -D warnings`.

Known behaviours and limits for later:

- A rename that happens entirely outside the folder, or into it from outside, is seen by one
  side only and reported as a creation or a removal, as the platform allows.
- On macOS a side-less rename requests a rescan, not a pair that transfers selection.
- On Windows notify 8.2.1 can return success even when the initial `ReadDirectoryChangesW` call
  fails. Zero-byte overflows and terminal read failures can also go unreported. `DirWatcher`
  cannot distinguish these from a quiet watch. The periodic full read and watch restart work
  around those failures without changing notify.
- The watcher reads each changed path's details on its own thread; a dead network path can hold
  that thread for as long as the system takes to answer, but it never holds the window, and the
  drop does not wait for it.
- No subfolders are watched. An entry's change of kind (a file becoming a folder) is read as a
  change of its details, which `Listing::apply` replaces in place.

## Left open from the Astra review (2026-11-26)

- **#9 — Fixed.** Relative paths are resolved under the captured root before restoring the
  caller's path spelling.
- **#10 — Mitigated by periodic recovery.** Native notifications with 8.3 short names can still
  produce a duplicate or leave the long-name row stale until a complete read corrects the list.
  The native path does not expand a removed alias.
- **#11 — Open.** `dirlist::read_checked` skips errors after enumeration opens. Reconciliation
  now has a private strict scan; the caller-facing best-effort API and manual `Rescan` recovery
  are unchanged.
- **#12 — Fixed.** The worker tests use gates and observe exit, the disk test waits for the
  expected listing, and the 20,000-verdict test checks correctness rather than wall time.

Astra follow-up verification: Windows fmt, workspace Clippy and workspace tests (`host,a11y`,
skip `explorer_tests`) passed under Rust 1.99.1; the catalogue check passed. The workspace
suite passed 2,379 tests (45 ignored, four filtered out). The default Rust 1.100.0 instead
flagged an unchanged `needless_range_loop` in `sections_tests.rs`. Synthetic regressions for
ambiguous renames, wrong cookie pairing, repeated complete renames, metadata errors and queue
overflow failed before their fixes; a synchronous teardown mutation failed the gated drop
test. The `mdshared-app` tests type-checked for Linux x86-64 and macOS ARM64, but were not
 run there. No disconnected share or Windows backend failure was reproduced, and no
application was tested.

Re-review verification: Windows Rust 1.99.1 fmt and both Clippy checks passed (workspace with
`host,a11y`, and `mdshared-app` with no default features). The Windows all-features
`mdshared-app` tests passed (650 passed, one ignored); the catalogue check passed. The
delayed-echo and temp-collision tests failed before their fixes. Removing the periodic wake
deadline or the owner cap failed the corresponding fake-backend test. Linux x86-64 Clippy
passed with the `pkg-config` stub on Rust 1.100.0, without linking or running anything for
Linux. The reconciliation test uses a silent fake backend; it does not reproduce a native
overflow or stalled SMB share. macOS was not checked in this round.

Second re-review: all six checks passed (Windows Rust 1.99.1 fmt, workspace and
no-default-features Clippy, all-features `mdshared-app` tests with 655 passed and one
ignored, Linux x86-64 Clippy with the stub, and the catalogue check). Fake-clock or
channel-gated regressions failed when scan ordering, snapshot invalidation, the shared
permit, or restart acknowledgement was disabled. Linux was type-checked only; macOS and
real Windows restart failures, overflows and blocked network calls were not exercised.

Third re-review: all six checks passed on Rust 1.99.1, including 658 Windows tests
(one ignored) and Linux x86-64 Clippy with the `pkg-config` stub. The fake-clock tests
reproduced busy-scan starvation, the missing overflow reset, and the hung restart
before the fixes. No native hung restart or continuously changing directory was
reproduced; Linux tests were not run and macOS was not checked.
