//! Moves a listing between two group files under the library's write lock. The caller
//! composes and reviews both edits, and checks for open buffers with unsaved changes.

use super::{Entry, LibraryLock, MAX_FILE_BYTES, parse_checked, tree};
use crate::{files, paths};
use std::io;
use std::path::Path;

/// One group edit in a [`move_listing`]. Read the group with [`super::read_text_bounded`],
/// keep the exact body and byte order mark flag, and use the library text helpers to
/// compose the replacement body.
pub struct GroupEdit<'a> {
    pub file: &'a Path,
    pub before: &'a str,
    pub after: &'a str,
    pub bom: bool,
}

/// A refused listing move. When the destination was published, report it so the
/// caller can show both groups before the user tries the move again.
#[derive(Debug)]
pub struct MoveListingError {
    /// The destination write completed before the refusal.
    pub destination_written: bool,
    /// The reason for refusal, with [`io::ErrorKind::WouldBlock`] for a busy library.
    pub error: io::Error,
}

impl std::fmt::Display for MoveListingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

impl std::error::Error for MoveListingError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

/// Moves one listing from `source` to `destination` in the library at `dir`. Both group
/// revisions must still match their reviewed bytes. Read-back must show exactly one
/// listing removed and one listing of the same note added, with other entries in order.
/// The caller confirms that both files are free of unsaved changes.
///
/// The library lock covers both checks and both replacements. The destination is
/// written first. If the source cannot be replaced, the destination write is left in
/// place and the error says it was published. Losing the process between renames can
/// leave both listings. A writer outside this lock can still edit either file between
/// the last check and the rename.
pub fn move_listing(
    dir: &Path,
    source: GroupEdit<'_>,
    destination: GroupEdit<'_>,
) -> Result<(), MoveListingError> {
    let refused = |error| MoveListingError {
        destination_written: false,
        error,
    };
    let invalid = |why| refused(io::Error::new(io::ErrorKind::InvalidInput, why));
    let src_before = encode(source.file, source.before, source.bom).map_err(refused)?;
    let src_after = encode(source.file, source.after, source.bom).map_err(refused)?;
    let dst_before =
        encode(destination.file, destination.before, destination.bom).map_err(refused)?;
    let dst_after =
        encode(destination.file, destination.after, destination.bom).map_err(refused)?;
    let src = parse_checked(source.before, dir).map_err(invalid)?;
    let removed = parse_checked(source.after, dir).map_err(invalid)?;
    let dst = parse_checked(destination.before, dir).map_err(invalid)?;
    let added = parse_checked(destination.after, dir).map_err(invalid)?;
    let from = extra_entry(&removed.entries, &src.entries);
    let to = extra_entry(&dst.entries, &added.entries);
    if !from
        .zip(to)
        .is_some_and(|(from, to)| tree::same_note(&from.path, &to.path))
    {
        return Err(invalid(
            "The edited groups do not move one listing of the same note.",
        ));
    }
    let _lock = LibraryLock::try_acquire(dir).map_err(refused)?;
    let from = paths::canonical_or_absolute(source.file);
    let to = paths::canonical_or_absolute(destination.file);
    if paths::same_path(&from, &to)
        || tree::file_identity(&from).is_some_and(|id| tree::file_identity(&to) == Some(id))
    {
        return Err(invalid("A listing move needs two different group files."));
    }
    matches_bytes(source.file, &src_before).map_err(refused)?;
    matches_bytes(destination.file, &dst_before).map_err(refused)?;
    files::replace_checked(destination.file, &dst_after, |target| {
        matches_target(destination.file, target, &to)?;
        matches_bytes(source.file, &src_before)?;
        matches_bytes(target, &dst_before)
    })
    .map_err(|e| refused(file_error(destination.file, e)))?;
    #[cfg(test)]
    if let Some(after_destination) = AFTER_DESTINATION.with(|hook| hook.borrow_mut().take()) {
        after_destination();
    }
    files::replace_checked(source.file, &src_after, |target| {
        matches_target(source.file, target, &from)?;
        matches_target(
            destination.file,
            &std::fs::canonicalize(destination.file)?,
            &to,
        )?;
        matches_bytes(destination.file, &dst_after)?;
        matches_bytes(target, &src_before)
    })
    .map_err(|e| MoveListingError {
        destination_written: true,
        error: file_error(source.file, e),
    })
}

