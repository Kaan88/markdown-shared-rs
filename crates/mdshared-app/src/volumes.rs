//! Mounted drives and volumes: their mount roots, letters, kinds, labels, file systems, total
//! and free space, stable identities, cached snapshots, and arrival/removal notifications.
//!
//! A dead network share or an empty optical drive can hang synchronous OS queries (`statvfs`,
//! `GetDiskFreeSpaceExW`, `GetVolumeInformationW`) for tens of seconds. This module splits fast,
//! local enumeration from slow per-volume metadata probes so a window never stalls:
//!
//! - [`enumerate_fast`] lists the currently mounted volumes using only cheap, local queries
//!   (`GetLogicalDrives` + `GetDriveTypeW` on Windows, `/proc/self/mountinfo` on Linux,
//!   `getmntinfo(MNT_NOWAIT)` on macOS). It touches no remote servers and spins up no optical
//!   media, so a sidebar can draw drive rows in its first frame.
//! - [`encode_cache`] / [`decode_cache`] (and [`write_cache`] / [`read_cache`]) persist letters,
//!   roots, kinds, labels, file systems, GUIDs, remote targets and last free space in a small
//!   text file whose path and save schedule belong to the application. [`seed_from_cache`] merges
//!   a loaded cache into a fresh [`enumerate_fast`] list so the first frame shows labels and space
//!   before any worker finishes.
//! - [`VolumeProbe`] probes labels, total/free space, file systems, volume GUID paths and remote
//!   UNC targets on worker threads, one per volume, each bounded by a deadline
//!   ([`DEFAULT_PROBE_DEADLINE`]). Fast local drives report [`ProbeStatus::Ready`] immediately
//!   with a wake, while a hung network or optical drive reports [`ProbeStatus::NotResponding`]
//!   when its deadline expires instead of blocking the caller or other volumes.
//! - [`PathVolumeQuery`] runs the same non-blocking, deadline-bounded query for the single volume
//!   containing an arbitrary file or folder path (for example, a free-space bar for one folder).
//! - [`VolumeWatcher`] watches for volume arrivals, removals and changes on a background thread
//!   and wakes the caller. Nothing starts implicitly at startup: call [`VolumeWatcher::start`]
//!   only once the application wants live updates (for example, after its first frame).
//!
//! # Volume identity
//!
//! Drive letters and mount points can change across unplug/replug cycles. Where the system
//! provides one, each [`Volume`] carries a stable `guid` (on Windows the volume GUID path from
//! `GetVolumeNameForVolumeMountPointW`, such as `\\?\Volume{...}\`; on Linux the filesystem UUID
//! when readable from `/dev/disk/by-uuid`; on macOS the non-zero `f_fsid`) and, for network
//! drives, a `remote_target` (on Windows the UNC path from `WNetGetConnectionW`, which also marks
//! mapped drives as remote; on Unix the remote mount source such as `//server/share` or
//! `host:/export`). [`Volume::id`] returns the strongest available [`VolumeId`], and
//! [`Volume::same_volume`] recognises the same USB stick under a different letter or the same
//! share mapped under another letter.
//!
//! # Platform notes
//!
//! - **Windows:** [`enumerate_fast`] calls `GetLogicalDrives` and `GetDriveTypeW`. Probes call
//!   `GetVolumeInformationW`, `GetDiskFreeSpaceExW`, `GetVolumeNameForVolumeMountPointW` and
//!   `WNetGetConnectionW` with `SetThreadErrorMode` suppressing modal "Insert a disk" dialogs.
//!   [`VolumeWatcher::start`] spawns a dedicated STA thread and returns immediately (never
//!   blocking on Explorer or `SHChangeNotifyRegister`); that thread creates a hidden top-level
//!   message window that listens to `WM_DEVICECHANGE` (`DBT_DEVICEARRIVAL`,
//!   `DBT_DEVICEREMOVECOMPLETE`, and `DBT_DEVNODES_CHANGED` diffed against `GetLogicalDrives`)
//!   plus `SHChangeNotifyRegister` for drive, media, network share and free-space events,
//!   emitting [`VolumeEvent::WatcherFailed`] if window creation fails.
//! - **Linux:** [`enumerate_fast`] parses `/proc/self/mountinfo` as raw bytes (skipping only
//!   malformed or non-UTF-8 lines, exposed purely in [`mountinfo`] for cross-platform testing)
//!   without calling `canonicalize` or reading sysfs on the caller thread. Probes call `statvfs`,
//!   check sysfs `removable`, and read `/dev/disk/by-uuid` and `/dev/disk/by-label` on worker
//!   threads. [`VolumeWatcher`] waits on `/proc/self/mountinfo` with `poll(POLLPRI | POLLERR)`
//!   and a wakeup pipe, so it stays idle until the mount table changes.
//! - **macOS:** [`enumerate_fast`] calls `getfsstat(MNT_NOWAIT)` into caller-owned storage.
//!   Probes call `statfs` on workers. [`VolumeWatcher`] polls `getfsstat(MNT_NOWAIT)` every two
//!   seconds on a background thread until dropped (TODO: DiskArbitration callbacks when a macOS
//!   file manager needs instant wakeups).
//!
//! # Deliberately not here
//!
//! - No drawing, icons or localized labels: the application formats drive rows, free-space bars
//!   and "Not responding" text in its own language and palette.
//! - No automatic mounting, unmounting, ejecting or formatting of volumes.
//! - No implicit background threads at startup: neither [`enumerate_fast`] nor cache decoding
//!   starts any thread or window.
//! - No file listing ([`crate::dirlist`]) or folder watching ([`crate::dirwatch`]).

