//! Open the private endpoint directory once and work relative to that handle, so replacing
//! a name in its parent cannot redirect either the lock or the key. Never follow a link
//! or wait for a FIFO in place of either file.

use std::ffi::{CString, OsStr, c_int};
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const NOFOLLOW_NONBLOCK: c_int = libc::O_NOFOLLOW | libc::O_NONBLOCK;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn hostname() -> Option<Vec<u8>> {
    let mut name = [0u8; 256];
    // SAFETY: the buffer is writable and its exact length is passed to gethostname.
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) } != 0 {
        return None;
    }
    let name = name.split(|&b| b == 0).next()?;
    (!name.is_empty()).then(|| name.to_vec())
}

#[cfg(target_os = "linux")]
fn machine_id(bytes: &[u8]) -> Option<Vec<u8>> {
    let id = bytes.trim_ascii();
    (id.len() == 32 && id.iter().all(u8::is_ascii_hexdigit) && id.iter().any(|&b| b != b'0'))
        .then(|| id.to_ascii_lowercase())
}

#[cfg(target_os = "linux")]
fn system_id() -> Option<String> {
    let id = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .into_iter()
        .find_map(|path| machine_id(&std::fs::read(path).ok()?))?;
    Some(crate::update::sha256_hex(
        &[b"machine:", id.as_slice()].concat(),
    ))
}

#[cfg(target_os = "macos")]
fn system_id() -> Option<String> {
    let mut id = [0u8; 16];
    let timeout = libc::timespec {
        tv_sec: 0,
        tv_nsec: 100_000_000,
    };
    // SAFETY: gethostuuid writes a 16-byte UUID; the timeout lives through the call.
    (unsafe { libc::gethostuuid(id.as_mut_ptr(), &timeout) } == 0 && id != [0; 16])
        .then(|| crate::update::sha256_hex(&[b"uuid:", id.as_slice()].concat()))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn hostname_id() -> Option<String> {
    let name = hostname()?;
    Some(crate::update::sha256_hex(
        &[b"hostname:", name.as_slice()].concat(),
    ))
}

#[cfg(target_os = "linux")]
fn namespace_scope(host: String, net: Option<u64>) -> String {
    match net {
        Some(inode) => format!("{host}.{inode}"),
        None => host,
    }
}

#[cfg(target_os = "linux")]
pub(super) fn host_id() -> Option<&'static str> {
    use std::sync::LazyLock;
    static ID: LazyLock<Option<String>> = LazyLock::new(|| {
        let host = system_id().or_else(hostname_id)?;
        // Follow the procfs link to its network namespace, not the link's own inode.
        let net = std::fs::metadata("/proc/self/ns/net")
            .ok()
            .map(|meta| meta.ino());
        Some(namespace_scope(host, net))
    });
    ID.as_deref()
}

#[cfg(target_os = "macos")]
fn cached_macos_id(
    cache: &std::sync::OnceLock<String>,
    machine: impl FnOnce() -> Option<String>,
    hostname: impl FnOnce() -> Option<String>,
) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    if let Some(id) = cache.get() {
        return Some(Cow::Borrowed(id));
    }
    if let Some(id) = machine() {
        return Some(Cow::Borrowed(cache.get_or_init(|| id)));
    }
    hostname().map(Cow::Owned)
}

