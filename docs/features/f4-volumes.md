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
  total/available/free bytes, volume GUIDs and remote UNC targets. `read_cache` checks file size
  before reading and rejects oversized files with `InvalidData`. The application owns the file
  path and when to save. `seed_from_cache` seeds display metadata only when the cached `Kind`
  matches the freshly detected `Kind` (so a drive letter reused for a different kind never
  inherits stale metadata), and any successful probe replaces every identity and metadata field
  outright (absent values clear stale cached fields).
- **Process-wide bounded worker probes with deadlines (`VolumeProbe`, `PathVolumeQuery`).** All
  probes across the process share one scheduler capped at `MAX_CONCURRENT_PROBES = 64` live OS
  threads, with `LOCAL_PROBE_RESERVE = 16` slots reserved exclusively for non-remote targets so
  dead network shares cannot starve healthy local drives. Probes are deduplicated per mount root
  (or queried path): repeated refreshes against a stalled share attach as weak waiters onto the
  existing in-flight probe instead of spawning additional hung threads. Waiters detach on
  timeout, cancellation or drop, so abandoned OS calls never retain a batch or `wake` closure
  and release their thread slot only when the OS call actually returns. Batches larger than the
  live cap queue excess targets and run them on returning workers. Fast local drives report
  `ProbeStatus::Ready` immediately, while hung network or optical drives report
  `ProbeStatus::NotResponding` at `DEFAULT_PROBE_DEADLINE` (2 s). `PathVolumeQuery` runs the
  same non-blocking, deadline-bounded query for the volume containing an arbitrary file or folder
  path (`GetVolumePathNameW` + `GetDiskFreeSpaceExW` on Windows, `/proc/self/mountinfo`
  longest-prefix match + `statvfs` on Linux, `statfs` on macOS).
- **Stable identity (`Volume::id`, `Volume::same_volume`, `find_same_volume`).** On Windows,
  local volumes are identified by `GetVolumeNameForVolumeMountPointW` (`\\?\Volume{...}\`), so
  the same USB stick is recognised if it reappears under another drive letter and a different
  stick on the same letter is distinguished. `find_same_volume` checks exact GUID matches across
  all volumes first, then exact remote targets, and only falls back to mount root last. Mapped
  network drives resolve their UNC target via `WNetGetConnectionW` (including remembered
  disconnected shares via `ERROR_CONNECTION_UNAVAIL`), which both identifies the share across
  drive letters and classifies mapped drives as remote (`Volume::is_remote`). On Windows worker
  threads, `SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX)` suppresses
  modal "Insert a disk" dialogs for empty optical drives. On Linux, sysfs `removable` checks and
  `/dev/disk/by-uuid` / `/dev/disk/by-label` lookups run on worker threads.
- **Change notifications (`VolumeWatcher`).** Nothing starts implicitly at startup: an
  application calls `VolumeWatcher::start(wake)` once it wants live updates (for example, after
  its first frame).
  - Windows: `VolumeWatcher::start` spawns a dedicated STA thread and returns immediately (never
    blocking on Win32 window creation or Explorer's `SHChangeNotifyRegister`); if background
    setup fails, it queues `VolumeEvent::WatcherFailed` and wakes the caller. The thread creates
    a hidden top-level message window listening to `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`,
    `DBT_DEVICEREMOVECOMPLETE`, and `DBT_DEVNODES_CHANGED` diffed against the previous
    `GetLogicalDrives` mask before storing the new mask) plus `SHChangeNotifyRegister`
    (`CSIDL_DRIVES`, `SHCNRF_NewDelivery`) for drive, media, network share and free-space
    notifications.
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
  `DEFAULT_PROBE_DEADLINE`, `MAX_CONCURRENT_PROBES`, `LOCAL_PROBE_RESERVE`.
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
  GUID, and `VolumeWatcher` hidden window start/drop).
- **Not run on Windows (compiled/checked only or left for CI):** Linux `linux.rs` (`statvfs`,
  `poll` on `/proc/self/mountinfo`) and macOS `macos.rs` (`getmntinfo`, `statfs`, polling
  watcher) were not executed on Linux or macOS hosts; physical USB hot-plug, optical media
  insertion and live dead-SMB share stalls were not exercised against real hardware here.
