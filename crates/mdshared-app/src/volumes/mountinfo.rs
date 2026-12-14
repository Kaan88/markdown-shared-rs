//! Pure parser for Linux `/proc/self/mountinfo` text.
//!
//! Compiled on every platform so its parsing, octal unescaping, pseudo-filesystem filtering,
//! kind classification and longest-prefix mount lookup are tested headlessly on Windows, macOS
//! and Linux alike.

use std::path::{Path, PathBuf};

use super::{Kind, ProbeStatus, Volume};

/// One parsed line of `/proc/self/mountinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountEntry {
    /// Mount ID (field 1).
    pub mount_id: u64,
    /// Parent mount ID (field 2).
    pub parent_id: u64,
    /// Device major number (left of `:` in field 3).
    pub major: u32,
    /// Device minor number (right of `:` in field 3).
    pub minor: u32,
    /// Root path within the mounted filesystem (field 4, unescaped).
    pub fs_root: String,
    /// Mount point path in this process's namespace (field 5, unescaped).
    pub mount_point: PathBuf,
    /// Mount options (field 6).
    pub mount_options: String,
    /// Filesystem type (first field after `-`, for example `"ext4"`, `"cifs"`, `"nfs4"`).
    pub fs_type: String,
    /// Mount source (second field after `-`, unescaped, for example `"/dev/nvme0n1p2"` or
    /// `"//server/share"`).
    pub source: String,
    /// Superblock options (third field after `-`).
    pub super_options: String,
}

/// Parses the contents of `/proc/self/mountinfo` into [`MountEntry`] records.
///
/// Malformed lines (missing separator `-`, non-numeric IDs or device numbers, too few fields) are
/// skipped without panicking. Octal escapes such as `\040` (space), `\011` (tab), `\012` (newline)
/// and `\134` (backslash) are decoded in `fs_root`, `mount_point` and `source`.
pub fn parse(text: &str) -> Vec<MountEntry> {
    text.lines().filter_map(parse_line).collect()
}

/// Parses raw bytes read from `/proc/self/mountinfo`, skipping any individual line that is not
/// valid UTF-8 or is malformed rather than discarding the entire mount table.
pub fn parse_bytes(bytes: &[u8]) -> Vec<MountEntry> {
    bytes
        .split(|&b| b == b'\n')
        .filter_map(parse_line_bytes)
        .collect()
}

/// Parses one raw line of `/proc/self/mountinfo`. Returns `None` if the line is not valid UTF-8
/// or cannot be parsed.
pub fn parse_line_bytes(line: &[u8]) -> Option<MountEntry> {
    let text = std::str::from_utf8(line).ok()?;
    parse_line(text)
}

/// Parses one line of `/proc/self/mountinfo`.
pub fn parse_line(line: &str) -> Option<MountEntry> {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.is_empty() {
        return None;
    }
    let mut fields = line.split(' ');
    let mount_id = fields.next()?.parse::<u64>().ok()?;
    let parent_id = fields.next()?.parse::<u64>().ok()?;
    let (major_s, minor_s) = fields.next()?.split_once(':')?;
    let major = major_s.parse::<u32>().ok()?;
    let minor = minor_s.parse::<u32>().ok()?;
    let fs_root_raw = fields.next()?;
    let mount_point_raw = fields.next()?;
    let mount_options = fields.next()?.to_string();

    // Zero or more optional tagged fields precede a single `-` separator.
    let mut saw_sep = false;
    for field in fields.by_ref() {
        if field == "-" {
            saw_sep = true;
            break;
        }
    }
    if !saw_sep {
        return None;
    }

    let fs_type = fields.next()?;
    if fs_type.is_empty() {
        return None;
    }
    let source_raw = fields.next()?;
    let super_options = fields.next().unwrap_or("").to_string();

    let fs_root = unescape_string(fs_root_raw);
    let mount_point = unescape_path(mount_point_raw);
    if mount_point.as_os_str().is_empty() {
        return None;
    }
    let source = unescape_string(source_raw);

    Some(MountEntry {
        mount_id,
        parent_id,
        major,
        minor,
        fs_root,
        mount_point,
        mount_options,
        fs_type: fs_type.to_string(),
        source,
        super_options,
    })
}

