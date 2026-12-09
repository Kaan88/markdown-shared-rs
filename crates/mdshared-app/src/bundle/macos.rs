//! The installation of a downloaded zip over a macOS bundle: the lock, the staging, the checks
//! and the swap, in the order [`crate::bundle`] lists them. The system calls are in `sys`.

use super::{Identity, Refusal, plist_string};
use crate::selfupdate;
use std::ffi::OsStr;
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod sys;
pub(crate) use sys::read_only_volume;

const QUARANTINE: &str = "com.apple.quarantine";
const NOT_OURS: &str = "the download holds no bundle of this application";

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

/// The hidden file beside `bundle` whose lock says an installation is under way.
fn lock_path(bundle: &Path) -> Option<PathBuf> {
    let mut name = std::ffi::OsString::from(".");
    name.push(bundle.file_name()?);
    name.push(".update-lock");
    Some(bundle.parent()?.join(name))
}

/// The right to stage, swap and remove files beside a bundle, until dropped.
pub(crate) struct InstallLock {
    // Closing it releases the lock, after `drop` has removed the name.
    _file: File,
    path: PathBuf,
}

impl Drop for InstallLock {
    fn drop(&mut self) {
        _ = std::fs::remove_file(&self.path);
    }
}

/// Takes the lock of `bundle` without waiting. Any failure is a refusal: [`Refusal::Busy`]
/// while another installation holds it, [`Refusal::Failed`] when it cannot be taken at all.
pub(crate) fn lock(bundle: &Path) -> Result<InstallLock, Refusal> {
    let cannot = |e: io::Error| Refusal::Failed(format!("the installation cannot be locked: {e}"));
    let path = lock_path(bundle).ok_or("no bundle name")?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        // Another user's file, left by a crash: a lock does not need it to be writable.
        .or_else(|e| File::open(&path).map_err(|_| e))
        .map_err(cannot)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Err(Refusal::Busy),
        Err(TryLockError::Error(e)) => return Err(cannot(e)),
    }
    // The holder before this one removes the name as it lets go: a lock on a file that no
    // longer has the name holds nothing.
    let held = file.metadata().map_err(cannot)?;
    match std::fs::metadata(&path) {
        Ok(named) if (named.dev(), named.ino()) == (held.dev(), held.ino()) => {
            Ok(InstallLock { _file: file, path })
        }
        _ => Err(Refusal::Busy),
    }
}

/// Whether the bundle at `bundle` is still the one `expected` was captured from, when there is
/// one to compare with.
pub(crate) fn still_the_same(bundle: &Path, expected: Option<&Identity>) -> Result<(), Refusal> {
    match expected {
        Some(identity) if !identity.matches(bundle) => Err(Refusal::Changed),
        _ => Ok(()),
    }
}

/// Installs the bundle in `zip` (checked already against its size and hash) over `bundle`. On
/// an error the installed bundle is as it was. With `expected` (a guarded session's), the
/// bundle at `bundle` must still be that one when the lock has been taken, before anything is
/// staged, and again just before the exchange; otherwise nothing is installed and the answer is
/// [`Refusal::Changed`]. A bundle replaced by hand while the lock is held can still slip in
/// between the last check and the exchange: Finder takes no lock.
pub(crate) fn install_as(
    bundle: &Path,
    zip: &[u8],
    expected: Option<&Identity>,
) -> Result<(), Refusal> {
    let _lock = lock(bundle)?;
    still_the_same(bundle, expected)?;
    let archive = with_suffix(bundle, ".zip");
    let unpacked = with_suffix(bundle, ".unzip");
    let staged = selfupdate::staged(bundle);
    // The retired copy goes now, not in `swap_in`: removing a whole bundle there would widen
    // the moment between the last check and the exchange.
    let retired = selfupdate::retired(bundle);
    for p in [&archive, &unpacked, &staged, &retired] {
        selfupdate::remove_any(p).map_err(|e| e.to_string())?;
    }
    let result = stage(bundle, zip, &archive, &unpacked, &staged)
        .map_err(Refusal::from)
        .and_then(|()| still_the_same(bundle, expected))
        .and_then(|()| {
            swap_in(bundle).map_err(|e| {
                Refusal::Failed(format!("the new bundle could not be put in place: {e}"))
            })
        });
    _ = selfupdate::remove_any(&archive);
    _ = selfupdate::remove_any(&unpacked);
    // With no bundle of the name (an undo that failed too), what is left is all there is.
    if result.is_err() && bundle.exists() {
        _ = selfupdate::remove_any(&staged);
    }
    result
}

/// Removes what an earlier installation left beside `bundle`, unless one is under way.
pub(crate) fn clean_up(bundle: &Path) {
    let Ok(_lock) = lock(bundle) else {
        return;
    };
    selfupdate::clean_up(&[bundle.to_path_buf()]);
    for suffix in [".zip", ".unzip"] {
        _ = selfupdate::remove_any(&with_suffix(bundle, suffix));
    }
}