#[cfg(target_os = "macos")]
pub(super) fn host_id() -> Option<std::borrow::Cow<'static, str>> {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    cached_macos_id(&ID, system_id, hostname_id)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn the_loopback_namespace_is_part_of_the_host_scope_when_readable() {
    assert_ne!(
        namespace_scope("host".into(), Some(1)),
        namespace_scope("host".into(), Some(2))
    );
    assert_eq!(namespace_scope("host".into(), None), "host");
    if let Ok(meta) = std::fs::metadata("/proc/self/ns/net") {
        assert!(host_id().unwrap().ends_with(&format!(".{}", meta.ino())));
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn a_host_uuid_failure_uses_the_hostname_for_one_call_only() {
    use std::borrow::Cow;
    let cache = std::sync::OnceLock::new();
    assert_eq!(
        cached_macos_id(&cache, || None, || Some("host-1".into())),
        Some(Cow::Owned("host-1".into()))
    );
    assert_eq!(
        cached_macos_id(&cache, || None, || Some("host-2".into())),
        Some(Cow::Owned("host-2".into()))
    );
    assert!(cache.get().is_none());
    let no_fallback = || panic!("the UUID is available");
    assert_eq!(
        cached_macos_id(&cache, || Some("uuid".into()), no_fallback),
        Some(Cow::Borrowed("uuid"))
    );
    assert_eq!(
        cached_macos_id(&cache, || panic!("use cached UUID"), no_fallback),
        Some(Cow::Borrowed("uuid"))
    );
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_machine_id_is_validated_and_normalized_before_it_names_a_host() {
    let valid = b"8765432109876543210987654321abCD\n";
    assert_eq!(
        machine_id(valid).unwrap(),
        b"8765432109876543210987654321abcd"
    );
    for bad in [
        b"not a machine id".as_slice(),
        b"00000000000000000000000000000000",
    ] {
        assert!(machine_id(bad).is_none());
    }
}

pub(super) fn random() -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    File::open("/dev/urandom")
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    Some(bytes)
}

fn owned(meta: &std::fs::Metadata) -> bool {
    meta.uid() == user_id()
}

fn user_id() -> libc::uid_t {
    // SAFETY: geteuid takes no arguments and returns the caller's effective uid.
    unsafe { libc::geteuid() }
}

#[cfg(not(target_os = "macos"))]
pub(in crate::single) fn runtime_bases() -> [Option<(PathBuf, bool)>; 2] {
    let uid = user_id();
    // An SSH or cron launch need not inherit the desktop's runtime variables.
    // Prefer the standard login directory, and use the same fallback in all sessions.
    [
        Some((PathBuf::from(format!("/run/user/{uid}")), false)),
        Some((PathBuf::from(format!("/tmp/mdshared-runtime-{uid}")), true)),
    ]
}

#[cfg(target_os = "macos")]
pub(in crate::single) fn runtime_bases() -> [Option<(PathBuf, bool)>; 1] {
    [darwin_user_temp().map(|base| (base, false))]
}

#[cfg(target_os = "macos")]
fn darwin_user_temp() -> Option<PathBuf> {
    let name = libc::_CS_DARWIN_USER_TEMP_DIR;
    // SAFETY: a null pointer and length zero query the required size.
    let len = unsafe { libc::confstr(name, std::ptr::null_mut(), 0) };
    if !(2..=libc::PATH_MAX as usize).contains(&len) {
        return None;
    }
    let mut bytes = vec![0; len];
    // SAFETY: the buffer is writable for the requested length.
    let written = unsafe { libc::confstr(name, bytes.as_mut_ptr().cast(), len) };
    if written <= 1 || written > len || bytes[written - 1] != 0 {
        return None;
    }
    // Strip the trailing separator so O_NOFOLLOW checks the actual final component.
    let path = Path::new(OsStr::from_bytes(&bytes[..written - 1]));
    path.is_absolute().then(|| path.components().collect())
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn the_darwin_fallback_uses_the_systems_private_user_temp_directory() {
    let [Some((base, false))] = runtime_bases() else {
        panic!("the system should supply a user temp directory");
    };
    assert!(base.is_absolute() && base != Path::new("/tmp"));
    assert!(Directory::open(&base, false).is_some());
}

fn open_path(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(NOFOLLOW_NONBLOCK)
        .open(path)
}

pub(in crate::single) fn legacy_file(path: &Path) -> Option<File> {
    let file = open_path(path).ok()?;
    let meta = file.metadata().ok()?;
    (meta.is_file() && owned(&meta)).then_some(file)
}

/// Retire the decimal record this registration superseded. Leave a later launch's
/// replacement or rewrite alone if visible at the check. The old writer takes no
/// lock, so the check and removal cannot be atomic. Unlink never writes through a link.
pub(in crate::single) fn retire_legacy(path: &Path, before: &std::fs::Metadata) {
    if std::fs::symlink_metadata(path).is_ok_and(|now| {
        now.is_file()
            && owned(&now)
            && (now.dev(), now.ino(), now.ctime(), now.ctime_nsec())
                == (
                    before.dev(),
                    before.ino(),
                    before.ctime(),
                    before.ctime_nsec(),
                )
    }) {
        _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
#[test]
fn retirement_leaves_a_new_legacy_record_alone() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("mdshared-retired-port-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let port = dir.join("instance.port");
    fs::write(&port, b"12345").unwrap();
    let before = legacy_file(&port).unwrap().metadata().unwrap();
    let new = dir.join("new.port");
    fs::write(&new, b"54321").unwrap();
    fs::rename(&new, &port).unwrap();
    retire_legacy(&port, &before);
    assert_eq!(fs::read(&port).unwrap(), b"54321");
    fs::remove_dir_all(dir).unwrap();
}

pub(in crate::single) struct Directory(File);

impl Directory {
    pub(in crate::single) fn open(path: &Path, create: bool) -> Option<Self> {
        Self::open_for_owner(path, create, user_id())
    }

    #[cfg(test)]
    pub(in crate::single) fn open_as_other_owner(path: &Path, create: bool) -> Option<Self> {
        Self::open_for_owner(path, create, user_id() ^ 1)
    }

    fn open_for_owner(path: &Path, create: bool, owner: libc::uid_t) -> Option<Self> {
        if create
            && let Err(e) = DirBuilder::new().mode(0o700).create(path)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return None;
        }
        let file = open_path(path).ok()?;
        let meta = file.metadata().ok()?;
        (meta.is_dir() && meta.uid() == owner && meta.mode() & 0o777 == 0o700 && no_grants(&file))
            .then_some(Self(file))
    }

    fn child(&self, name: &OsStr, flags: c_int) -> io::Result<File> {
        let name = name_to_c(name)?;
        // SAFETY: the directory is held open, name is a NUL-terminated single component,
        // and the variadic mode is a promoted int. A successful call gives us an owned fd.
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                flags | NOFOLLOW_NONBLOCK | libc::O_CLOEXEC,
                0o600 as c_int,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat just returned this new file descriptor.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    pub(super) fn create_file(&self, name: &OsStr) -> io::Result<File> {
        self.child(name, libc::O_RDWR | libc::O_CREAT | libc::O_EXCL)
    }

    pub(super) fn read_file(&self, name: &OsStr) -> io::Result<File> {
        self.child(name, libc::O_RDONLY)
    }

    pub(super) fn open_lock(&self, name: &OsStr) -> io::Result<File> {
        self.child(name, libc::O_RDWR)
    }

    pub(super) fn rename(&self, from: &OsStr, to: &OsStr) -> bool {
        let (Ok(from), Ok(to)) = (name_to_c(from), name_to_c(to)) else {
            return false;
        };
        let fd = self.0.as_raw_fd();
        // SAFETY: fd is an open directory and both names are NUL-terminated.
        unsafe { libc::renameat(fd, from.as_ptr(), fd, to.as_ptr()) == 0 }
    }

    pub(super) fn remove(&self, name: &OsStr) -> io::Result<()> {
        let name = name_to_c(name)?;
        // SAFETY: fd is an open directory and name is NUL-terminated. Flags 0 remove files only.
        if unsafe { libc::unlinkat(self.0.as_raw_fd(), name.as_ptr(), 0) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

pub(super) fn private(file: &File) -> bool {
    file.metadata()
        .is_ok_and(|m| m.is_file() && owned(&m) && m.mode() & 0o077 == 0)
        && no_grants(file)
}

#[cfg(not(target_os = "macos"))]
fn no_grants(_file: &File) -> bool {
    // The POSIX ACL mask for named users and groups is already covered by the mode check.
    true
}

#[cfg(target_os = "macos")]
fn no_grants(file: &File) -> bool {
    use std::ffi::c_void;
    use std::ptr::null_mut;
    unsafe extern "C" {
        fn acl_get_fd_np(fd: c_int, kind: c_int) -> *mut c_void;
        fn acl_valid(acl: *mut c_void) -> c_int;
        fn acl_get_entry(acl: *mut c_void, which: c_int, entry: *mut *mut c_void) -> c_int;
        fn acl_get_tag_type(entry: *mut c_void, tag: *mut c_int) -> c_int;
        fn acl_free(acl: *mut c_void) -> c_int;
    }
    // SAFETY: the fd is live; the ACL and its borrowed entries are owned by libSystem until freed.
    unsafe {
        let acl = acl_get_fd_np(file.as_raw_fd(), 0x100); // ACL_TYPE_EXTENDED
        if acl.is_null() {
            return io::Error::last_os_error().kind() == io::ErrorKind::NotFound;
        }
        let mut ok = acl_valid(acl) == 0;
        let mut which = 0; // ACL_FIRST_ENTRY
        while ok {
            let mut entry = null_mut();
            if acl_get_entry(acl, which, &mut entry) != 0 {
                // On a validated Darwin ACL, iteration ends with EINVAL.
                ok = io::Error::last_os_error().kind() == io::ErrorKind::InvalidInput;
                break;
            }
            let mut tag = 0;
            // Deny entries cannot grant access. We deliberately accept no allow entries.
            ok = acl_get_tag_type(entry, &mut tag) == 0 && tag == 2; // ACL_EXTENDED_DENY
            which = -1; // ACL_NEXT_ENTRY
        }
        acl_free(acl);
        ok
    }
}

fn name_to_c(name: &OsStr) -> io::Result<CString> {
    CString::new(name.as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

#[cfg(test)]
#[test]
fn the_kernel_sees_nonblocking_and_close_on_exec_on_private_files() {
    let path = std::env::temp_dir().join(format!("mdshared-unix-flags-{}", std::process::id()));
    let dir = Directory::open(&path, true).unwrap();
    let name = OsStr::new("lock");
    let created = dir.create_file(name).unwrap();
    assert_eq!(
        dir.create_file(name).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    for file in [
        created,
        dir.open_lock(name).unwrap(),
        dir.read_file(name).unwrap(),
    ] {
        // SAFETY: fcntl only queries flags on this open fd; these commands take no extra arg.
        let (status, fd_flags) = unsafe {
            (
                libc::fcntl(file.as_raw_fd(), libc::F_GETFL),
                libc::fcntl(file.as_raw_fd(), libc::F_GETFD),
            )
        };
        assert!(status >= 0 && status & libc::O_NONBLOCK != 0);
        assert!(fd_flags >= 0 && fd_flags & libc::FD_CLOEXEC != 0);
    }
    std::fs::remove_dir_all(path).unwrap();
}
