//! What a macOS `.app` bundle needs to update itself that other installations do not: where it
//! must not be run from, and (on macOS) the installation itself.
//!
//! [`crate::updater`] owns the flow: the manifest, the download, its size and SHA-256. The
//! application asks this module only one thing: why its own bundle cannot update itself
//! ([`running_blocker`]), so that it can say what to do about it. [`crate::updater::installed_files`]
//! already answers `None` for such a copy.
//!
//! # What the installation does with a downloaded zip
//!
//! In this order, and the installed bundle is not touched until the last step:
//!
//! 1. The size (where the manifest states one) and the SHA-256 of the download are checked
//!    ([`crate::updater`], before anything is written).
//! 2. An exclusive lock is taken on `.<name>.app.update-lock` beside the bundle. A second copy
//!    that tries while it is held, or a folder where no lock can be taken, is refused. The
//!    removal of leftovers at launch ([`crate::updater::clean_up`]) takes the same lock. A
//!    [`crate::updater::Guarded`] session then compares the bundle with the one it started from
//!    (`Identity`); a bundle replaced since, by hand or by another copy's update, is refused
//!    before anything is staged, and the comparison is made again just before step 6.
//! 3. The zip is unpacked beside the bundle with `ditto`. It must hold a bundle of the installed
//!    one's name, or exactly one bundle of any name (the reader may have renamed theirs; it
//!    keeps the reader's name). That bundle must have an `Info.plist` and an executable of the
//!    running one's name.
//! 4. A `com.apple.quarantine` attribute anywhere in the unpacked copy is removed, from that
//!    copy only; one that cannot be removed refuses the update. The updater's own downloads get
//!    none (the application does not set `LSFileQuarantineEnabled`), so one comes from the zip.
//! 5. `codesign --verify --deep --strict` must pass on it, and its `CFBundleIdentifier` must be
//!    the installed bundle's. An ad-hoc signature passes: this finds a damaged or altered
//!    bundle, and says nothing about who made it.
//! 6. Its files are written through to the disk, and it is exchanged with the installed bundle
//!    in one step (`renamex_np` with `RENAME_SWAP`), so there is no moment without a bundle of
//!    that name. A volume without that call (it answers `ENOTSUP` or `EINVAL`; FAT answers
//!    `ENOTEMPTY`) gets the two renames of [`crate::selfupdate::swap_in`] with their undo by
//!    default. With the `exchange-required` Cargo feature, those volumes get an install error
//!    and the running bundle stays in place. The old bundle is left as `<name>.app.old` until
//!    the next launch removes it.
//!
//! Deliberately not here: checking a Developer ID or notarisation, asking for administrator
//! rights for a folder that cannot be written, and moving the application to `/Applications`.

use std::fmt;
use std::path::Path;

#[cfg(target_os = "macos")]
pub(crate) mod macos;

/// Why a bundle cannot be updated where it is. The `Display` text is plain English; an
/// application words its own from the variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Blocker {
    /// macOS runs a quarantined application that has not been moved from where it was
    /// downloaded or unpacked from a private read-only copy (App Translocation). The reader
    /// moves it to the Applications folder with Finder and opens it from there.
    Translocated,
    /// The bundle is on a read-only volume, as an application opened inside its disk image is.
    /// The reader moves it to the Applications folder.
    ReadOnlyVolume,
    /// The folder the bundle is in cannot be written to by this user.
    FolderNotWritable,
}

impl fmt::Display for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Translocated => {
                "macOS is running a temporary copy of the app; move it to the Applications folder first"
            }
            Self::ReadOnlyVolume => {
                "the app is on a read-only disk; move it to the Applications folder first"
            }
            Self::FolderNotWritable => "the folder the app is in cannot be written to",
        })
    }
}