/// Unpacks `zip` and puts the checked bundle in it at `staged`.
fn stage(
    bundle: &Path,
    zip: &[u8],
    archive: &Path,
    unpacked: &Path,
    staged: &Path,
) -> Result<(), String> {
    std::fs::write(archive, zip).map_err(|e| e.to_string())?;
    let status = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(unpacked)
        .stdin(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("the download could not be unpacked".to_string());
    }
    let name = bundle.file_name().ok_or("no bundle name")?;
    let inner = find_bundle(unpacked, name).ok_or(NOT_OURS)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_name = exe.file_name().ok_or("no executable name")?;
    let runs = std::fs::metadata(inner.join("Contents/MacOS").join(exe_name))
        .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if !runs || !inner.join("Contents/Info.plist").is_file() {
        return Err(NOT_OURS.to_string());
    }
    strip_quarantine(&inner)
        .map_err(|e| format!("the download's quarantine mark could not be removed: {e}"))?;
    verify_signature(&inner)?;
    let new = identifier(&inner).ok_or("the download's bundle has no identifier")?;
    let old = identifier(bundle).ok_or("the installed bundle has no identifier")?;
    if new != old {
        return Err(format!(
            "the download is another application ({new}, not {old})"
        ));
    }
    // On the disk before the swap: after a power loss the new name could otherwise be there
    // while the bytes are not.
    sync_tree(&inner).map_err(|e| e.to_string())?;
    std::fs::rename(&inner, staged).map_err(|e| e.to_string())
}

/// The bundle in an unpacked download: the folder of the installed bundle's `name` (the volume
/// matches it whichever way its accents are composed), else the only `.app` folder there is.
fn find_bundle(unpacked: &Path, name: &OsStr) -> Option<PathBuf> {
    let is_folder = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir());
    let named = unpacked.join(name);
    if is_folder(&named) {
        return Some(named);
    }
    let mut apps = std::fs::read_dir(unpacked)
        .ok()?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "app") && is_folder(p));
    let only = apps.next()?;
    apps.next().is_none().then_some(only)
}

/// Calls `visit` for `root` and everything under it, following no link, with whether each is a
/// link.
fn walk(root: &Path, visit: &mut impl FnMut(&Path, bool) -> io::Result<()>) -> io::Result<()> {
    let kind = std::fs::symlink_metadata(root)?.file_type();
    if kind.is_dir() {
        for entry in std::fs::read_dir(root)? {
            walk(&entry?.path(), visit)?;
        }
    }
    visit(root, kind.is_symlink())
}

fn strip_quarantine(root: &Path) -> io::Result<()> {
    walk(root, &mut |path, _| sys::remove_attribute(path, QUARANTINE))
}

fn sync_tree(root: &Path) -> io::Result<()> {
    walk(root, &mut |path, link| {
        if link {
            return Ok(());
        }
        File::open(path)?.sync_all()
    })
}

fn verify_signature(bundle: &Path) -> Result<(), String> {
    let out = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(bundle)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("the download's signature could not be checked: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    Err(format!(
        "the download's code signature does not hold: {}",
        said.trim()
    ))
}

/// The `CFBundleIdentifier` of a bundle, from its `Info.plist` in either of its forms.
fn identifier(bundle: &Path) -> Option<String> {
    let out = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "xml1", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .stdin(Stdio::null())
        .output()
        .ok()
        .filter(|out| out.status.success())?;
    plist_string(std::str::from_utf8(&out.stdout).ok()?).map(str::to_string)
}

/// Whether an error of the exchange means this volume has no such call. `ENOTSUP` and
/// `EINVAL` are what the call documents. A FAT volume (macOS 15) answers `ENOTEMPTY`: it takes
/// the call for a plain rename, which cannot replace a bundle that has anything in it, and an
/// exchange has no such error. Nothing has moved after any of the three.
fn no_swap_here(e: &io::Error) -> bool {
    matches!(
        e.raw_os_error(),
        Some(libc::ENOTSUP | libc::EINVAL | libc::ENOTEMPTY)
    )
}

/// Puts the staged bundle in place of `bundle` and the old one at its retired name.
fn swap_in(bundle: &Path) -> io::Result<()> {
    swap_in_with(bundle, cfg!(feature = "exchange-required"), sys::swap)
}

fn swap_in_with(
    bundle: &Path,
    exchange_required: bool,
    exchange: impl Fn(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    let staged = selfupdate::staged(bundle);
    // Nothing is deleted before the exchange: [`install_as`] removed the retired copy before
    // staging, and deleting a whole bundle here would widen the moment between the last check
    // and the exchange. (The two-rename fallback still removes one that is there after all.)
    let retired = selfupdate::retired(bundle);
    match exchange(&staged, bundle) {
        Ok(()) => {
            // The new bundle is installed. The old one, now at the staged name, goes where
            // [`crate::updater::clean_up`] has always found it; if it cannot (a retired copy
            // is there after all), that removes it from where it is.
            _ = std::fs::rename(&staged, &retired);
        }
        Err(e) if no_swap_here(&e) => {
            if exchange_required {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("this volume cannot exchange application bundles atomically: {e}"),
                ));
            }
            selfupdate::swap_in(&[bundle.to_path_buf()])?;
        }
        Err(e) => return Err(e),
    }
    if let Some(dir) = bundle.parent() {
        _ = File::open(dir).and_then(|d| d.sync_all());
    }
    Ok(())
}

#[cfg(test)]
#[path = "macos_tests.rs"]
mod tests;