mod cache;
pub mod mountinfo;
mod worker;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod other;
#[cfg(windows)]
mod windows;

#[cfg(test)]
mod tests;

use std::io;
use std::path::{Path, PathBuf};

pub use cache::{
    CACHE_VERSION, MAX_CACHE_BYTES, MAX_CACHED_VOLUMES, decode_cache, encode_cache, read_cache,
    write_cache,
};
pub use worker::{
    DEFAULT_PROBE_DEADLINE, LOCAL_PROBE_RESERVE, MAX_CONCURRENT_PROBES, MAX_IN_FLIGHT_PER_VOLUME,
    MAX_PATH_PROBES_PER_ENCLOSING, MAX_UNCERTAIN_PATH_PROBES, PathVolumeQuery, VolumeProbe,
};

/// Maximum queued events held by a [`VolumeWatcher`] before coalescing to a general refresh.
pub const MAX_WATCHER_EVENTS: usize = 256;

/// What kind of drive or mount a [`Volume`] is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    /// A fixed internal or local disk (such as a local SSD or hard drive).
    Fixed,
    /// A removable drive (such as a USB stick or memory card).
    Removable,
    /// A network share or mapped network drive (SMB, NFS, AFP, WebDAV, SSHFS).
    Network,
    /// An optical drive (CD, DVD, Blu-ray).
    Optical,
    /// A RAM-backed disk.
    RamDisk,
    /// A drive whose kind the system did not recognise or could not report.
    Unknown,
}

impl Kind {
    /// True when this kind represents a network-backed mount.
    pub fn is_remote(self) -> bool {
        matches!(self, Kind::Network)
    }

    /// The stable lowercase keyword used in the cache format.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Fixed => "fixed",
            Kind::Removable => "removable",
            Kind::Network => "network",
            Kind::Optical => "optical",
            Kind::RamDisk => "ramdisk",
            Kind::Unknown => "unknown",
        }
    }

    /// Parses a keyword produced by [`Kind::name`]. `None` for any unknown text.
    pub fn from_name(name: &str) -> Option<Kind> {
        match name.trim() {
            "fixed" => Some(Kind::Fixed),
            "removable" => Some(Kind::Removable),
            "network" => Some(Kind::Network),
            "optical" => Some(Kind::Optical),
            "ramdisk" => Some(Kind::RamDisk),
            "unknown" => Some(Kind::Unknown),
            _ => None,
        }
    }
}

