//! Linux volume enumeration, probing and mount-table watching.
//!
//! - [`enumerate_fast`] reads `/proc/self/mountinfo` as raw bytes (skipping only non-UTF-8 or
//!   malformed lines) without canonicalizing `/dev` paths or reading sysfs on the caller thread.
//! - [`probe_volume`] and [`probe_path`] run on worker threads under the deadline watchdog,
//!   calling `libc::statvfs`, reading `/sys/class/block/<dev>/removable`, and looking up
//!   `/dev/disk/by-uuid` and `/dev/disk/by-label`. Every identity and metadata field is replaced
//!   from fresh OS results (absent values clear stale cached fields).
//! - [`Watcher`] waits on `/proc/self/mountinfo` with `libc::poll(POLLPRI | POLLERR)` and a wake
//!   pipe for immediate, idle-free mount arrival and removal notifications.

use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use super::mountinfo::{self, MountEntry};
use super::{EventInbox, Kind, ProbeStatus, Space, Volume, VolumeEvent};

const MOUNTINFO_PATH: &str = "/proc/self/mountinfo";

fn read_mountinfo() -> Vec<MountEntry> {
    fs::read(MOUNTINFO_PATH)
        .map(|bytes| mountinfo::parse_bytes(&bytes))
        .unwrap_or_default()
}

