//! The opt-in updater session. The application captures it at launch and uses the same session
//! for startup maintenance and for updates offered to that process. Only Windows uses the new
//! lock. The AppImage and bundle updaters own their locks as before.

use super::{App, Event, Fetch, FetchFn, Files, Offer, Platform, Updates, launch_check, spawn};
use std::fmt;

#[cfg(windows)]
mod windows;

/// Why a guarded installation could not finish. The shell can give the first three cases
/// their own messages and show the details of other failures in its log.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InstallError {
    /// Another updater holds the installation's lock. Try again later.
    Busy,
    /// This account cannot open or create the lock file. Run the installer to update.
    InstallerRequired,
    /// The installed executable changed since this session began. Reopen the application
    /// before checking for or installing an update.
    InstallationChanged,
    /// Another error, such as a failed download or swap.
    Failed(String),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "Another copy is installing an update. Try again later.",
            Self::InstallerRequired => "Run the installer to update this installation.",
            Self::InstallationChanged => {
                "The installation changed. Reopen the app to check for updates."
            }
            Self::Failed(message) => message,
        })
    }
}

impl std::error::Error for InstallError {}

/// One running application's view of its installation. Create it once at launch, before
/// checking for updates, and keep it for the lifetime of that process. Clones keep the same
/// Windows file identity, so an older process cannot install over a replacement it observes
/// after downloading. This value does not hold a lock while idle.
#[derive(Clone, Debug)]
pub struct Guarded {
    app: App,
    files: Files,
    #[cfg(windows)]
    identity: crate::runs::file_id_windows::FileId,
}

impl Guarded {
    /// Captures the installed executable's identity on Windows, without changing any files.
    /// Use the paths returned by [`super::installed_files`]. The main file must exist and the
    /// companions must be executable paths beside it. On other platforms this stores the
    /// paths for their ordinary updater.
    pub fn new(app: App, files: Files) -> Result<Self, InstallError> {
        #[cfg(windows)]
        return windows::session(app, files);
        #[cfg(not(windows))]
        Ok(Self { app, files })
    }

    /// Downloads and installs an offer, then records its version in the Windows installed-apps
    /// entry if there is one. A busy installation returns immediately. Windows checks the
    /// executable's identity under the lock before staging and keeps the lock through the swap
    /// and any cleanup. The AppImage and macOS paths use their ordinary installers.
    pub fn install(&self, offer: &Offer, fetch: Fetch) -> Result<(), InstallError> {
        #[cfg(windows)]
        return windows::install(self, offer, fetch);
        #[cfg(not(windows))]
        super::install(offer, &self.files, fetch).map_err(InstallError::Failed)
    }

    /// Removes leftovers while holding the installation's lock. On Windows this silently skips
    /// a busy, inaccessible or changed installation, and keeps the retired copy of a missing
    /// target. AppImage and macOS use their ordinary cleanup.
    pub fn clean_up(&self) {
        #[cfg(windows)]
        windows::clean_up(self);
        #[cfg(not(windows))]
        super::clean_up(&self.files);
    }

    /// Restores missing companions from a manifest of the running version. On Windows, a busy,
    /// inaccessible or changed installation is skipped, and a companion that appeared while
    /// its replacement downloaded is left in place. True when this call restored any files.
    pub fn restore_engine(
        &self,
        manifest: &[u8],
        platform: Platform,
        fetch: Fetch,
    ) -> Result<bool, String> {
        #[cfg(windows)]
        return windows::restore(self, manifest, platform, fetch);
        #[cfg(not(windows))]
        super::restore_engine(&self.app, &self.files, manifest, platform, fetch)
    }

    /// Runs guarded cleanup and, when `due`, posts the ordinary check event after trying to
    /// restore missing companions. The session can still be used for later installations.
    pub fn spawn_at_launch(
        &self,
        due: bool,
        fetch: FetchFn,
        post: impl Fn(Event) + Send + 'static,
    ) {
        let session = self.clone();
        spawn(&self.app, move || {
            session.clean_up();
            if due {
                post(launch_check(&session.app, fetch, |bytes, platform| {
                    _ = session.restore_engine(bytes, platform, &fetch);
                }));
            }
        });
    }

    /// Installs on the update thread and posts its typed result to the shell. Pass that result
    /// to [`Updates::finished_guarded`] if the shell uses the shared update bar.
    pub fn spawn_install(
        &self,
        offer: Offer,
        fetch: FetchFn,
        post: impl FnOnce(Result<(), InstallError>) + Send + 'static,
    ) {
        let session = self.clone();
        spawn(&self.app, move || post(session.install(&offer, &fetch)));
    }
}

impl Updates {
    /// Finishes a guarded update in the bar, returning a message suited to the reason a Windows
    /// installation was refused. Success and other failures use the ordinary bar behaviour.
    pub fn finished_guarded(
        &mut self,
        app: &App,
        result: Result<(), InstallError>,
    ) -> Option<String> {
        let message = match &result {
            Err(
                e @ (InstallError::Busy
                | InstallError::InstallerRequired
                | InstallError::InstallationChanged),
            ) => Some(e.to_string()),
            _ => None,
        };
        self.finished(app, result.map_err(|e| e.to_string()))
            .map(|ordinary| message.unwrap_or(ordinary))
    }
}