/// Capacity and free space of a volume, in bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Space {
    /// Total capacity of the volume in bytes (scoped to the calling user where quotas apply).
    pub total: u64,
    /// Free bytes available to the calling user (accounting for quotas and reserved blocks).
    pub available: u64,
    /// Total free bytes on the volume (may exceed `available` when root-reserved blocks or quotas
    /// apply).
    pub free: u64,
}

impl Space {
    /// Bytes considered used relative to the calling user's quota (`total.saturating_sub(available)`),
    /// matching the standard "X free of Y" bar display.
    pub fn used(self) -> u64 {
        self.total.saturating_sub(self.available)
    }

    /// Used share of the volume in `0.0..=1.0`. Returns `0.0` when `total == 0`.
    pub fn used_fraction(self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (self.used() as f64 / self.total as f64).clamp(0.0, 1.0) as f32
    }
}

/// Freshness and reachability of a [`Volume`]'s probed details (`label`, `file_system`, `space`,
/// `guid`, `remote_target`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ProbeStatus {
    /// Only fast enumeration has run; no probe has completed yet.
    Pending,
    /// Restored from the cache file; a live probe has not completed yet.
    Cached,
    /// The probe completed and the volume responded.
    Ready,
    /// The probe did not finish before its deadline (for example, a dead network share or an
    /// unresponsive optical drive).
    NotResponding,
    /// The mount exists in enumeration, but the media or volume could not be queried (for example,
    /// an empty optical drive, an unformatted partition, or denied access).
    Unavailable,
}

/// Stable identity of a volume across mount points or drive letters.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum VolumeId {
    /// A volume GUID path (Windows `\\?\Volume{...}\`), filesystem UUID (Linux), or filesystem id
    /// (macOS) that stays the same if the device mounts under another letter or directory.
    Guid(String),
    /// A network share's remote target (Windows UNC path `\\server\share`, or Unix remote source
    /// such as `//server/share` or `host:/export`).
    Remote(String),
    /// The mount root path itself, used when neither a GUID nor a remote target is known.
    Root(PathBuf),
}

impl VolumeId {
    /// True when `self` and `other` refer to the same volume identity, comparing GUIDs and remote
    /// targets without regard to ASCII case or trailing slashes.
    pub fn same(&self, other: &VolumeId) -> bool {
        match (self, other) {
            (VolumeId::Guid(a), VolumeId::Guid(b)) => eq_ascii_trimmed(a, b),
            (VolumeId::Remote(a), VolumeId::Remote(b)) => eq_remote(a, b),
            (VolumeId::Root(a), VolumeId::Root(b)) => same_root(a, b),
            _ => false,
        }
    }
}

/// One mounted drive or volume and whatever details are currently known about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    /// The mount root path: `C:\` on Windows, `/` or `/mnt/usb` on Linux, `/` or `/Volumes/USB`
    /// on macOS.
    pub root: PathBuf,
    /// On Windows (or for Windows drive-root paths), the uppercase ASCII drive letter (`'C'`).
    /// `None` for mount points without a drive letter and on Unix.
    pub letter: Option<char>,
    /// What kind of drive or mount this is.
    pub kind: Kind,
    /// The volume label (for example `"Windows"` or `"BACKUP"`), when known and non-empty.
    pub label: Option<String>,
    /// The file system name (for example `"NTFS"`, `"exFAT"`, `"ext4"`, `"apfs"`), when known.
    pub file_system: Option<String>,
    /// Total, available and free space in bytes, when probed or restored from cache.
    pub space: Option<Space>,
    /// Stable volume GUID path (Windows `\\?\Volume{...}\`), filesystem UUID (Linux), or
    /// filesystem id (macOS), when known.
    pub guid: Option<String>,
    /// Remote network target (Windows UNC `\\server\share`, or Unix remote source), when known.
    pub remote_target: Option<String>,
    /// True only when `guid` or `remote_target` was confirmed by a live OS probe for this mount,
    /// rather than seeded from a cache file. [`find_same_volume`] prefers confirmed identities
    /// over cached ones in every matching pass.
    pub identity_confirmed: bool,
    /// Current state of the slow details.
    pub status: ProbeStatus,
}

