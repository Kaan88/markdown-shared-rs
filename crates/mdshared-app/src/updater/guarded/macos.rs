//! The macOS side of a guarded session: the identity of the `.app` bundle the process started
//! from, captured at launch and compared under the bundle's install lock
//! ([`crate::bundle::macos::lock`]) before the download, before staging and just before the
//! exchange. The lock, the staging, the checks and the swap are [`crate::bundle`]'s.
//!
//! Deliberately not here: a check for a target that is not a bundle (a bare executable has no
//! lock to compare under, so it keeps the file installer), and any change to cleanup or to
//! companion recovery, which a bundle does not have.

use super::{Fetch, Files, Guarded, InstallError, Offer};
use crate::bundle::Identity;
use crate::bundle::macos as bundle;

/// The identity of the bundle at `files.app`, or `None` when it is not a folder (a bare
/// executable, which the ordinary installer handles). A bundle without an executable of the
/// running one's name reads as [`InstallError::InstallationChanged`].
pub(super) fn identity(files: &Files) -> Result<Option<Identity>, InstallError> {
    if !files.app.is_dir() {
        return Ok(None);
    }
    let exe = std::env::current_exe().map_err(|e| InstallError::Failed(e.to_string()))?;
    let name = exe
        .file_name()
        .ok_or_else(|| InstallError::Failed("no executable name".into()))?;
    Identity::capture(&files.app, name)
        .map(Some)
        .ok_or(InstallError::InstallationChanged)
}

pub(super) fn install(session: &Guarded, offer: &Offer, fetch: Fetch) -> Result<(), InstallError> {
    let files = &session.files;
    let Some(identity) = &session.identity else {
        // No bundle at launch (a bare executable, or nothing readable there). A bundle there
        // now is not the one this process started from: never install over it unchecked. The
        // file installer never takes the bundle route and checks again before it stages and
        // before it swaps, so a bundle that appears after this check is refused there.
        if files.app.is_dir() {
            return Err(InstallError::InstallationChanged);
        }
        return crate::updater::install_not_bundle(offer, files, fetch).map_err(|e| {
            if files.app.is_dir() {
                InstallError::InstallationChanged
            } else {
                InstallError::Failed(e)
            }
        });
    };
    // A bundle that can no longer be written reports why, as before, not as a lock failure.
    if let Some(blocker) = crate::bundle::blocker(&files.app) {
        return Err(InstallError::Failed(blocker.to_string()));
    }
    {
        // Report a busy or changed installation before downloading, and let other updaters
        // work while this one downloads; the installer takes the lock again and checks again.
        let _lock = bundle::lock(&files.app)?;
        bundle::still_the_same(&files.app, Some(identity))?;
    }
    crate::updater::install_bundle_as(offer, files, fetch, Some(identity)).map_err(Into::into)
}