/// Decodes `/proc/self/mountinfo` octal escapes (`\040`, `\011`, `\012`, `\134`, ...) into bytes.
pub fn unescape_bytes(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && is_octal(bytes[i + 1])
            && is_octal(bytes[i + 2])
            && is_octal(bytes[i + 3])
        {
            let value = ((bytes[i + 1] - b'0') as u16) * 64
                + ((bytes[i + 2] - b'0') as u16) * 8
                + ((bytes[i + 3] - b'0') as u16);
            if value <= 0xFF {
                out.push(value as u8);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn is_octal(b: u8) -> bool {
    (b'0'..=b'7').contains(&b)
}

fn unescape_string(s: &str) -> String {
    String::from_utf8_lossy(&unescape_bytes(s)).into_owned()
}

#[cfg(unix)]
fn unescape_path(s: &str) -> PathBuf {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    PathBuf::from(OsString::from_vec(unescape_bytes(s)))
}

#[cfg(not(unix))]
fn unescape_path(s: &str) -> PathBuf {
    PathBuf::from(unescape_string(s))
}

/// True when `fs_type` is a network-backed filesystem.
pub fn is_network_fs(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "cifs"
            | "smb3"
            | "smbfs"
            | "nfs"
            | "nfs4"
            | "sshfs"
            | "fuse.sshfs"
            | "davfs"
            | "fuse.davfs"
            | "fuse.rclone"
            | "fuse.gvfsd-fuse"
            | "9p"
            | "ceph"
            | "glusterfs"
            | "afs"
            | "ncpfs"
            | "ocfs2"
    )
}

/// True when `fs_type` is an optical disc filesystem.
pub fn is_optical_fs(fs_type: &str) -> bool {
    matches!(fs_type, "iso9660" | "udf")
}

/// True when `fs_type` is a kernel or system virtual filesystem that should not appear as a user
/// drive in a file manager sidebar.
pub fn is_pseudo_fs(fs_type: &str) -> bool {
    matches!(
        fs_type,
        "proc"
            | "sysfs"
            | "devtmpfs"
            | "devpts"
            | "cgroup"
            | "cgroup2"
            | "pstore"
            | "securityfs"
            | "debugfs"
            | "tracefs"
            | "configfs"
            | "fusectl"
            | "mqueue"
            | "hugetlbfs"
            | "autofs"
            | "binfmt_misc"
            | "bpf"
            | "efivarfs"
            | "rpc_pipefs"
            | "nfsd"
            | "nsfs"
            | "selinuxfs"
            | "ramfs"
            | "tmpfs"
            | "devfs"
            | "overlay"
            | "squashfs"
            | "fuse.portal"
            | "fuse.lxcfs"
            | "fuse.snapfuse"
    )
}

/// Whether `entry` should be exposed as a user-visible volume in [`volumes_from_entries`].
///
/// Always keeps `/`, real block device mounts (`/dev/...` outside internal snap/loop mounts),
/// network filesystems, optical discs, and user mounts under `/media`, `/run/media` or `/mnt`.
pub fn is_user_volume(entry: &MountEntry) -> bool {
    let mp = entry.mount_point.to_string_lossy();
    if mp == "/" {
        return true;
    }
    // Hide internal kernel and runtime subtrees even if backed by a block device or FUSE.
    if mp.starts_with("/proc/")
        || mp == "/proc"
        || mp.starts_with("/sys/")
        || mp == "/sys"
        || mp.starts_with("/dev/")
        || mp == "/dev"
        || mp.starts_with("/snap/")
        || mp.starts_with("/var/lib/docker/")
        || mp.starts_with("/var/lib/containers/")
        || (mp.starts_with("/run/") && !mp.starts_with("/run/media/"))
        || mp == "/run"
    {
        return false;
    }
    if is_network_fs(&entry.fs_type) || is_optical_fs(&entry.fs_type) {
        return true;
    }
    if is_pseudo_fs(&entry.fs_type) {
        return false;
    }
    if entry.source.starts_with("/dev/loop") && entry.fs_type == "squashfs" {
        return false;
    }
    entry.source.starts_with("/dev/")
        || mp.starts_with("/media/")
        || mp.starts_with("/run/media/")
        || mp.starts_with("/mnt/")
        || entry.fs_type.starts_with("fuse.")
}

/// Classifies the [`Kind`] of a parsed mount entry. `removable_hint` lets the Linux backend pass
/// the sysfs `/sys/class/block/<dev>/removable` flag when known.
pub fn classify_kind(entry: &MountEntry, removable_hint: Option<bool>) -> Kind {
    if is_network_fs(&entry.fs_type) {
        return Kind::Network;
    }
    if is_optical_fs(&entry.fs_type) {
        return Kind::Optical;
    }
    if matches!(entry.fs_type.as_str(), "tmpfs" | "ramfs" | "zram") {
        return Kind::RamDisk;
    }
    if removable_hint == Some(true) {
        return Kind::Removable;
    }
    let mp = entry.mount_point.to_string_lossy();
    if mp.starts_with("/media/") || mp.starts_with("/run/media/") {
        return Kind::Removable;
    }
    Kind::Fixed
}

/// Converts parsed `/proc/self/mountinfo` entries into user-visible [`Volume`]s with
/// [`ProbeStatus::Pending`].
///
/// When multiple mounts share the same mount point (over-mounting), the later entry in
/// `mountinfo` wins, matching Linux path resolution. `removable_of` is asked for each kept entry
/// so the Linux backend can consult sysfs while headless tests can pass `|_| None`.
pub fn volumes_from_entries(
    entries: &[MountEntry],
    mut removable_of: impl FnMut(&MountEntry) -> Option<bool>,
) -> Vec<Volume> {
    // Keep the last entry per mount point (later mounts shadow earlier ones).
    let mut kept: Vec<&MountEntry> = Vec::new();
    for entry in entries {
        if !is_user_volume(entry) {
            continue;
        }
        if let Some(slot) = kept
            .iter_mut()
            .find(|prev| prev.mount_point == entry.mount_point)
        {
            *slot = entry;
        } else {
            kept.push(entry);
        }
    }

    kept.into_iter()
        .map(|entry| {
            let kind = classify_kind(entry, removable_of(entry));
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
        })
        .collect()
}

/// Finds the mount entry in `entries` whose `mount_point` is the deepest ancestor of `path`.
///
/// When two entries have the same mount point, the later entry in `entries` wins (matching Linux
/// over-mount semantics). Both `path` and mount points are compared as POSIX slash-separated
/// paths so tests work identically on Windows and Unix.
pub fn mount_for_path<'a>(entries: &'a [MountEntry], path: &Path) -> Option<&'a MountEntry> {
    let target = posix_clean(path);
    let mut best: Option<(usize, &'a MountEntry)> = None;
    for entry in entries {
        let mp = posix_clean(&entry.mount_point);
        if is_posix_ancestor(&mp, &target) {
            let depth = mp.len();
            if best.is_none_or(|(best_len, _)| depth >= best_len) {
                best = Some((depth, entry));
            }
        }
    }
    best.map(|(_, entry)| entry)
}

fn posix_clean(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() && s.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

fn is_posix_ancestor(ancestor: &str, path: &str) -> bool {
    if ancestor.is_empty() || path.is_empty() {
        return false;
    }
    if ancestor == "/" {
        return path.starts_with('/');
    }
    if path == ancestor {
        return true;
    }
    path.strip_prefix(ancestor)
        .is_some_and(|rest| rest.starts_with('/'))
}