impl Volume {
    /// Builds an unprobed ([`ProbeStatus::Pending`]) volume from its mount `root` and `kind`,
    /// extracting an uppercase Windows drive letter if `root` is a drive-letter root (`C:\` or
    /// `C:`).
    pub fn fast(root: PathBuf, kind: Kind) -> Volume {
        let letter = drive_letter_of(&root);
        Volume {
            root,
            letter,
            kind,
            label: None,
            file_system: None,
            space: None,
            guid: None,
            remote_target: None,
            identity_confirmed: false,
            status: ProbeStatus::Pending,
        }
    }

    /// True when this volume is a network mount, either by its reported [`Kind`] or because it
    /// resolved to a remote UNC/network target (including mapped drives).
    pub fn is_remote(&self) -> bool {
        self.kind.is_remote() || self.remote_target.is_some()
    }

    /// The strongest stable identity known for this volume: [`VolumeId::Guid`] if `guid` is set,
    /// else [`VolumeId::Remote`] if `remote_target` is set, else [`VolumeId::Root`].
    pub fn id(&self) -> VolumeId {
        if let Some(guid) = self.guid.as_deref().filter(|s| !s.trim().is_empty()) {
            return VolumeId::Guid(guid.trim().to_string());
        }
        if let Some(remote) = self
            .remote_target
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return VolumeId::Remote(remote.trim().to_string());
        }
        VolumeId::Root(self.root.clone())
    }

    /// True when `self` and `other` represent the same underlying volume.
    ///
    /// - If both have a `guid`, compares GUIDs (ASCII case-insensitive), ignoring drive letter or
    ///   mount path. The same USB stick mounted as `E:\` and later as `F:\` matches, while two
    ///   different USB sticks mounted on `E:\` do not.
    /// - Otherwise, if both have a `remote_target`, compares remote targets (ASCII
    ///   case-insensitive, ignoring trailing slashes), ignoring drive letter.
    /// - Otherwise, if neither side has a conflicting stronger identity, falls back to comparing
    ///   `root`.
    pub fn same_volume(&self, other: &Volume) -> bool {
        let g1 = self
            .guid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let g2 = other
            .guid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(a), Some(b)) = (g1, g2) {
            return eq_ascii_trimmed(a, b);
        }

        let r1 = self
            .remote_target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let r2 = other
            .remote_target
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(a), Some(b)) = (r1, r2) {
            return eq_remote(a, b);
        }

        // If one side has a GUID and the other has a remote target, they cannot be the same.
        if (g1.is_some() && r2.is_some()) || (r1.is_some() && g2.is_some()) {
            return false;
        }

        same_root(&self.root, &other.root)
    }

    /// Applies cached metadata from `cached` onto this freshly enumerated volume for first-frame
    /// display, only when `self` is still [`ProbeStatus::Pending`] and `cached.kind == self.kind`.
    ///
    /// The freshly detected `self.kind`, `self.root` and `self.letter` always win over the cache:
    /// if a drive letter changed from a network share to a removable USB stick, its stale cached
    /// metadata is ignored. Any seeded identity fields are replaced outright once a probe
    /// completes.
    pub fn merge_cached(&mut self, cached: &Volume) {
        if self.status != ProbeStatus::Pending || self.kind != cached.kind {
            return;
        }
        if self.label.is_none() {
            self.label = cached.label.clone();
        }
        if self.file_system.is_none() {
            self.file_system = cached.file_system.clone();
        }
        if self.space.is_none() {
            self.space = cached.space;
        }
        if self.guid.is_none() {
            self.guid = cached.guid.clone();
        }
        if self.remote_target.is_none() {
            self.remote_target = cached.remote_target.clone();
        }
        self.identity_confirmed = false;
        self.status = ProbeStatus::Cached;
    }
}