/// Whether `path` is inside an App Translocation mount:
/// `/private/var/folders/…/AppTranslocation/…` (or the same through the `/var` link). A pure
/// look at the path.
pub fn is_translocated(path: &Path) -> bool {
    let temporary = ["/private/var/folders", "/var/folders"]
        .iter()
        .any(|root| path.starts_with(root));
    temporary
        && path
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// What stands in the way of updating the bundle at `bundle`, if anything does. Always `None`
/// on systems other than macOS. A path that does not exist, or has no folder, reads as a folder
/// that cannot be written.
pub fn blocker(bundle: &Path) -> Option<Blocker> {
    #[cfg(target_os = "macos")]
    {
        classify(
            is_translocated(bundle),
            macos::read_only_volume(bundle),
            || {
                bundle
                    .parent()
                    .is_some_and(crate::appimage::folder_is_writable)
            },
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = bundle;
        None
    }
}

/// [`blocker`] for the bundle this process runs from. `None` too for a process that is not in a
/// bundle (a cargo build), and on other systems.
///
/// ```no_run
/// use mdshared_app::bundle::{self, Blocker};
/// match bundle::running_blocker() {
///     Some(Blocker::Translocated | Blocker::ReadOnlyVolume) => { /* "move me to Applications" */ }
///     Some(_) => { /* "this folder cannot be written" */ }
///     None => {}
/// }
/// ```
pub fn running_blocker() -> Option<Blocker> {
    let exe = std::env::current_exe().ok()?;
    blocker(&crate::updater::bundle_of(&exe)?)
}

/// What a running process knows its bundle by, to tell later whether the bundle at the same
/// path is still the one it started from. Captured once at launch by
/// [`crate::updater::Guarded::new`] and compared under the install lock.
///
/// It holds the device and inode of the bundle folder, and the device, inode, size and
/// modification time of its main executable (`Contents/MacOS/<name>`). What changes them:
///
/// - An update by this toolkit exchanges the staged folder with the installed one
///   (`renamex_np` with `RENAME_SWAP`, or two renames): the path stays and the folder's inode
///   changes.
/// - Dragging a newer copy over it in Finder, or any delete-and-copy, puts a new folder at the
///   path, so a new inode.
/// - A copy over the folder's contents (`ditto` or `cp -R` into it) keeps the folder but writes
///   the executable anew: a new inode, or the same inode with a new size or modification time.
///
/// Reading the bundle does not change it, and neither does editing a file other than the
/// executable inside it. Both paths are followed through links, as the rest of the bundle
/// installation follows them.
#[cfg(all(unix, any(target_os = "macos", test)))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    executable: std::ffi::OsString,
    folder: (u64, u64),
    program: (u64, u64, u64, i64, i64),
}

#[cfg(all(unix, any(target_os = "macos", test)))]
impl Identity {
    /// The identity of the bundle at `bundle` whose main executable is called `executable`.
    /// `None` when the bundle is not a folder or the executable is not a file.
    pub(crate) fn capture(bundle: &Path, executable: &std::ffi::OsStr) -> Option<Identity> {
        use std::os::unix::fs::MetadataExt;
        let folder = std::fs::metadata(bundle).ok().filter(|m| m.is_dir())?;
        let program = std::fs::metadata(bundle.join("Contents/MacOS").join(executable))
            .ok()
            .filter(|m| m.is_file())?;
        Some(Identity {
            executable: executable.to_os_string(),
            folder: (folder.dev(), folder.ino()),
            program: (
                program.dev(),
                program.ino(),
                program.size(),
                program.mtime(),
                program.mtime_nsec(),
            ),
        })
    }

    /// Whether the bundle at `bundle` is still the one this identity was captured from. False
    /// when it is gone or no longer has the executable.
    pub(crate) fn matches(&self, bundle: &Path) -> bool {
        Identity::capture(bundle, &self.executable).as_ref() == Some(self)
    }
}

/// Why the bundle installation stopped, typed so that [`crate::updater::Guarded`] can tell
/// its cases apart. The ordinary [`crate::updater::install`] gets the `Display` text, which for
/// `Busy` and `Failed` is the text it has always had.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Another installation holds the bundle's lock.
    Busy,
    /// The bundle at the path is not the one the session captured at launch.
    Changed,
    /// Anything else: the lock could not be taken, the download is not a bundle of this
    /// application, the swap failed.
    Failed(String),
}

#[cfg(any(target_os = "macos", test))]
impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Busy => "another copy of the app is installing an update",
            Self::Changed => "the installed app changed since this copy started",
            Self::Failed(message) => message,
        })
    }
}

