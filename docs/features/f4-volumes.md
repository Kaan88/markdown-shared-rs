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
  - Linux: reads `/proc/self/mountinfo` through the pure, cross-platform `volumes::mountinfo`
    parser (with octal unescaping, over-mount shadowing, pseudo-filesystem filtering and cheap
    sysfs `removable` hints).
  - macOS: `getmntinfo(MNT_NOWAIT)` serialised under a mutex.
- **First-frame cache (`encode_cache`, `decode_cache`, `write_cache`, `read_cache`,
  `seed_from_cache`).** A small human-readable UTF-8 INI-style format (`[volumes] version=1`,
  one `[volume]` section per entry) storing roots, letters, kinds, labels, file systems,
  total/available/free bytes, volume GUIDs and remote UNC targets. The application owns the file
  path and when to save. Malformed, hand-edited or future-version input degrades cleanly without
  panicking; decoded entries carry `ProbeStatus::Cached`.
- **Per-volume worker probes with deadlines (`VolumeProbe`).** Spawns one worker thread per
  volume (capped at `MAX_CONCURRENT_PROBES = 64`) plus one shared deadline watchdog thread
  (`DEFAULT_PROBE_DEADLINE = 2s`). Fast local volumes finish immediately and arrive on the first
  wake (`take()`), while a hung network share or slow optical drive reports
  `ProbeStatus::NotResponding` when its deadline expires without stalling fast drives or the
  window. Dropping or cancelling a probe stops further wakes immediately without blocking on hung
  OS calls.
- **Single-path volume query (`PathVolumeQuery`).** Runs the same non-blocking, deadline-bounded
  probe for the volume containing an arbitrary file or folder path (for example, Inbound's
  "This PC" free-space bar): `GetVolumePathNameW` + `GetDiskFreeSpaceExW` on Windows,
  `/proc/self/mountinfo` longest-prefix match + `statvfs` on Linux, `statfs` on macOS.
- **Stable identity (`Volume::id`, `Volume::same_volume`, `find_same_volume`).** On Windows,
  local volumes are identified by `GetVolumeNameForVolumeMountPointW` (`\\?\Volume{...}\`), so
  the same USB stick is recognised if it reappears under another drive letter and a different
  stick on the same letter is distinguished. Mapped network drives resolve their UNC target via
  `WNetGetConnectionW` (including remembered disconnected shares via `ERROR_CONNECTION_UNAVAIL`),
  which both identifies the share across drive letters and classifies mapped drives as remote
  (`Volume::is_remote`). On Windows worker threads, `SetThreadErrorMode(SEM_FAILCRITICALERRORS |
  SEM_NOOPENFILEERRORBOX)` suppresses modal "Insert a disk" dialogs for empty optical drives.
- **Change notifications (`VolumeWatcher`).** Nothing starts implicitly at startup: an
  application calls `VolumeWatcher::start(wake)` once it wants live updates (for example, after
  its first frame).
  - Windows: a hidden top-level Win32 message window on its own STA thread listening to
    `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`, `DBT_DEVICEREMOVECOMPLETE`, and
    `DBT_DEVNODES_CHANGED` diffed against `GetLogicalDrives` to catch virtual/mapped drives
    without PnP spam) plus `SHChangeNotifyRegister` (`CSIDL_DRIVES`, `SHCNRF_NewDelivery`) for
    drive, media, network share and free-space notifications.
  - Linux: `poll(POLLPRI | POLLERR)` on `/proc/self/mountinfo` paired with a wakeup pipe for
    clean shutdown on drop, staying idle until the mount table changes.
  - macOS: polls `getmntinfo(MNT_NOWAIT)` every two seconds on a background thread with a
    condition variable for instant shutdown on drop. TODO: replace with DiskArbitration callbacks
    when a macOS file manager needs instant mount notifications.

## Public API

In `mdshared_app::volumes` (requires `mdshared-app`'s default `full` feature):

- Types: `Volume`, `Kind`, `Space`, `ProbeStatus`, `VolumeId`, `VolumeEvent` (`#[non_exhaustive]`).
- Fast enumeration & matching: `enumerate_fast`, `seed_from_cache`, `find_same_volume`,
  `decode_drive_mask`, `drive_letter_of`, `windows_drive_root`.
- Workers: `VolumeProbe` (`start`, `start_with_deadline`, `running`, `pending`, `take`, `cancel`),
  `PathVolumeQuery` (`start`, `start_with_deadline`, `path`, `running`, `take`, `cancel`),
  `DEFAULT_PROBE_DEADLINE`, `MAX_CONCURRENT_PROBES`.
- Watcher: `VolumeWatcher` (`start`, `take`), `MAX_WATCHER_EVENTS`.
- Cache: `encode_cache`, `decode_cache`, `write_cache`, `read_cache`, `CACHE_VERSION`,
  `MAX_CACHED_VOLUMES`.
- Pure Linux mountinfo parser: `mountinfo::{MountEntry, parse, parse_line, unescape_bytes,
  is_network_fs, is_optical_fs, is_pseudo_fs, is_user_volume, classify_kind,
  volumes_from_entries, mount_for_path}`.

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