/// One arrival, removal or metadata change reported by [`VolumeWatcher`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum VolumeEvent {
    /// A volume or drive arrived (plugged in, mounted, media inserted, or network share mapped).
    Arrived {
        /// Mount root path when reported by the system (for example `E:\` or `/mnt/usb`), or
        /// `None` when the system sent only a general arrival signal.
        root: Option<PathBuf>,
        /// True when the system specifically reported removable media insertion.
        media: bool,
        /// True when the system specifically reported a network drive or share arrival.
        network: bool,
    },
    /// A volume or drive was removed (unplugged, unmounted, media ejected, or network share
    /// disconnected).
    Removed {
        /// Mount root path when reported by the system, or `None` when only a general removal
        /// signal was sent.
        root: Option<PathBuf>,
        /// True when the system specifically reported removable media removal.
        media: bool,
        /// True when the system specifically reported a network drive or share removal.
        network: bool,
    },
    /// Volume properties or free space changed, or the system signalled a general mount change
    /// whose specific affected volumes were not enumerated.
    Changed {
        /// Mount root path when reported by the system, or `None` for a general refresh.
        root: Option<PathBuf>,
    },
    /// The background watcher failed to initialize or stopped unexpectedly (for example, creating
    /// the hidden Windows message window failed). The caller can drop the watcher and fall back
    /// to explicit refreshes.
    WatcherFailed,
}

/// Lists the currently mounted volumes using only cheap, local OS queries that do not touch
/// remote servers or spin up optical media.
///
/// The returned volumes have [`ProbeStatus::Pending`]. Call [`seed_from_cache`] to overlay a
/// previously saved cache for the first frame, and [`VolumeProbe::start`] to populate labels,
/// space, file systems and stable identities on worker threads.
pub fn enumerate_fast() -> Vec<Volume> {
    let vols = platform::enumerate_fast();
    worker::record_fast_snapshot(&vols);
    vols
}

/// Overlays cached labels, file systems, space and identities onto a freshly enumerated `fast`
/// list so the first frame can display known drive details before probes finish.
///
/// Entries in `fast` are matched against `cached` by mount root and matching [`Kind`] (kept in
/// `fast`'s order). If a drive letter's freshly detected kind differs from the cache (for example,
/// a mapped network share replaced by a USB stick), it is not seeded and remains
/// [`ProbeStatus::Pending`]. Cached entries whose root is not present in `fast` are omitted.
pub fn seed_from_cache(mut fast: Vec<Volume>, cached: &[Volume]) -> Vec<Volume> {
    for vol in &mut fast {
        if let Some(hit) = cached
            .iter()
            .find(|c| same_root(&c.root, &vol.root) && c.kind == vol.kind)
        {
            vol.merge_cached(hit);
        }
    }
    fast
}