#[cfg(any(target_os = "macos", test))]
impl From<String> for Refusal {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

#[cfg(any(target_os = "macos", test))]
impl From<&str> for Refusal {
    fn from(message: &str) -> Self {
        Self::Failed(message.to_string())
    }
}

/// The order of the answers: a translocated mount is also read-only, and says more.
#[cfg(any(target_os = "macos", test))]
fn classify(
    translocated: bool,
    read_only: bool,
    writable: impl FnOnce() -> bool,
) -> Option<Blocker> {
    if translocated {
        Some(Blocker::Translocated)
    } else if read_only {
        Some(Blocker::ReadOnlyVolume)
    } else {
        (!writable()).then_some(Blocker::FolderNotWritable)
    }
}

/// The text of the one `<string>` in the XML `plutil -extract … xml1` writes. `None` for
/// anything else, an empty string, or one with characters no bundle identifier has.
#[cfg(any(target_os = "macos", test))]
fn plist_string(xml: &str) -> Option<&str> {
    let (_, rest) = xml.split_once("<string>")?;
    let (value, after) = rest.split_once("</string>")?;
    let plain = !value.is_empty()
        && value
            .chars()
            .all(|c| !c.is_control() && c != '<' && c != '&');
    (plain && !after.contains("<string>")).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_translocation_mount_of_the_temporary_folders_reads_as_translocated() {
        let yes = [
            "/private/var/folders/ab/cd0/T/AppTranslocation/11-22/d/Sözlük.app",
            "/var/folders/ab/cd0/T/AppTranslocation/11-22/d/Sozluk.app/Contents/MacOS/sozluk",
        ];
        let no = [
            "/Applications/Sözlük.app",
            "/Users/x/AppTranslocation/Sözlük.app",
            "/private/var/folders/ab/cd0/T/Sözlük.app",
            "/private/var/folders/ab/cd0/T/AppTranslocationNot/d/Sözlük.app",
            "/Volumes/Sözlük/Sözlük.app",
            "private/var/folders/AppTranslocation/x.app",
            "",
        ];
        for p in yes {
            assert!(is_translocated(Path::new(p)), "{p}");
        }
        for p in no {
            assert!(!is_translocated(Path::new(p)), "{p}");
        }
    }

    #[test]
    fn the_blocker_that_says_most_is_the_answer() {
        let never = || -> bool { panic!("the folder is not probed") };
        assert_eq!(classify(true, true, never), Some(Blocker::Translocated));
        assert_eq!(classify(true, false, never), Some(Blocker::Translocated));
        assert_eq!(classify(false, true, never), Some(Blocker::ReadOnlyVolume));
        assert_eq!(
            classify(false, false, || false),
            Some(Blocker::FolderNotWritable)
        );
        assert_eq!(classify(false, false, || true), None);
        for b in [
            Blocker::Translocated,
            Blocker::ReadOnlyVolume,
            Blocker::FolderNotWritable,
        ] {
            assert!(!b.to_string().is_empty());
        }
    }

    #[test]
    fn a_process_outside_a_bundle_has_no_blocker() {
        assert_eq!(running_blocker(), None);
    }

    /// A folder of the test's own with a bundle `X.app` in it, removed when dropped.
    #[cfg(unix)]
    struct Scratch(std::path::PathBuf);

    #[cfg(unix)]
    impl Scratch {
        fn new(name: &str) -> Scratch {
            let d = std::env::temp_dir().join(format!(
                "mdshared-bundle-identity-{name}-{}",
                std::process::id()
            ));
            _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            Scratch(d)
        }

        /// A bundle at `name` whose executable `run` holds `body`.
        fn bundle(&self, name: &str, body: &str) -> std::path::PathBuf {
            let bundle = self.0.join(name);
            std::fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
            std::fs::write(bundle.join("Contents/MacOS/run"), body).unwrap();
            std::fs::write(bundle.join("Contents/Info.plist"), "<plist/>").unwrap();
            bundle
        }
    }

    #[cfg(unix)]
    impl Drop for Scratch {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    const RUN: &str = "run";

    #[cfg(unix)]
    #[test]
    fn an_untouched_bundle_keeps_its_identity_even_when_other_files_in_it_change() {
        let dir = Scratch::new("same");
        let app = dir.bundle("X.app", "v1");
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        assert!(id.matches(&app));
        std::fs::write(app.join("Contents/Info.plist"), "<plist>edited</plist>").unwrap();
        std::fs::write(app.join("Contents/Resources"), "added").unwrap();
        assert!(id.matches(&app));
        assert_eq!(Identity::capture(&app, RUN.as_ref()), Some(id));
    }

    #[cfg(unix)]
    #[test]
    fn a_bundle_exchanged_into_the_path_is_another_bundle() {
        // What an update by this toolkit, or by another account's copy of the app, does: the
        // new folder takes the name and the old one moves aside.
        let dir = Scratch::new("swap");
        let app = dir.bundle("X.app", "v1");
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        let new = dir.bundle("X.app.new", "v1");
        std::fs::rename(&app, dir.0.join("X.app.old")).unwrap();
        std::fs::rename(&new, &app).unwrap();
        assert!(!id.matches(&app));
        // The old folder under its new name is still the one captured: the folder is what
        // counts, not the name.
        let old = Identity::capture(&dir.0.join("X.app.old"), RUN.as_ref()).unwrap();
        assert_eq!(old.folder, id.folder);
    }

    #[cfg(unix)]
    #[test]
    fn a_bundle_deleted_and_copied_again_is_another_bundle() {
        let dir = Scratch::new("drag");
        let app = dir.bundle("X.app", "v1");
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        // Keep the old inode alive, so the system cannot give it to the new folder.
        let _kept = dir.bundle("keep", "x");
        std::fs::rename(&app, dir.0.join("keep/Trash.app")).unwrap();
        let again = dir.bundle("X.app", "v1");
        assert_eq!(again, app);
        assert!(!id.matches(&app));
    }

    #[cfg(unix)]
    #[test]
    fn an_executable_written_anew_inside_the_same_folder_is_another_bundle() {
        let dir = Scratch::new("exe");
        let app = dir.bundle("X.app", "v1");
        let exe = app.join("Contents/MacOS/run");
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        // Replaced by a rename, as ditto does: a new inode.
        std::fs::write(app.join("Contents/MacOS/.run.tmp"), "v2").unwrap();
        std::fs::rename(app.join("Contents/MacOS/.run.tmp"), &exe).unwrap();
        assert!(!id.matches(&app));
        // Rewritten in place, as cp does: the same inode, another size.
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        std::fs::write(&exe, "version 2").unwrap();
        assert!(!id.matches(&app));
        // The same inode and size, a later modification time.
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        let file = std::fs::File::options().write(true).open(&exe).unwrap();
        let later = std::fs::metadata(&exe).unwrap().modified().unwrap()
            + std::time::Duration::from_secs(5);
        file.set_modified(later).unwrap();
        assert!(!id.matches(&app));
    }

    #[cfg(unix)]
    #[test]
    fn a_missing_bundle_or_executable_has_no_identity_and_matches_nothing() {
        let dir = Scratch::new("gone");
        let app = dir.bundle("X.app", "v1");
        assert_eq!(Identity::capture(&dir.0.join("Y.app"), RUN.as_ref()), None);
        assert_eq!(Identity::capture(&app, "other".as_ref()), None);
        assert_eq!(
            Identity::capture(&app.join("Contents/MacOS/run"), RUN.as_ref()),
            None
        );
        assert_eq!(Identity::capture(&app, "".as_ref()), None);
        let id = Identity::capture(&app, RUN.as_ref()).unwrap();
        std::fs::remove_file(app.join("Contents/MacOS/run")).unwrap();
        assert!(!id.matches(&app));
        std::fs::remove_dir_all(&app).unwrap();
        assert!(!id.matches(&app));
    }

    #[test]
    fn a_refusal_reads_as_the_ordinary_installers_text() {
        assert_eq!(
            Refusal::Busy.to_string(),
            "another copy of the app is installing an update"
        );
        assert_eq!(
            Refusal::from("no bundle name").to_string(),
            "no bundle name"
        );
        assert_eq!(
            Refusal::from(String::from("x")),
            Refusal::Failed("x".to_string())
        );
        assert!(!Refusal::Changed.to_string().is_empty());
    }

    #[test]
    fn the_identifier_is_the_one_string_of_the_extract() {
        let xml = "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<string>com.kaan88.sozluk</string>\n</plist>\n";
        assert_eq!(plist_string(xml), Some("com.kaan88.sozluk"));
        for bad in [
            "",
            "<plist/>",
            "<string></string>",
            "<string>a",
            "<string>a</string><string>b</string>",
            "<string>a<b></string>",
            "<string>a\nb</string>",
        ] {
            assert_eq!(plist_string(bad), None, "{bad:?}");
        }
    }
}
