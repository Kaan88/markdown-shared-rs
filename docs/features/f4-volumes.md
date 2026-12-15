# Volumes: drives, mounts, non-blocking probes and change notifications (`mdshared_app::volumes`)

Roadmap F4 (file manager M1 task 10; also used by Inbound for a folder's free-space bar).
`mdshared_app::volumes` lists mounted drives and volumes, queries their labels, file systems,
total/free space and stable identities off the UI thread with per-volume deadlines, persists a
small cache for instant first-frame drawing, and watches for arrivals, removals and changes
without running anything implicitly at startup. No new third-party dependency was added: it uses
the `windows-sys` and `libc` crates already in `mdshared-app`.

## Design

- **Fast enumeration (`enumerate_fast`).** Uses only cheap, local OS queries so a sidebar can
  populate drive rows before slow probes finish:
  - Windows: `GetLogicalDrives` + `GetDriveTypeW` (zero disk or network I/O).
  - Linux: reads `/proc/self/mountinfo` as raw bytes through the pure, cross-platform
    `volumes::mountinfo::parse_bytes` parser (skipping only non-UTF-8 or malformed lines, with
    octal unescaping, over-mount shadowing and pseudo-filesystem filtering) without calling
    `canonicalize` or reading sysfs on the caller thread.
  - macOS: `getfsstat(MNT_NOWAIT)` into caller-owned storage (avoiding `getmntinfo`'s shared
    static buffer).
- **First-frame cache (`encode_cache`, `decode_cache`, `write_cache`, `read_cache`,
  `seed_from_cache`).** A small human-readable UTF-8 INI-style format (`[volumes] version=1`,
  one `[volume]` section per entry, capped at `MAX_CACHED_VOLUMES = 256` entries and
  `MAX_CACHE_BYTES = 256 KiB`) storing roots, letters, kinds, labels, file systems,
  total/available/free bytes, volume GUIDs and remote UNC targets. `encode_cache` enforces
  `MAX_CACHE_BYTES` by dropping whole entries that would exceed the limit so anything written
  always reads back, and `read_cache` checks file size before reading and rejects oversized files
  with `InvalidData`. The application owns the file path and when to save. `seed_from_cache`
  seeds display metadata only when the cached `Kind` matches the freshly detected `Kind` (with
  `identity_confirmed = false`), and any successful probe replaces every identity and metadata
  field outright (absent values clear stale cached fields).
- **Process-wide bounded worker probes with deadlines (`VolumeProbe`, `PathVolumeQuery`).** All
  probes across the process share one scheduler capped at `MAX_CONCURRENT_PROBES = 64` live OS
  threads, with `LOCAL_PROBE_RESERVE = 16` slots reserved exclusively for known `Kind::Fixed`
  local volumes (determined from the live mount snapshot, so cache-seeded `Kind::Fixed` rows whose
  root and kind match fresh enumeration keep their reserved eligibility; network, removable,
  optical, RAM-disk and unclassified targets share the non-reserved pool).
  - **One live thread per physical mount root across all generations, separate from path queries:**
    exact-root probes (`VolumeProbe` and `PathVolumeQuery` for an exact known mount root) are
    bounded to one live OS thread per normalised mount root *across generations*. Result sharing is
    keyed separately (`"vol:<root>"` vs `"path:<norm>"`). If a thread for that root is already
    running — even an abandoned old-generation one — a new request never spawns a second thread: it
    attaches as a waiter only if result key, generation and kind all match, or queues behind the
    active thread (timing out as `ProbeStatus::NotResponding` at its own deadline if the active
    thread stays stuck). When the active thread returns, its slot frees and its result is delivered
    only to waiters whose generation, kind and expected remote target still match, otherwise
    discarded.
  - **Dedicated path-query pool (never takes a mount root's slot):** any `PathVolumeQuery` whose
    path is not an exact known mount root runs in the non-reserved path-query pool, deduplicated by
    normalised path, capped at `MAX_PATH_PROBES_PER_ENCLOSING = 2` live workers per enclosing key
    (drive letter, UNC share, known mount root, or `/`) and `MAX_UNCERTAIN_PATH_PROBES = 4` live
    workers overall, released only when the OS call returns. A stalled symlink or mount point under
    `/` or `C:\` therefore never blocks the root's `VolumeProbe` or another local path query, nor
    can it starve network, removable, or known-root probes. On Unix, the first standalone
    `PathVolumeQuery` triggers a background mount-table read on a worker thread (at most one seed
    worker active, retrying on spawn failure or empty enumeration) if `enumerate_fast` has not run
    yet (treating paths as uncertain until it lands, with zero caller-thread I/O).
  - **Minimal invalidation generations, mount-root-only history & global generation guard:** a
    mount's invalidation generation starts at `0` on first discovery and advances only on an actual
    invalidation of that root (removal, re-appearance after removal, `Kind` change, or conflicting
    confirmed `guid` / `remote_target`), so compatible first discoveries or concurrent discoveries
    of the same new nested mount never invalidate in-flight results. General refreshes and
    `VolumeEvent::Changed { root: None }` never bump unchanged mounts. Durable generation records
    are kept only for mount roots — never per path — so `last_gen` does not grow across distinct
    path queries. Each submission also captures the snapshot's global generation counter; when a
    late path query resolves to a different nested mount root whose invalidation generation is
    already newer than the captured counter (or whose already-discovered kind/identity conflicts),
    its result is rejected so it cannot overwrite the newer nested-mount identity. Known limit: if
    a same-kind drive is silently replaced without any watcher event and without a known `guid` or
    `remote_target`, the OS provides no signal to distinguish it until the in-flight probe
    completes.
  - **In-memory mount snapshot & nested mounts (zero caller-thread I/O):** `enumerate_fast`,
    completed probes (which also teach Windows nested mount roots such as `C:\mnt\archive\`,
    preserved across drive-letter enumerations while the enclosing drive stays present) and
    watcher events update an in-memory mount table. `PathVolumeQuery::start` searches longer nested
    mount roots before drive-letter roots with zero filesystem or drive API calls on the caller
    thread.
  - **No retained batches or wakes:** workers hold only weak waiter handles detached on timeout,
    cancellation or drop. Batches larger than the live cap queue excess targets onto returning
    workers. Fast local drives report `ProbeStatus::Ready` immediately; hung drives report
    `ProbeStatus::NotResponding` at `DEFAULT_PROBE_DEADLINE` (2 s). `PathVolumeQuery` queries
    `GetVolumePathNameW` + `GetDiskFreeSpaceExW` on Windows, `/proc/self/mountinfo`
    longest-prefix match + `statvfs` on Linux, and `statfs` on macOS.
- **Stable identity (`Volume::id`, `Volume::same_volume`, `find_same_volume`).** On Windows,
  local volumes are identified by `GetVolumeNameForVolumeMountPointW` (`\\?\Volume{...}\`), so
  the same USB stick is recognised if it reappears under another drive letter and a different
  stick on the same letter is distinguished. `Volume::identity_confirmed` distinguishes
  probe-confirmed identities from cached ones, and `find_same_volume` checks exact GUID matches
  across all volumes first, then exact remote targets, then mount root, preferring confirmed
  identities over cached ones in every pass. Mapped network drives resolve their UNC target via
  `WNetGetConnectionW` (including remembered disconnected shares via `ERROR_CONNECTION_UNAVAIL`),
  which both identifies the share across drive letters and classifies mapped drives as remote
  (`Volume::is_remote`). On Windows worker threads, `SetThreadErrorMode(SEM_FAILCRITICALERRORS |
  SEM_NOOPENFILEERRORBOX)` suppresses modal "Insert a disk" dialogs for empty optical drives. On
  Linux, sysfs `removable` checks and `/dev/disk/by-uuid` / `/dev/disk/by-label` lookups run on
  worker threads.
- **Change notifications (`VolumeWatcher`).** Nothing starts implicitly at startup: an
  application calls `VolumeWatcher::start(wake)` once it wants live updates (for example, after
  its first frame).
  - Windows: `VolumeWatcher::start` spawns a dedicated STA thread and returns immediately (never
    blocking on Win32 window creation or Explorer's `SHChangeNotifyRegister`); if background
    setup fails or the message loop exits unexpectedly, it queues `VolumeEvent::WatcherFailed`
    and wakes the caller. The thread waits on both a manual-reset Win32 shutdown event and window
    messages via `MsgWaitForMultipleObjects` (draining messages with `PeekMessageW`), so shutdown
    never depends on `PostMessageW` succeeding (while `Drop` signals the event and keeps
    `PostMessageW` as an extra nudge under the handle lock). The owning thread is solely
    responsible for teardown, unpublishing `hwnd` under the handle lock before deregistering
    `SHChangeNotify`, detaching userdata and destroying the window on every exit path. The hidden
    top-level message window listens to `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE`, and
    `DBT_DEVNODES_CHANGED` diffed against the previous `GetLogicalDrives` mask before storing
    the new mask) plus `SHChangeNotifyRegister` (`CSIDL_DRIVES`, `SHCNRF_NewDelivery`) for drive,
    media, network share and free-space notifications. Drive, media and share paths are copied
    while the notification is locked. Free-space notifications can describe a set of drives.
    For these and combined events involving a subscribed change, the watcher reports
    `Changed { root: None }` without trying to convert a path.
  - Linux: `poll(POLLPRI | POLLERR)` on `/proc/self/mountinfo` paired with a wakeup pipe for
    clean shutdown on drop, staying idle until the mount table changes.
  - macOS: polls `getfsstat(MNT_NOWAIT)` every two seconds on a background thread with a
    condition variable for instant shutdown on drop. TODO: replace with DiskArbitration callbacks
    when a macOS file manager needs instant mount notifications.

## Public API

In `mdshared_app::volumes` (requires `mdshared-app`'s default `full` feature):

- Types: `Volume`, `Kind`, `Space`, `ProbeStatus`, `VolumeId`, `VolumeEvent` (`#[non_exhaustive]`).
- Fast enumeration & matching: `enumerate_fast`, `seed_from_cache`, `find_same_volume`,
  `decode_drive_mask`, `drive_letter_of`, `windows_drive_root`.
- Workers: `VolumeProbe` (`start`, `start_with_deadline`, `running`, `pending`, `take`, `cancel`),
  `PathVolumeQuery` (`start`, `start_with_deadline`, `path`, `running`, `take`, `cancel`),
  `DEFAULT_PROBE_DEADLINE`, `MAX_CONCURRENT_PROBES`, `LOCAL_PROBE_RESERVE`,
  `MAX_IN_FLIGHT_PER_VOLUME`, `MAX_UNCERTAIN_PATH_PROBES`, `MAX_PATH_PROBES_PER_ENCLOSING`.
- Watcher: `VolumeWatcher` (`start`, `take`), `MAX_WATCHER_EVENTS`.
- Cache: `encode_cache`, `decode_cache`, `write_cache`, `read_cache`, `CACHE_VERSION`,
  `MAX_CACHED_VOLUMES`, `MAX_CACHE_BYTES`.
- Pure Linux mountinfo parser: `mountinfo::{MountEntry, parse, parse_bytes, parse_line,
  parse_line_bytes, unescape_bytes, is_network_fs, is_optical_fs, is_pseudo_fs, is_user_volume,
  classify_kind, volumes_from_entries, mount_for_path}`.

## Verification

- **Run on Windows:** headless unit tests (`mountinfo` parsing, octal escapes, over-mounts,
  longest-prefix lookup; cache round-trip, corrupt/hand-edited inputs, `MAX_CACHED_VOLUMES` cap,
  file round-trip; `seed_from_cache`; GUID and UNC identity matching across letters; deadline /
  `NotResponding`, cancellation and worker-panic tests with fake probers; `EventInbox`
  deduplication and overflow coalescing) and Windows-only live tests (`enumerate_fast`,
  `VolumeProbe` + `PathVolumeQuery` resolving real drive space, file system and `\\?\Volume{...}\`
  GUID, and `VolumeWatcher` hidden window start/drop). Windows tests also round-trip a real
  system drive PIDL, check null outputs and use a simulated lock to check path lifetime,
  exactly-once release and the free-space and combined-event bypasses.
- **Not run on Windows (compiled/checked only or left for CI):** Linux `linux.rs` (`statvfs`,
  `poll` on `/proc/self/mountinfo`) and macOS `macos.rs` (`getfsstat`, `statfs`, polling
  watcher) were not executed on Linux or macOS hosts; physical USB hot-plug, optical media
  insertion and live dead-SMB share stalls were not exercised against real hardware here.