/// Finds the volume in `volumes` that best identifies the same underlying volume as `target`.
///
/// Checks exact identities across all entries before falling back to mount root, and prefers
/// probe-confirmed identities ([`Volume::identity_confirmed`]) over cached/unconfirmed entries
/// within every pass:
///
/// - Pass 1: if `target` has a `guid`, returns the first confirmed volume with a matching `guid`
///   (ASCII case-insensitive), else the first unconfirmed volume with a matching `guid`.
/// - Pass 2: if `target` has a `remote_target`, returns the first confirmed volume with a
///   matching `remote_target` (ASCII case-insensitive, ignoring trailing slashes), else the first
///   unconfirmed match.
/// - Pass 3: falls back to the first volume with a matching `root` that does not carry a
///   conflicting identity (`same_volume`), preferring confirmed entries first.
pub fn find_same_volume<'a>(volumes: &'a [Volume], target: &Volume) -> Option<&'a Volume> {
    if let Some(target_guid) = target
        .guid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let matches_guid = |v: &&Volume| {
            v.guid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some_and(|g| eq_ascii_trimmed(g, target_guid))
        };
        if let Some(hit) = volumes
            .iter()
            .find(|v| v.identity_confirmed && matches_guid(v))
        {
            return Some(hit);
        }
        if let Some(hit) = volumes.iter().find(matches_guid) {
            return Some(hit);
        }
    }

    if let Some(target_remote) = target
        .remote_target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let matches_remote = |v: &&Volume| {
            v.remote_target
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some_and(|r| eq_remote(r, target_remote))
        };
        if let Some(hit) = volumes
            .iter()
            .find(|v| v.identity_confirmed && matches_remote(v))
        {
            return Some(hit);
        }
        if let Some(hit) = volumes.iter().find(matches_remote) {
            return Some(hit);
        }
    }

    let matches_root = |v: &&Volume| same_root(&v.root, &target.root) && v.same_volume(target);
    volumes
        .iter()
        .find(|v| v.identity_confirmed && matches_root(v))
        .or_else(|| volumes.iter().find(matches_root))
}

/// Decodes a Windows 26-bit logical drive bitmask (bit 0 = `'A'`, ..., bit 25 = `'Z'`) into
/// uppercase drive letters in `'A'..='Z'` order. Bits above bit 25 are ignored.
pub fn decode_drive_mask(mask: u32) -> Vec<char> {
    let mut letters = Vec::new();
    for bit in 0..26u32 {
        if (mask & (1u32 << bit)) != 0 {
            letters.push((b'A' + bit as u8) as char);
        }
    }
    letters
}

