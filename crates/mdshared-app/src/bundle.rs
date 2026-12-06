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
//!    removal of leftovers at launch ([`crate::updater::clean_up`]) takes the same lock.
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