fn matches_target(file: &Path, actual: &Path, expected: &Path) -> io::Result<()> {
    if paths::same_path(&paths::canonical_or_absolute(actual), expected) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} changed its target since it was read", file.display()),
        ))
    }
}

fn extra_entry<'a>(short: &[Entry], long: &'a [Entry]) -> Option<&'a Entry> {
    if long.len() != short.len() + 1 {
        return None;
    }
    let same = |a: &Entry, b: &Entry| {
        a.title == b.title && a.sections == b.sections && tree::same_note(&a.path, &b.path)
    };
    let at = short
        .iter()
        .zip(long)
        .take_while(|(a, b)| same(a, b))
        .count();
    short[at..]
        .iter()
        .zip(&long[at + 1..])
        .all(|(a, b)| same(a, b))
        .then(|| &long[at])
}

fn encode(file: &Path, text: &str, bom: bool) -> io::Result<Vec<u8>> {
    let prefix: &[u8] = if bom { b"\xEF\xBB\xBF" } else { b"" };
    if text.len() > MAX_FILE_BYTES - prefix.len() {
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            format!("{} is larger than a library listing can be", file.display()),
        ));
    }
    Ok([prefix, text.as_bytes()].concat())
}

fn matches_bytes(file: &Path, expected: &[u8]) -> io::Result<()> {
    let actual = files::read_bounded(file, MAX_FILE_BYTES).map_err(|e| file_error(file, e))?;
    if actual != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} changed since it was read", file.display()),
        ));
    }
    Ok(())
}

fn file_error(file: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", file.display()))
}

