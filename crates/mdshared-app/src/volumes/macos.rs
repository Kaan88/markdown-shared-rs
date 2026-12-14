//! macOS volume enumeration, probing and polling change watcher.
//!
//! - [`enumerate_fast`] calls `libc::getfsstat(MNT_NOWAIT)` into caller-owned storage (avoiding
//!   `getmntinfo`'s shared static buffer) so it never blocks on unreachable network mounts and is
//!   safe alongside any other library in the process.
//! - [`probe_volume`] and [`probe_path`] call thread-safe `libc::statfs` on worker threads under
//!   the deadline watchdog, replacing all identity and metadata fields from fresh results.
//! - [`Watcher`] polls `enumerate_fast()` every [`POLL_INTERVAL`] (2 seconds) on a background
//!   thread until dropped (TODO: replace with DiskArbitration callbacks when a macOS file manager
//!   needs instant mount notifications).

use std::collections::HashSet;
use std::ffi::CString;
use std::io;
use std::mem::{MaybeUninit, size_of};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::{EventInbox, Kind, ProbeStatus, Space, Volume, VolumeEvent};

/// Polling interval used by the macOS [`Watcher`].
const POLL_INTERVAL: Duration = Duration::from_secs(2);

fn c_buf_to_string(buf: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn c_buf_to_path(buf: &[libc::c_char]) -> PathBuf {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    PathBuf::from(OsString::from_vec(bytes))
}

fn is_pseudo_fs(fs_type: &str) -> bool {
    matches!(fs_type, "devfs" | "autofs" | "fdesc" | "volfs" | "nullfs")
}

#[allow(clippy::unnecessary_cast)]
fn classify_statfs(fs_type: &str, mount_point: &Path, flags: u32) -> Kind {
    let local = (flags & libc::MNT_LOCAL as u32) != 0;
    if !local
        || matches!(
            fs_type,
            "smbfs" | "nfs" | "afpfs" | "webdav" | "ftp" | "cifs" | "sshfs"
        )
    {
        return Kind::Network;
    }
    if matches!(fs_type, "cd9660" | "udf" | "cddafs") {
        return Kind::Optical;
    }
    let mp = mount_point.to_string_lossy();
    if mp.starts_with("/Volumes/") && (flags & libc::MNT_ROOTFS as u32) == 0 {
        return Kind::Removable;
    }
    Kind::Fixed
}

fn fsid_guid(fsid: &libc::fsid_t) -> Option<String> {
    use std::fmt::Write as _;
    // SAFETY: `libc::fsid_t` is a POD C struct (`struct fsid { int32_t val[2]; }`) with no
    // padding bytes, initialized by `getmntinfo` / `statfs`.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (fsid as *const libc::fsid_t).cast::<u8>(),
            std::mem::size_of::<libc::fsid_t>(),
        )
    };
    if bytes.iter().all(|&b| b == 0) {
        return None;
    }
    let mut out = String::with_capacity(5 + bytes.len() * 2);
    out.push_str("fsid:");
    for &b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    Some(out)
}

fn label_from_mount_point(mount_point: &Path) -> Option<String> {
    let mp = mount_point.to_string_lossy();
    if let Some(rest) = mp.strip_prefix("/Volumes/")
        && !rest.is_empty()
        && !rest.contains('/')
    {
        return Some(rest.to_string());
    }
    None
}

fn volume_from_statfs(st: &libc::statfs, status: ProbeStatus) -> Volume {
    let root = c_buf_to_path(&st.f_mntonname);
    let source = c_buf_to_string(&st.f_mntfromname);
    let fs_type = c_buf_to_string(&st.f_fstypename);
    let kind = classify_statfs(&fs_type, &root, st.f_flags);
    let remote_target = (kind == Kind::Network && !source.is_empty()).then_some(source);
    let label = label_from_mount_point(&root);
    let guid = if kind == Kind::Network {
        None
    } else {
        fsid_guid(&st.f_fsid)
    };
    let space = if status == ProbeStatus::Ready {
        let bsize = u64::from(st.f_bsize);
        Some(Space {
            total: st.f_blocks.saturating_mul(bsize),
            available: st.f_bavail.saturating_mul(bsize),
            free: st.f_bfree.saturating_mul(bsize),
        })
    } else {
        None
    };

    Volume {
        root,
        letter: None,
        kind,
        label,
        file_system: (!fs_type.is_empty()).then_some(fs_type),
        space,
        guid: guid.clone(),
        remote_target: remote_target.clone(),
        identity_confirmed: status == ProbeStatus::Ready
            && (guid.is_some() || remote_target.is_some()),
        status,
    }
}