/// Extracts an uppercase ASCII Windows drive letter from a drive-root path such as `C:\`, `c:/`,
/// `C:` or `\\?\C:\`. Returns `None` for non-root paths or Unix paths.
pub fn drive_letter_of(path: &Path) -> Option<char> {
    let s = path.to_str()?;
    let s = s.strip_prefix(r"\\?\").unwrap_or(s);
    let bytes = s.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    match bytes.get(2..) {
        Some([]) | Some(b"\\") | Some(b"/") => Some((bytes[0] as char).to_ascii_uppercase()),
        _ => None,
    }
}

/// Formats a Windows drive root (`"C:\\"`) from an ASCII letter. Returns `None` if `letter` is
/// not an ASCII letter.
pub fn windows_drive_root(letter: char) -> Option<PathBuf> {
    if !letter.is_ascii_alphabetic() {
        return None;
    }
    Some(PathBuf::from(format!("{}:\\", letter.to_ascii_uppercase())))
}

/// Compares two mount roots for equality. Windows drive roots compare case-insensitively and
/// treat `C:` / `C:\` / `C:/` alike; other paths compare as exact paths (ignoring a single
/// trailing separator when not the bare root).
pub(crate) fn same_root(a: &Path, b: &Path) -> bool {
    if let (Some(la), Some(lb)) = (drive_letter_of(a), drive_letter_of(b)) {
        return la == lb;
    }
    if let (Some(sa), Some(sb)) = (a.to_str(), b.to_str())
        && sa.starts_with(r"\\")
        && sb.starts_with(r"\\")
    {
        return eq_remote(sa, sb);
    }
    a == b
}

pub(crate) fn eq_ascii_trimmed(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

pub(crate) fn eq_remote(a: &str, b: &str) -> bool {
    fn clean(s: &str) -> &str {
        s.trim().trim_end_matches(['\\', '/'])
    }
    clean(a).eq_ignore_ascii_case(clean(b))
}

/// Watches for volume arrivals, removals and changes on a background thread and wakes the caller.
///
/// Nothing starts implicitly: call [`VolumeWatcher::start`] once you want live updates (for
/// example, after the application's first frame). Dropping the watcher suppresses further wakes
/// and signals the background thread to stop without blocking the caller.
pub struct VolumeWatcher {
    inner: platform::Watcher,
}

impl VolumeWatcher {
    /// Starts watching for volume changes. `wake` is called from the background thread whenever
    /// queued events transition from empty to non-empty; it must be cheap, must not block on
    /// anything the caller holds, and must not panic.
    ///
    /// On Windows this returns immediately once the watcher thread is spawned and never blocks on
    /// Explorer (`SHChangeNotifyRegister`) or Win32 window creation; if background setup fails,
    /// [`VolumeEvent::WatcherFailed`] is queued and `wake` is called.
    ///
    /// Call [`take`](Self::take) on each wake to drain queued events and re-arm the wake.
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> io::Result<VolumeWatcher> {
        let inner = platform::Watcher::start(Box::new(wake))?;
        Ok(VolumeWatcher { inner })
    }

    /// Drains all queued [`VolumeEvent`]s in arrival order and re-arms the wake.
    pub fn take(&self) -> Vec<VolumeEvent> {
        self.inner.take()
    }

    #[cfg(all(test, windows))]
    pub(crate) fn exit_signal(
        &self,
    ) -> std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)> {
        self.inner.exit_signal()
    }
}

/// Shared bounded event inbox used by every platform's [`VolumeWatcher`] backend.
pub(crate) struct EventInbox {
    state: std::sync::Mutex<InboxState>,
    wake: Box<dyn Fn() + Send + Sync>,
    notify_global: bool,
}

struct InboxState {
    events: Vec<VolumeEvent>,
    woken: bool,
    closed: bool,
}

impl EventInbox {
    pub(crate) fn new(wake: Box<dyn Fn() + Send + Sync>) -> std::sync::Arc<EventInbox> {
        Self::new_inner(wake, true)
    }

    #[cfg(test)]
    pub(crate) fn new_detached(wake: Box<dyn Fn() + Send + Sync>) -> std::sync::Arc<EventInbox> {
        Self::new_inner(wake, false)
    }

    fn new_inner(
        wake: Box<dyn Fn() + Send + Sync>,
        notify_global: bool,
    ) -> std::sync::Arc<EventInbox> {
        std::sync::Arc::new(EventInbox {
            state: std::sync::Mutex::new(InboxState {
                events: Vec::new(),
                woken: false,
                closed: false,
            }),
            wake,
            notify_global,
        })
    }

    /// Pushes `event`, deduplicating against the queue and bounding queue length at
    /// [`MAX_WATCHER_EVENTS`]. Wakes the caller once per undrained batch.
    pub(crate) fn push(&self, event: VolumeEvent) {
        if self.notify_global {
            worker::notify_watcher_event(&event);
        }
        let should_wake = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.closed {
                return;
            }
            if state.events.iter().any(|existing| existing == &event) {
                return;
            }
            if state.events.len() >= MAX_WATCHER_EVENTS {
                state.events.clear();
                state.events.push(VolumeEvent::Changed { root: None });
            } else {
                state.events.push(event);
            }
            if state.woken {
                false
            } else {
                state.woken = true;
                true
            }
        };
        if should_wake {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.wake)()));
        }
    }

    /// Drains all queued events and re-arms the wake atomically.
    pub(crate) fn take(&self) -> Vec<VolumeEvent> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.woken = false;
        std::mem::take(&mut state.events)
    }

    /// Stops all future pushes and wakes when the watcher is dropped.
    pub(crate) fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        state.events.clear();
    }
}

#[cfg(target_os = "linux")]
use self::linux as platform;
#[cfg(target_os = "macos")]
use self::macos as platform;
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
use self::other as platform;
#[cfg(windows)]
use self::windows as platform;