/// Checks `/sys/class/block/<base_dev>/removable` for a `/dev/...` mount source.
fn sysfs_removable(entry: &MountEntry) -> Option<bool> {
    if !entry.source.starts_with("/dev/") {
        return None;
    }
    let resolved = fs::canonicalize(&entry.source).unwrap_or_else(|_| PathBuf::from(&entry.source));
    let name = resolved.file_name()?.to_str()?;
    let base = block_base_device(name);
    let text = fs::read_to_string(format!("/sys/class/block/{base}/removable")).ok()?;
    match text.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// Maps a partition block device name (`sda1`, `nvme0n1p2`, `mmcblk0p1`) to its parent block
/// device name (`sda`, `nvme0n1`, `mmcblk0`).
fn block_base_device(name: &str) -> &str {
    if (name.starts_with("nvme") || name.starts_with("mmcblk") || name.starts_with("loop"))
        && let Some((head, tail)) = name.rsplit_once('p')
        && !tail.is_empty()
        && tail.bytes().all(|b| b.is_ascii_digit())
    {
        return head;
    }
    let trimmed = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if trimmed.is_empty() { name } else { trimmed }
}

pub(crate) fn enumerate_fast() -> Vec<Volume> {
    let entries = read_mountinfo();
    // Never canonicalize `/dev` or read sysfs on the caller thread; probes classify removable
    // block devices on worker threads.
    mountinfo::volumes_from_entries(&entries, |_| None)
}

#[allow(clippy::unnecessary_cast)]
fn statvfs_space(path: &Path) -> Option<Space> {
    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stat = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` is a live NUL-terminated path and `stat` is writable storage for one
    // `libc::statvfs`.
    if unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: `statvfs` returned 0, so it initialized `stat`.
    let stat = unsafe { stat.assume_init() };
    let unit = if stat.f_frsize > 0 {
        stat.f_frsize as u64
    } else {
        stat.f_bsize as u64
    };
    Some(Space {
        total: (stat.f_blocks as u64).saturating_mul(unit),
        available: (stat.f_bavail as u64).saturating_mul(unit),
        free: (stat.f_bfree as u64).saturating_mul(unit),
    })
}

/// Finds the symlink name in `dir` (such as `/dev/disk/by-uuid` or `/dev/disk/by-label`) whose
/// canonical target matches `target_dev`.
fn disk_by_lookup(dir: &str, target_dev: &Path) -> Option<String> {
    let entries = fs::read_dir(dir).ok()?;
    for item in entries.flatten() {
        if let Ok(resolved) = fs::canonicalize(item.path())
            && resolved == target_dev
        {
            let name = item.file_name().to_string_lossy().into_owned();
            if !name.is_empty() {
                return Some(decode_udev_escape(&name));
            }
        }
    }
    None
}

/// Decodes `\xNN` escapes used by udev in `/dev/disk/by-label` names (for example `\x20` for
/// space).
fn decode_udev_escape(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && bytes.get(i + 1) == Some(&b'x')
            && let Some(hex) = bytes.get(i + 2..i + 4)
            && let (Some(hi), Some(lo)) = (
                char::from(hex[0]).to_digit(16),
                char::from(hex[1]).to_digit(16),
            )
        {
            out.push((hi * 16 + lo) as u8);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn probe_volume(mut vol: Volume) -> Volume {
    let entries = read_mountinfo();
    let matched = entries.iter().rev().find(|e| e.mount_point == vol.root);

    let mut fresh_fs = None;
    let mut fresh_kind = vol.kind;
    let mut fresh_remote = None;
    let mut fresh_guid = None;
    let mut fresh_label = None;

    if let Some(entry) = matched {
        fresh_fs = Some(entry.fs_type.clone());
        fresh_kind = mountinfo::classify_kind(entry, sysfs_removable(entry));
        if fresh_kind == Kind::Network && !entry.source.is_empty() {
            fresh_remote = Some(entry.source.clone());
        }
        if entry.source.starts_with("/dev/")
            && let Ok(canon_dev) = fs::canonicalize(&entry.source)
        {
            fresh_guid = disk_by_lookup("/dev/disk/by-uuid", &canon_dev);
            fresh_label = disk_by_lookup("/dev/disk/by-label", &canon_dev);
        }
    }

    if fresh_label.is_none()
        && vol.root != Path::new("/")
        && let Some(name) = vol.root.file_name().and_then(|n| n.to_str())
        && !name.is_empty()
    {
        fresh_label = Some(name.to_string());
    }

    let space = statvfs_space(&vol.root);
    vol.kind = fresh_kind;
    vol.file_system = fresh_fs;
    vol.remote_target = fresh_remote;
    vol.guid = fresh_guid;
    vol.identity_confirmed = vol.guid.is_some() || vol.remote_target.is_some();
    vol.label = fresh_label;
    vol.space = space;
    vol.status = if space.is_some() {
        ProbeStatus::Ready
    } else {
        ProbeStatus::Unavailable
    };
    vol
}

pub(crate) fn probe_path(path: &Path) -> Volume {
    let abs = fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .unwrap_or_else(|_| path.to_path_buf());
    let entries = read_mountinfo();
    let mut vol = if let Some(entry) = mountinfo::mount_for_path(&entries, &abs) {
        let kind = mountinfo::classify_kind(entry, sysfs_removable(entry));
        let remote_target =
            (kind == Kind::Network && !entry.source.is_empty()).then(|| entry.source.clone());
        Volume {
            root: entry.mount_point.clone(),
            letter: None,
            kind,
            label: None,
            file_system: Some(entry.fs_type.clone()),
            space: None,
            guid: None,
            remote_target,
            identity_confirmed: false,
            status: ProbeStatus::Pending,
        }
    } else {
        Volume::fast(abs.clone(), Kind::Unknown)
    };

    vol = probe_volume(vol);
    if let Some(space) = statvfs_space(&abs) {
        vol.space = Some(space);
        vol.status = ProbeStatus::Ready;
    }
    vol
}

// -----------------------------------------------------------------------------------------------
// Linux mount watcher via `poll(POLLPRI | POLLERR)` on `/proc/self/mountinfo` + wake pipe
// -----------------------------------------------------------------------------------------------

pub(crate) struct Watcher {
    inbox: Arc<EventInbox>,
    wake_write_fd: libc::c_int,
}

impl Watcher {
    pub(crate) fn start(wake: Box<dyn Fn() + Send + Sync>) -> io::Result<Watcher> {
        let mut pipe_fds = [0 as libc::c_int; 2];
        // SAFETY: `pipe_fds` is a valid 2-element array for `pipe2`.
        if unsafe { libc::pipe2(pipe_fds.as_mut_ptr(), libc::O_CLOEXEC | libc::O_NONBLOCK) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let wake_read_fd = pipe_fds[0];
        let wake_write_fd = pipe_fds[1];

        let mountinfo_c = CString::new(MOUNTINFO_PATH).expect("static path has no NUL");
        // SAFETY: `mountinfo_c` is a valid NUL-terminated path.
        let mount_fd =
            unsafe { libc::open(mountinfo_c.as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC) };
        if mount_fd < 0 {
            let err = io::Error::last_os_error();
            // SAFETY: both pipe descriptors were just opened by `pipe2`.
            unsafe {
                libc::close(wake_read_fd);
                libc::close(wake_write_fd);
            }
            return Err(err);
        }

        let inbox = EventInbox::new(wake);
        let thread_inbox = inbox.clone();

        let spawn = thread::Builder::new()
            .name("mdshared-vol-watch".into())
            .spawn(move || {
                let mut prev: HashSet<(PathBuf, Kind, Option<String>)> = enumerate_fast()
                    .into_iter()
                    .map(|v| (v.root, v.kind, v.remote_target))
                    .collect();

                let mut fds = [
                    libc::pollfd {
                        fd: mount_fd,
                        events: libc::POLLPRI | libc::POLLERR,
                        revents: 0,
                    },
                    libc::pollfd {
                        fd: wake_read_fd,
                        events: libc::POLLIN,
                        revents: 0,
                    },
                ];

                loop {
                    fds[0].revents = 0;
                    fds[1].revents = 0;
                    // SAFETY: `fds` holds two open file descriptors live for this loop.
                    let rc = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
                    if rc < 0 {
                        let err = io::Error::last_os_error();
                        if err.kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        break;
                    }
                    if (fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR)) != 0 {
                        break;
                    }
                    if (fds[0].revents & (libc::POLLPRI | libc::POLLERR)) != 0 {
                        let current: HashSet<(PathBuf, Kind, Option<String>)> = enumerate_fast()
                            .into_iter()
                            .map(|v| (v.root, v.kind, v.remote_target))
                            .collect();
                        let mut emitted = false;
                        for (root, kind, _) in prev.difference(&current) {
                            emitted = true;
                            thread_inbox.push(VolumeEvent::Removed {
                                root: Some(root.clone()),
                                media: *kind == Kind::Optical || *kind == Kind::Removable,
                                network: kind.is_remote(),
                            });
                        }
                        for (root, kind, _) in current.difference(&prev) {
                            emitted = true;
                            thread_inbox.push(VolumeEvent::Arrived {
                                root: Some(root.clone()),
                                media: *kind == Kind::Optical || *kind == Kind::Removable,
                                network: kind.is_remote(),
                            });
                        }
                        if !emitted {
                            thread_inbox.push(VolumeEvent::Changed { root: None });
                        }
                        prev = current;
                    }
                }

                // SAFETY: closes the descriptors owned exclusively by this thread.
                unsafe {
                    libc::close(mount_fd);
                    libc::close(wake_read_fd);
                }
            });

        if let Err(err) = spawn {
            // SAFETY: thread failed to start, so close all three descriptors here.
            unsafe {
                libc::close(mount_fd);
                libc::close(wake_read_fd);
                libc::close(wake_write_fd);
            }
            return Err(err);
        }

        Ok(Watcher {
            inbox,
            wake_write_fd,
        })
    }

    pub(crate) fn take(&self) -> Vec<VolumeEvent> {
        self.inbox.take()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.inbox.close();
        let byte: u8 = 1;
        // SAFETY: `wake_write_fd` is our non-blocking pipe write end, closed immediately after.
        unsafe {
            let _ = libc::write(self.wake_write_fd, (&byte as *const u8).cast(), 1);
            libc::close(self.wake_write_fd);
        }
    }
}
