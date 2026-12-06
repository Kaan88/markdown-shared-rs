//! The Windows installation lock, held around all writes beside the installed executable.
//! The lock file stays in place when its handle closes, including when a process dies. An
//! updater using the lock coordinates with other callers using the same protocol.

use super::{App, Fetch, Files, Guarded, InstallError, Offer, Platform};
use crate::runs::file_id_windows;
use crate::selfupdate::{retired, staged, swap_in_preserving_backups, with_suffix};
use crate::updater::{checked_download, download_pairs, missing_companions, record_version};
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

pub(super) fn session(app: App, mut files: Files) -> Result<Guarded, InstallError> {
    let name = |path: &Path| {
        path.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            && path
                .file_name()
                .is_some_and(|n| !n.as_encoded_bytes().contains(&b':'))
    };
    let bad_path =
        || InstallError::Failed("The update needs executable files in one folder.".into());
    if !name(&files.app) || !regular(&files.app).map_err(failed)? {
        return Err(bad_path());
    }
    // Resolve parent aliases and the main executable's short name so they lead to one lock.
    let main = files.app.canonicalize().map_err(failed)?;
    let dir = main.parent().ok_or_else(bad_path)?;
    if !name(&main) {
        return Err(bad_path());
    }
    let mut names = vec![main.file_name().ok_or_else(bad_path)?.to_os_string()];
    for path in files.engine.iter_mut().chain(&mut files.extras) {
        if !name(path) || path.parent() != files.app.parent() {
            return Err(bad_path());
        }
        let mut resolved = dir.join(path.file_name().ok_or_else(bad_path)?);
        if regular(&resolved).map_err(failed)? {
            resolved = resolved.canonicalize().map_err(failed)?;
        }
        let leaf = resolved.file_name().ok_or_else(bad_path)?;
        if resolved.parent() != Some(dir) || names.iter().any(|n| n.eq_ignore_ascii_case(leaf)) {
            return Err(bad_path());
        }
        names.push(leaf.to_os_string());
        *path = resolved;
    }
    files.app = main;
    let identity = file_id_windows::read(&files.app).ok_or(InstallError::InstallationChanged)?;
    Ok(Guarded {
        app,
        files,
        identity,
    })
}

fn failed(e: io::Error) -> InstallError {
    InstallError::Failed(e.to_string())
}

fn acquire(app: &Path) -> Result<File, InstallError> {
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        // Other updaters may open the same file to try_lock. Nobody may rename or delete it
        // while any updater has it open, and a reparse point is opened as itself.
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(with_suffix(app, ".lck"))
        .map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied => InstallError::InstallerRequired,
            _ => failed(e),
        })?;
    if !plain_file(&file.metadata().map_err(failed)?) {
        return Err(InstallError::Failed(
            "The update lock must be a regular file.".into(),
        ));
    }
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(InstallError::Busy),
        Err(TryLockError::Error(e)) => Err(failed(e)),
    }
}

fn verify(session: &Guarded) -> Result<(), InstallError> {
    let app = &session.files.app;
    if !regular(app).unwrap_or(false)
        || file_id_windows::read(app).as_ref() != Some(&session.identity)
    {
        return Err(InstallError::InstallationChanged);
    }
    Ok(())
}

fn plain_file(info: &fs::Metadata) -> bool {
    info.is_file() && info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

/// Neither links nor directories are acceptable, even when the link's destination is absent.
fn regular(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) if plain_file(&info) => Ok(true),
        Ok(_) => Err(io::Error::new(
            ErrorKind::InvalidData,
            format!("{} is not a regular file", path.display()),
        )),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn remove_regular(path: &Path) -> io::Result<()> {
    if regular(path)? {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn create_stage(path: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(path)
}

/// Owns only the stages this call created. Always dropped before the install lock is released.
#[derive(Default)]
struct Stages {
    paths: Vec<PathBuf>,
    writers: Vec<File>,
}

impl Stages {
    fn write(&mut self, target: &Path, bytes: &[u8]) -> io::Result<()> {
        let path = staged(target);
        let mut file = create_stage(&path)?;
        self.paths.push(path);
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        self.writers.push(file);
        written
    }

    fn swap(mut self, targets: &[PathBuf]) -> io::Result<()> {
        // Keep the exclusive writers through the last download and close them for the rename.
        self.writers.clear();
        swap_in_preserving_backups(targets)?;
        self.paths.clear();
        Ok(())
    }
}

impl Drop for Stages {
    fn drop(&mut self) {
        self.writers.clear();
        for path in &self.paths {
            _ = remove_regular(path);
        }
    }
}

fn prepare(target: &Path) -> io::Result<()> {
    if regular(target)? {
        regular(&retired(target))?;
    }
    remove_regular(&staged(target))
}

pub(super) fn install(session: &Guarded, offer: &Offer, fetch: Fetch) -> Result<(), InstallError> {
    let files = &session.files;
    {
        // Report an already busy installation before downloading. Let other updaters work
        // while the main executable downloads, then check the identity again before any stage.
        let _lock = acquire(&files.app)?;
        verify(session)?;
    }
    if offer.version <= session.app.current_version() {
        return Err(InstallError::Failed(
            "The offer is no newer than the running version.".into(),
        ));
    }
    let pairs = download_pairs(offer, files).map_err(InstallError::Failed)?;
    let ((download, target), companions) = pairs.split_first().expect("the application is first");
    let (target, bytes) =
        checked_download(download, target, fetch).map_err(InstallError::Failed)?;
    let _lock = acquire(&files.app)?;
    verify(session)?;
    let targets = files.targets();
    for path in &targets {
        prepare(path).map_err(failed)?;
    }
    let mut stages = Stages::default();
    stages.write(target, &bytes).map_err(failed)?;
    drop(bytes);
    for (download, target) in companions {
        let (target, bytes) =
            checked_download(download, target, fetch).map_err(InstallError::Failed)?;
        stages.write(target, &bytes).map_err(failed)?;
    }
    verify(session)?;
    stages.swap(&targets).map_err(failed)?;
    record_version(&session.app, &offer.version);
    Ok(())
}

pub(super) fn clean_up(session: &Guarded) {
    let Ok(_lock) = acquire(&session.files.app) else {
        return;
    };
    if verify(session).is_err() {
        return;
    }
    for target in session.files.targets() {
        if remove_regular(&staged(&target)).is_ok() && matches!(regular(&target), Ok(true)) {
            _ = remove_regular(&retired(&target));
        }
    }
}

pub(super) fn restore(
    session: &Guarded,
    manifest: &[u8],
    platform: Platform,
    fetch: Fetch,
) -> Result<bool, String> {
    let files = &session.files;
    let wanted = {
        let Ok(_lock) = acquire(&files.app) else {
            return Ok(false);
        };
        if verify(session).is_err() {
            return Ok(false);
        }
        missing_companions(&session.app, files, manifest, platform)?
    };
    let mut restored = false;
    for (download, target) in wanted {
        let (target, bytes) = checked_download(&download, target, fetch)?;
        let Ok(_lock) = acquire(&files.app) else {
            return Ok(restored);
        };
        if verify(session).is_err() {
            return Ok(restored);
        }
        if regular(target).map_err(|e| e.to_string())? {
            continue;
        }
        remove_regular(&staged(target)).map_err(|e| e.to_string())?;
        let mut stages = Stages::default();
        stages.write(target, &bytes).map_err(|e| e.to_string())?;
        stages
            .swap(&[target.to_path_buf()])
            .map_err(|e| e.to_string())?;
        restored = true;
    }
    Ok(restored)
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