#[cfg(test)]
thread_local! {
    static AFTER_DESTINATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const SOURCE: &str = "# Source\r\n\r\n- [Work](notes/work.md)\r\n";
    const REMOVED: &str = "# Source\r\n\r\n";
    const DEST: &str = "# Destination\n";
    const ADDED: &str = "# Destination\n\n- [Work](notes/work.md)\n";

    struct Groups {
        dir: PathBuf,
        source: PathBuf,
        dest: PathBuf,
    }

    impl Groups {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "mdshared-move-listing-{tag}-{}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            let source = dir.join("source.md");
            let dest = dir.join("dest.md");
            fs::write(&source, format!("\u{FEFF}{SOURCE}")).unwrap();
            fs::write(&dest, DEST).unwrap();
            Self { dir, source, dest }
        }

        fn move_listing(&self) -> Result<(), MoveListingError> {
            move_listing(
                &self.dir,
                GroupEdit {
                    file: &self.source,
                    before: SOURCE,
                    after: REMOVED,
                    bom: true,
                },
                GroupEdit {
                    file: &self.dest,
                    before: DEST,
                    after: ADDED,
                    bom: false,
                },
            )
        }
    }

    impl Drop for Groups {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn moving_a_listing_checks_both_revisions_and_holds_the_lock_through_both_writes() {
        let g = Groups::new("revisions");
        fs::write(&g.source, format!("\u{FEFF}{SOURCE}Owner edit")).unwrap();
        assert!(!g.move_listing().unwrap_err().destination_written);
        assert_eq!(fs::read_to_string(&g.dest).unwrap(), DEST);
        fs::write(&g.source, format!("\u{FEFF}{SOURCE}")).unwrap();
        fs::write(&g.dest, "# Edited").unwrap();
        assert!(!g.move_listing().unwrap_err().destination_written);
        assert_eq!(
            fs::read_to_string(&g.source).unwrap(),
            format!("\u{FEFF}{SOURCE}")
        );
        fs::write(&g.dest, DEST).unwrap();

        let dir = g.dir.clone();
        AFTER_DESTINATION.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                assert_eq!(
                    LibraryLock::try_acquire(&dir).unwrap_err().kind(),
                    io::ErrorKind::WouldBlock
                );
            }))
        });
        g.move_listing().unwrap();
        assert_eq!(
            fs::read_to_string(&g.source).unwrap(),
            format!("\u{FEFF}{REMOVED}")
        );
        assert_eq!(fs::read_to_string(&g.dest).unwrap(), ADDED);
    }

    #[test]
    fn a_destination_changed_after_the_add_keeps_the_source_listing() {
        let g = Groups::new("destination-conflict");
        let dest = g.dest.clone();
        AFTER_DESTINATION.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                fs::write(dest, "# Another program rewrote the destination").unwrap();
            }))
        });
        let conflict = g.move_listing().unwrap_err();
        assert!(conflict.destination_written);
        assert_eq!(conflict.error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            fs::read_to_string(&g.source).unwrap(),
            format!("\u{FEFF}{SOURCE}")
        );
        assert_eq!(
            fs::read_to_string(&g.dest).unwrap(),
            "# Another program rewrote the destination"
        );
    }

    #[test]
    fn a_source_changed_after_the_add_leaves_the_destination_listing_in_place() {
        let g = Groups::new("source-conflict");
        let source = g.source.clone();
        AFTER_DESTINATION.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                fs::write(source, format!("\u{FEFF}{SOURCE}\r\nOwner edit")).unwrap();
            }))
        });
        let conflict = g.move_listing().unwrap_err();
        assert!(conflict.destination_written);
        assert_eq!(fs::read_to_string(&g.dest).unwrap(), ADDED);
        assert_eq!(
            fs::read_to_string(&g.source).unwrap(),
            format!("\u{FEFF}{SOURCE}\r\nOwner edit")
        );
    }

    #[test]
    fn amplified_section_paths_are_refused_before_either_group_changes() {
        let g = Groups::new("many-large-headings");
        let heading = "a".repeat(900_000);
        let before = format!("## {heading}\n{}", "- [Other](other.md)\n".repeat(16));
        let after = format!("{before}- [Work](notes/work.md)\n");
        fs::write(&g.dest, &before).unwrap();
        let error = move_listing(
            &g.dir,
            GroupEdit {
                file: &g.source,
                before: SOURCE,
                after: REMOVED,
                bom: true,
            },
            GroupEdit {
                file: &g.dest,
                before: &before,
                after: &after,
                bom: false,
            },
        )
        .unwrap_err();
        assert!(!error.destination_written);
        assert_eq!(fs::read_to_string(&g.dest).unwrap(), before);
        assert_eq!(
            fs::read_to_string(&g.source).unwrap(),
            format!("\u{FEFF}{SOURCE}")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_group_symlink_retargeted_after_staging_does_not_replace_either_target() {
        let g = Groups::new("retargeted-group");
        let second = g.dir.join("other.md");
        let link = g.dir.join("alias.md");
        fs::write(&second, DEST).unwrap();
        std::os::unix::fs::symlink(&g.dest, &link).unwrap();
        let moved_link = link.clone();
        let second_target = second.clone();
        files::BEFORE_CHECKED_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_| {
                fs::remove_file(&moved_link).unwrap();
                std::os::unix::fs::symlink(&second_target, &moved_link).unwrap();
            }))
        });
        let refused = move_listing(
            &g.dir,
            GroupEdit {
                file: &g.source,
                before: SOURCE,
                after: REMOVED,
                bom: true,
            },
            GroupEdit {
                file: &link,
                before: DEST,
                after: ADDED,
                bom: false,
            },
        )
        .unwrap_err();
        assert!(!refused.destination_written);
        assert_eq!(fs::read_to_string(&g.dest).unwrap(), DEST);
        assert_eq!(fs::read_to_string(&second).unwrap(), DEST);
    }

    #[cfg(windows)]
    #[test]
    fn a_group_directory_alias_retargeted_after_staging_keeps_both_targets() {
        fn junction(alias: &Path, target: &Path) {
            let result = std::process::Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(alias)
                .arg(target)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }

        let g = Groups::new("retargeted-directory");
        let a = g.dir.join("A");
        let b = g.dir.join("B");
        let alias = g.dir.join("Alias");
        for target in [&a, &b] {
            fs::create_dir(target).unwrap();
            fs::write(target.join("dest.md"), DEST).unwrap();
        }
        junction(&alias, &a);
        let redirected = alias.clone();
        let other = b.clone();
        files::BEFORE_CHECKED_PUBLISH.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |_| {
                fs::remove_dir(&redirected).unwrap();
                junction(&redirected, &other);
            }))
        });
        let result = move_listing(
            &g.dir,
            GroupEdit {
                file: &g.source,
                before: SOURCE,
                after: REMOVED,
                bom: true,
            },
            GroupEdit {
                file: &alias.join("dest.md"),
                before: DEST,
                after: ADDED,
                bom: false,
            },
        );
        fs::remove_dir(&alias).unwrap();
        assert!(!result.unwrap_err().destination_written);
        assert_eq!(fs::read_to_string(a.join("dest.md")).unwrap(), DEST);
        assert_eq!(fs::read_to_string(b.join("dest.md")).unwrap(), DEST);
    }
}