#[allow(clippy::unnecessary_cast)]
pub(crate) fn enumerate_fast() -> Vec<Volume> {
    // SAFETY: `getfsstat(NULL, 0, MNT_NOWAIT)` queries the number of mounted filesystems without
    // writing to any buffer and without blocking on network mounts.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if count <= 0 {
        return Vec::new();
    }
    // Allocate caller-owned storage with small headroom in case a mount arrives between calls.
    let cap = (count as usize).saturating_add(8);
    let entry_size = size_of::<libc::statfs>();
    let Some(byte_len) = cap.checked_mul(entry_size) else {
        return Vec::new();
    };
    let Ok(bufsize) = libc::c_int::try_from(byte_len) else {
        return Vec::new();
    };
    let mut buf: Vec<MaybeUninit<libc::statfs>> = Vec::with_capacity(cap);
    // SAFETY: `buf` has capacity for `cap` `libc::statfs` structs (`bufsize` bytes), and
    // `getfsstat` writes at most `cap` initialized entries and returns the count written.
    let written = unsafe { libc::getfsstat(buf.as_mut_ptr().cast(), bufsize, libc::MNT_NOWAIT) };
    if written <= 0 {
        return Vec::new();
    }
    let written = (written as usize).min(cap);
    // SAFETY: `getfsstat` initialized the first `written` elements of `buf`.
    unsafe { buf.set_len(written) };

    let mut out = Vec::new();
    for slot in &buf {
        // SAFETY: every element in `buf[..written]` was initialized by `getfsstat`.
        let st = unsafe { slot.assume_init_ref() };
        let root = c_buf_to_path(&st.f_mntonname);
        let fs_type = c_buf_to_string(&st.f_fstypename);
        let is_root = root == Path::new("/");
        if !is_root && ((st.f_flags & libc::MNT_DONTBROWSE as u32) != 0 || is_pseudo_fs(&fs_type)) {
            continue;
        }
        out.push(volume_from_statfs(st, ProbeStatus::Pending));
    }
    out
}

fn statfs_path(path: &Path) -> Option<libc::statfs> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: `c_path` is a live NUL-terminated path and `stat` is writable storage for one
    // `libc::statfs`.
    if unsafe { libc::statfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: `statfs` returned 0, so it initialized `stat`.
    Some(unsafe { stat.assume_init() })
}

pub(crate) fn probe_volume(mut vol: Volume) -> Volume {
    if let Some(st) = statfs_path(&vol.root) {
        return volume_from_statfs(&st, ProbeStatus::Ready);
    }
    vol.label = None;
    vol.file_system = None;
    vol.space = None;
    vol.guid = None;
    vol.remote_target = None;
    vol.identity_confirmed = false;
    vol.status = ProbeStatus::Unavailable;
    vol
}

pub(crate) fn probe_path(path: &Path) -> Volume {
    if let Some(st) = statfs_path(path) {
        return volume_from_statfs(&st, ProbeStatus::Ready);
    }
    // Try walking up to an existing ancestor if `path` does not exist yet.
    let mut cur = path.parent();
    while let Some(parent) = cur {
        if let Some(st) = statfs_path(parent) {
            return volume_from_statfs(&st, ProbeStatus::Ready);
        }
        cur = parent.parent();
    }
    Volume {
        root: path.to_path_buf(),
        letter: None,
        kind: Kind::Unknown,
        label: None,
        file_system: None,
        space: None,
        guid: None,
        remote_target: None,
        identity_confirmed: false,
        status: ProbeStatus::Unavailable,
    }
}

struct StopSignal {
    stopped: Mutex<bool>,
    cv: Condvar,
}

pub(crate) struct Watcher {
    inbox: Arc<EventInbox>,
    stop: Arc<StopSignal>,
}

impl Watcher {
    pub(crate) fn start(wake: Box<dyn Fn() + Send + Sync>) -> io::Result<Watcher> {
        let inbox = EventInbox::new(wake);
        let thread_inbox = inbox.clone();
        let stop = Arc::new(StopSignal {
            stopped: Mutex::new(false),
            cv: Condvar::new(),
        });
        let thread_stop = stop.clone();

        thread::Builder::new()
            .name("mdshared-vol-watch".into())
            .spawn(move || {
                let mut prev: HashSet<(PathBuf, Kind)> = enumerate_fast()
                    .into_iter()
                    .map(|v| (v.root, v.kind))
                    .collect();

                let mut guard = thread_stop
                    .stopped
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                while !*guard {
                    let (next, _) = thread_stop
                        .cv
                        .wait_timeout(guard, POLL_INTERVAL)
                        .unwrap_or_else(|e| e.into_inner());
                    guard = next;
                    if *guard {
                        break;
                    }
                    drop(guard);

                    let current: HashSet<(PathBuf, Kind)> = enumerate_fast()
                        .into_iter()
                        .map(|v| (v.root, v.kind))
                        .collect();
                    for (root, kind) in current.difference(&prev) {
                        thread_inbox.push(VolumeEvent::Arrived {
                            root: Some(root.clone()),
                            media: *kind == Kind::Optical || *kind == Kind::Removable,
                            network: kind.is_remote(),
                        });
                    }
                    for (root, kind) in prev.difference(&current) {
                        thread_inbox.push(VolumeEvent::Removed {
                            root: Some(root.clone()),
                            media: *kind == Kind::Optical || *kind == Kind::Removable,
                            network: kind.is_remote(),
                        });
                    }
                    prev = current;

                    guard = thread_stop
                        .stopped
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                }
            })?;

        Ok(Watcher { inbox, stop })
    }

    pub(crate) fn take(&self) -> Vec<VolumeEvent> {
        self.inbox.take()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.inbox.close();
        let mut stopped = self.stop.stopped.lock().unwrap_or_else(|e| e.into_inner());
        *stopped = true;
        self.stop.cv.notify_all();
    }
}
