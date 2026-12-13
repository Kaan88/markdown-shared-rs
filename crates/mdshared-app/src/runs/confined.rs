//! Writing a file inside the library folder so that it cannot land anywhere else, for undo of a
//! record with no signature (ROADMAP I14, `runs/seal.rs`).
//!
//! Undo plans first and writes afterwards, and a path that was inside the library when it was
//! planned need not be when it is written: another program can put a link (a symbolic link, a
//! Windows junction) where one of its folders was in between. A check of the path, however
//! late, leaves a moment after it. So the file is not reached by its path. The library folder
//! is opened, then each folder below it in turn, by name, never through a link, and the file
//! is made or replaced in the folder that was reached:
//!
//! - **Unix:** each folder is opened relative to the one before it with `openat` and
//!   `O_NOFOLLOW`, and the file is created (`O_EXCL`), or written beside itself and renamed
//!   over (`renameat`), relative to the last one. No path is looked up again, so nothing that
//!   is done to the names afterwards changes where the bytes go.
//! - **Windows:** the same, with the calls Windows has for it: each folder is opened relative
//!   to the handle of the one before (`NtCreateFile` with a root directory) as itself and not
//!   as what it links to (`FILE_OPEN_REPARSE_POINT`), and checked not to be a link; the file
//!   is created relative to the last folder's handle, or written beside itself and renamed by
//!   its own handle. The folders are held besides, sharing reads only, so nobody can open one
//!   to write to it (which turning an empty folder into a junction takes), rename it or
//!   remove it; but nothing rests on that, since no path is looked up again.
//!
//! The last name is not followed either: a link under the file's name is refused, never written
//! through. The library folder itself is opened once, as a [`Root`], before undo makes its plan,
//! and every write starts from that handle (review finding A2). The library path is not opened
//! again: if the folder is renamed away, or a link is put where it was, after the plan, the
//! writes still land in the folder the plan was made against, or are refused. Each write
//! works out the folders below the root again, from the path the folder was pinned at. A path
//! that now resolves somewhere else is outside.
//!
//! **The root is the folder its path names** (review finding C9). Pinning works out where the
//! folder is (`canonicalize`) and then opens it; a link put in place of a folder on the way in
//! between would have the handle name another folder than the path kept, and every write
//! would then land in that other folder under the names worked out from the path. So on Unix
//! the folder is opened from `/` down, one name at a time, never through a link, and on
//! Windows the folder opened is asked where it is and must be where the path said.
//!
//! **A file is removed by the handle it was read through** (review finding C8). Undo removes a
//! note or a picture only while it holds the bytes the record names, and a check of the bytes
//! by path followed by a removal by name leaves a moment in which an editor's save (a new file
//! written beside it and renamed over it) would have the new, unchecked file removed.
//! [`remove_checked`] opens the file once, reads it, lets the caller judge the bytes, and
//! removes that same file: on Windows by the handle, opened sharing reads only, so nobody can
//! write to it or rename anything over it meanwhile; on Unix by name, only while the name
//! still leads to the file that was read and nothing was written to it while it was read.
//!
//! Deliberately not here: whether a record may be acted on at all (`seal`), the checks of what
//! a file holds (undo's own), and the writes of a signed record, which go as they always did.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

#[cfg(unix)]
mod unix;
#[cfg(unix)]
use unix::Folder;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Folder;

#[cfg(test)]
thread_local! {
    /// A test's moment between working out where a file is and reaching it: what another
    /// program might do just then.
    pub(super) static BEFORE_REACHING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// A test's moment between working out where the library folder is and opening it.
    pub(super) static BEFORE_PINNING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// A test's moment between reading a file [`remove_checked`] is about to remove and
    /// removing it: what an editor saving the file might do just then.
    pub(super) static BEFORE_REMOVING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs a test's [`BEFORE_REMOVING`], when it set one; nothing outside the tests.
fn before_removing() {
    #[cfg(test)]
    if let Some(now) = BEFORE_REMOVING.with(|hook| hook.borrow_mut().take()) {
        now();
    }
}

/// A folder the writes are held inside (the library folder, or a group's folder), opened once.
/// Every write through it starts from this handle; its path is never opened again.
pub(super) struct Root {
    /// The folder as the disk spelled it when it was opened.
    path: PathBuf,
    dir: std::fs::File,
}

impl Root {
    /// Opens `folder`, following links in its path once, as the application gave it: the
    /// disk is asked where the folder is, and the folder at that place is opened, without
    /// following a link on the way there (Unix), or checked to be at that place once open
    /// (Windows). A link put on the way in between is refused, never followed (review finding
    /// C9), so the handle and the path kept name the same folder.
    pub(super) fn pin(folder: &Path) -> io::Result<Root> {
        let path = std::fs::canonicalize(folder)?;
        #[cfg(test)]
        if let Some(now) = BEFORE_PINNING.with(|hook| hook.borrow_mut().take()) {
            now();
        }
        let dir = Folder::root(&path)?;
        Ok(Root { path, dir })
    }
}

/// The bytes of a file read to its end, at most `max` of them: an error when there are more.
fn read_at_most(file: &mut impl Read, max: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(max.saturating_add(1)).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(io::Error::other("the file is too large to be checked"));
    }
    Ok(bytes)
}

/// What is said when a file undo was about to remove is not the file it checked any more.
fn changed(path: &Path) -> io::Error {
    io::Error::other(format!(
        "{} changed after undo checked it (a program wrote to it just then), so it was kept",
        path.display()
    ))
}

/// Makes the file `path` with `bytes`, only inside `library` and only when nothing has its
/// name. A folder that is missing is not made.
pub(super) fn create_new(library: &Root, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (folder, name) = reach(library, path)?;
    folder.create_new(&name, bytes)
}

/// Writes `bytes` over the file `path`, only inside `library`: a plain file that is there, not
/// read-only, and not a link.
pub(super) fn replace(library: &Root, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (folder, name) = reach(library, path)?;
    folder.replace(&name, bytes, || Ok(()))
}

/// Checks the current bytes through the held folder after staging the replacement.
pub(super) fn replace_checked(
    library: &Root,
    path: &Path,
    bytes: &[u8],
    max: u64,
    accept: impl FnOnce(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let (folder, name) = reach(library, path)?;
    folder.replace(&name, bytes, || {
        crate::files::before_checked_publish(path);
        accept(&folder.read(&name, max)?)
    })
}

/// Removes the file `path`, only inside `root` (the library folder, or the folder a group's
/// library file names): the name itself goes, never what a link under it leads to.
pub(super) fn remove_file(root: &Root, path: &Path) -> io::Result<()> {
    let (folder, name) = reach(root, path)?;
    folder.remove(&name, false)
}

/// The bytes of the file `path`, at most `max`, only inside `root`: read through the folders
/// reached from it without crossing a link, and never through a link under the file's own name.
pub(super) fn read(root: &Root, path: &Path, max: u64) -> io::Result<Vec<u8>> {
    let (folder, name) = reach(root, path)?;
    folder.read(&name, max)
}

/// Removes the file `path`, only inside `root`, and only while the bytes it holds are ones
/// `accept` takes, at most `max` of them: the file is read and removed through one handle, so
/// what is removed is what was judged (review finding C8). A file that changed since, or whose
/// name another file was renamed over, is kept, and the error says so. Never a link.
pub(super) fn remove_checked(
    root: &Root,
    path: &Path,
    max: u64,
    accept: &dyn Fn(&[u8]) -> bool,
) -> io::Result<()> {
    let (folder, name) = reach(root, path)?;
    match folder.remove_checked(&name, max, accept)? {
        true => Ok(()),
        false => Err(changed(path)),
    }
}

/// [`remove_checked`] for a record that is signed, whose removals go where the path leads, as
/// they always did: the folder `path` is in is opened by its path, links on the way followed;
/// the file itself is opened as itself and read and removed through one handle.
pub(super) fn remove_checked_at(
    path: &Path,
    max: u64,
    accept: &dyn Fn(&[u8]) -> bool,
) -> io::Result<()> {
    remove_checked_handle(path, max, &|_, bytes| accept(bytes))
}

pub(super) fn remove_checked_handle(
    path: &Path,
    max: u64,
    accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
) -> io::Result<()> {
    let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} is not a file's path", path.display()),
        ));
    };
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    match Folder::at(parent)?.remove_checked_handle(name, max, accept)? {
        true => Ok(()),
        false => Err(changed(path)),
    }
}

/// The names of the folders from `root` down to the one `path` lies in, as the disk has them
/// now; an error when `path` is not inside `root` or a link is on the way.
pub(super) fn folders_to(root: &Root, path: &Path) -> io::Result<Vec<OsString>> {
    steps(&root.path, path).map(|(folders, _)| folders)
}

/// Removes the folder `path`, only inside `root` and only while it is empty. On Unix a link
/// or a file under the name is refused, not removed.
pub(super) fn remove_dir(root: &Root, path: &Path) -> io::Result<()> {
    let (folder, name) = reach(root, path)?;
    folder.remove(&name, true)
}

/// The first of `roots` that `path` lies below, as the disk has both now. The removal that
/// follows works it out again for itself; this only picks which folder to start from.
pub(super) fn root_of<'a>(roots: &[&'a Path], path: &Path) -> Option<&'a Path> {
    roots
        .iter()
        .copied()
        .find(|root| std::fs::canonicalize(root).is_ok_and(|root| steps(&root, path).is_ok()))
}

/// What is said when a path leads out of the library folder or crosses a link on the way.
pub(super) fn outside(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{} is not inside the library folder, or a link is on the way to it: nothing was \
             written",
            path.display()
        ),
    )
}

/// The folder `path` lies in, reached from `library` without crossing a link, and its name.
fn reach(library: &Root, path: &Path) -> io::Result<(Folder, OsString)> {
    let (steps, name) = steps(&library.path, path)?;
    #[cfg(test)]
    if let Some(now) = BEFORE_REACHING.with(|hook| hook.borrow_mut().take()) {
        now();
    }
    let folder = Folder::open(&library.dir, &steps).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => e,
        _ => outside(path),
    })?;
    Ok((folder, name))
}

/// The names of the folders from `root` (the library folder as the disk spelled it when it
/// was pinned) down to the one `path` lies in, and the file's own name. The names come from
/// asking the disk where the folder is now, so a folder of the library that is a link to
/// another place inside it is reached at that place; one that leads out is refused here, and
/// one that is changed after this is refused when the names are walked.
fn steps(root: &Path, path: &Path) -> io::Result<(Vec<OsString>, OsString)> {
    let plain = path.is_absolute()
        && root.is_absolute()
        && !path.components().any(|c| matches!(c, Component::ParentDir));
    let (Some(name), Some(parent), true) = (path.file_name(), path.parent(), plain) else {
        return Err(outside(path));
    };
    let parent = std::fs::canonicalize(parent)?;
    let below = parent.strip_prefix(root).map_err(|_| outside(path))?;
    let mut steps = Vec::new();
    for part in below.components() {
        match part {
            Component::Normal(step) => steps.push(step.to_os_string()),
            _ => return Err(outside(path)),
        }
    }
    Ok((steps, name.to_os_string()))
}

/// A name beside `name` for the bytes on their way to it.
fn temporary(name: &std::ffi::OsStr, attempt: u32) -> OsString {
    let mut temp = name.to_os_string();
    temp.push(format!(".{}.{attempt}.undo", std::process::id()));
    temp
}

/// The tries at a temporary name before giving up.
const TEMP_TRIES: u32 = 16;

#[cfg(not(any(unix, windows)))]
struct Folder;

#[cfg(not(any(unix, windows)))]
impl Folder {
    fn root(_path: &Path) -> io::Result<std::fs::File> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn open(_root: &std::fs::File, _steps: &[OsString]) -> io::Result<Folder> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn create_new(&self, _name: &std::ffi::OsStr, _bytes: &[u8]) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn replace(
        &self,
        _name: &std::ffi::OsStr,
        _bytes: &[u8],
        _check: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove(&self, _name: &std::ffi::OsStr, _folder: bool) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn at(_path: &Path) -> io::Result<Folder> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn read(&self, _name: &std::ffi::OsStr, _max: u64) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove_checked(
        &self,
        _name: &std::ffi::OsStr,
        _max: u64,
        _accept: &dyn Fn(&[u8]) -> bool,
    ) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn remove_checked_handle(
        &self,
        _name: &std::ffi::OsStr,
        _max: u64,
        _accept: &dyn Fn(&std::fs::File, &[u8]) -> bool,
    ) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    // The tests name the library by its path: each call pins it just before, as undo does
    // before its plan.
    fn pin(library: &Path) -> Root {
        Root::pin(library).expect("the library folder opens")
    }
    fn create_new(library: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
        super::create_new(&Root::pin(library)?, path, bytes)
    }
    fn replace(library: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
        super::replace(&Root::pin(library)?, path, bytes)
    }
    fn remove_file(root: &Path, path: &Path) -> io::Result<()> {
        super::remove_file(&Root::pin(root)?, path)
    }
    fn remove_dir(root: &Path, path: &Path) -> io::Result<()> {
        super::remove_dir(&Root::pin(root)?, path)
    }

    fn scratch(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "mdshared-runs-confined-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch folder");
        crate::paths::canonical_or_absolute(&dir)
    }

    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_vendor = "apple",
        target_os = "freebsd",
        target_os = "netbsd"
    ))]
    #[test]
    fn a_search_only_ancestor_can_be_crossed_to_pin_a_library() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = scratch("search-only");
        // Root can read a search-only directory, so this cannot exercise the permission check.
        if std::fs::metadata(&dir).unwrap().uid() == 0 {
            std::fs::remove_dir_all(&dir).unwrap();
            return;
        }
        let ancestor = dir.join("ancestor");
        let library = ancestor.join("library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::set_permissions(&ancestor, std::fs::Permissions::from_mode(0o111)).unwrap();
        let result = Root::pin(&library);
        std::fs::set_permissions(&ancestor, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(result.is_ok());
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    /// A link at `link` to the folder `target`: a symbolic link, or a junction on Windows,
    /// which needs no leave, so one can always be made where these tests run. A test that
    /// needs one fails when it gets none: it must not pass for having checked nothing.
    pub(crate) fn must_link_folder(target: &Path, link: &Path) {
        assert!(
            link_folder(target, link),
            "no link could be made at {} to {}: this test cannot check anything without one",
            link.display(),
            target.display()
        );
    }

    fn link_folder(target: &Path, link: &Path) -> bool {
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(target, link).is_ok();
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(not(any(unix, windows)))]
        let made = false;
        made && link.join(".").is_dir()
    }

    /// Takes a folder link away without touching what it leads to.
    pub(crate) fn unlink_folder(link: &Path) {
        if std::fs::remove_dir(link).is_err() {
            let _ = std::fs::remove_file(link);
        }
    }

    struct World {
        dir: PathBuf,
        library: PathBuf,
        outside: PathBuf,
    }

    impl Drop for World {
        fn drop(&mut self) {
            unlink_folder(&self.library.join("Sub"));
            unlink_folder(&self.library.join("Link"));
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A library with `Sub/Deep/note.md`, and a folder beside the library with the same.
    fn world(tag: &str) -> World {
        let dir = scratch(tag);
        let (library, outside) = (dir.join("library"), dir.join("outside"));
        for root in [&library, &outside] {
            std::fs::create_dir_all(root.join("Sub/Deep")).expect("folders");
            std::fs::write(root.join("Sub/Deep/note.md"), "old\n").expect("a note");
        }
        World {
            dir,
            library,
            outside,
        }
    }

    #[test]
    fn a_file_is_made_and_replaced_inside_the_library_and_nowhere_it_is_taken() {
        let w = world("inside");
        let new = w.library.join("Sub/Deep/new.md");
        create_new(&w.library, &new, b"made\n").expect("made");
        assert_eq!(read(&new), "made\n");
        // A name that is taken is refused and the file is as it was.
        let taken = create_new(&w.library, &new, b"again\n").expect_err("taken");
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(&new), "made\n");
        let note = w.library.join("Sub/Deep/note.md");
        replace(&w.library, &note, b"new\n").expect("replaced");
        assert_eq!(read(&note), "new\n");
        // Directly in the library folder too, and with nothing written.
        let top = w.library.join("top.md");
        create_new(&w.library, &top, b"").expect("made");
        replace(&w.library, &top, b"top\n").expect("replaced");
        assert_eq!(read(&top), "top\n");
        // No temporary is left, and nothing outside was touched.
        let names: Vec<String> = std::fs::read_dir(w.library.join("Sub/Deep"))
            .expect("the folder")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        assert_eq!(read(&w.outside.join("Sub/Deep/note.md")), "old\n");
    }

    #[test]
    fn a_file_that_is_missing_read_only_or_not_a_file_is_not_replaced() {
        let w = world("refused");
        let missing = w.library.join("Sub/Deep/missing.md");
        assert!(replace(&w.library, &missing, b"x").is_err());
        assert!(!missing.exists());
        assert!(replace(&w.library, &w.library.join("Sub/Deep"), b"x").is_err());
        assert!(w.library.join("Sub/Deep/note.md").is_file());
        let note = w.library.join("Sub/Deep/note.md");
        let mut locked = std::fs::metadata(&note).expect("there").permissions();
        locked.set_readonly(true);
        std::fs::set_permissions(&note, locked).expect("read-only");
        let refused = replace(&w.library, &note, b"x").expect_err("read-only");
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(read(&note), "old\n");
        let mut open = std::fs::metadata(&note).expect("there").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        open.set_readonly(false);
        std::fs::set_permissions(&note, open).expect("writable again");
        // A folder that is not there is not made.
        let deep = w.library.join("Sub/Nowhere/new.md");
        assert!(create_new(&w.library, &deep, b"x").is_err());
        assert!(!w.library.join("Sub/Nowhere").exists());
    }

    #[test]
    fn a_path_outside_the_library_is_refused_however_it_is_spelled() {
        let w = world("outside");
        let other = w.outside.join("Sub/Deep/new.md");
        let dotted = w.library.join("..").join("outside/Sub/Deep/new.md");
        for path in [
            other.as_path(),
            dotted.as_path(),
            w.library.as_path(),
            w.dir.as_path(),
            Path::new("relative/new.md"),
            Path::new(""),
            Path::new("/"),
        ] {
            assert!(
                create_new(&w.library, path, b"x").is_err(),
                "{}",
                path.display()
            );
            assert!(
                replace(&w.library, path, b"x").is_err(),
                "{}",
                path.display()
            );
        }
        // A library folder that is relative, empty or not there reaches nothing.
        let inside = w.library.join("Sub/Deep/new.md");
        for library in [Path::new(""), Path::new("library"), &w.dir.join("none")] {
            assert!(create_new(library, &inside, b"x").is_err());
        }
        assert!(!other.exists() && !inside.exists());
        assert_eq!(read(&w.outside.join("Sub/Deep/note.md")), "old\n");
    }

    /// A folder of the library that is a link out of it, there from the start.
    #[test]
    fn a_link_out_of_the_library_is_not_written_through() {
        let w = world("link");
        must_link_folder(&w.outside.join("Sub"), &w.library.join("Link"));
        let new = w.library.join("Link/Deep/new.md");
        assert!(create_new(&w.library, &new, b"x").is_err());
        let note = w.library.join("Link/Deep/note.md");
        assert!(replace(&w.library, &note, b"x").is_err());
        assert!(!w.outside.join("Sub/Deep/new.md").exists());
        assert_eq!(read(&w.outside.join("Sub/Deep/note.md")), "old\n");
    }

    /// The reviewer's race: the folder is the library's own when the path is worked out, and
    /// a link out of the library when the file is reached. Nothing is written through it.
    #[test]
    fn a_folder_swapped_for_a_link_after_the_path_was_checked_is_not_written_through() {
        for deep in [false, true] {
            let w = world("swap");
            // Each name joined by itself: `mklink` takes a `/` in a path for an option, which
            // is how the two-levels case once made no link and checked nothing.
            let sub = w.library.join("Sub");
            let (real, moved) = if deep {
                (sub.join("Deep"), sub.join("Deep.moved"))
            } else {
                (sub.clone(), w.library.join("Sub.moved"))
            };
            let target = if deep {
                w.outside.join("Sub").join("Deep")
            } else {
                w.outside.join("Sub")
            };
            let swap = {
                let (real, moved, target) = (real.clone(), moved.clone(), target.clone());
                move || {
                    std::fs::rename(&real, &moved).expect("moved away");
                    must_link_folder(&target, &real);
                }
            };
            BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap.clone())));
            let new = w.library.join("Sub/Deep/new.md");
            let refused = create_new(&w.library, &new, b"planted\n").expect_err("a link");
            assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied, "{refused}");
            assert!(!w.outside.join("Sub/Deep/new.md").exists(), "deep: {deep}");
            // Put back as it was, and the same for a file that is replaced.
            unlink_folder(&real);
            std::fs::rename(&moved, &real).expect("moved back");
            BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
            let note = w.library.join("Sub/Deep/note.md");
            assert!(replace(&w.library, &note, b"planted\n").is_err());
            assert_eq!(read(&w.outside.join("Sub/Deep/note.md")), "old\n");
            assert_eq!(
                read(&moved.join(if deep { "note.md" } else { "Deep/note.md" })),
                "old\n"
            );
            unlink_folder(&real);
            std::fs::rename(&moved, &real).expect("moved back");
        }
    }

    #[test]
    fn a_file_and_an_empty_folder_are_removed_inside_and_nothing_outside() {
        let w = world("remove");
        let note = w.library.join("Sub").join("Deep").join("note.md");
        let deep = w.library.join("Sub").join("Deep");
        // A folder that holds something stays, and so does what it holds.
        assert!(remove_dir(&w.library, &deep).is_err());
        assert!(note.is_file());
        // A file is not removed as a folder, nor a folder as a file.
        assert!(remove_dir(&w.library, &note).is_err());
        assert!(remove_file(&w.library, &deep).is_err());
        assert!(note.is_file() && deep.is_dir());
        remove_file(&w.library, &note).expect("removed");
        assert!(!note.exists());
        assert!(remove_file(&w.library, &note).is_err(), "gone already");
        remove_dir(&w.library, &deep).expect("removed");
        assert!(!deep.exists() && w.library.join("Sub").is_dir());
        // Outside, however spelled, nothing goes.
        let other = w.outside.join("Sub").join("Deep").join("note.md");
        for path in [
            other.clone(),
            w.library
                .join("..")
                .join("outside")
                .join("Sub")
                .join("Deep")
                .join("note.md"),
            w.library.clone(),
            w.outside.join("Sub").join("Deep"),
        ] {
            assert!(
                remove_file(&w.library, &path).is_err(),
                "{}",
                path.display()
            );
            assert!(remove_dir(&w.library, &path).is_err(), "{}", path.display());
        }
        assert_eq!(read(&other), "old\n");
        // The root a path lies below is found, and none when it lies below neither.
        let roots = [w.library.as_path(), w.outside.as_path()];
        assert_eq!(root_of(&roots, &other), Some(w.outside.as_path()));
        assert_eq!(
            root_of(&roots, &w.library.join("Sub").join("x.md")),
            Some(w.library.as_path())
        );
        assert_eq!(root_of(&roots, &w.dir.join("x.md")), None);
        assert_eq!(root_of(&[], &other), None);
    }

    /// The race again, for a removal: the folder is a link out of the library by the time the
    /// file is reached. What the link leads to keeps its file and its folder.
    #[test]
    fn a_folder_swapped_for_a_link_is_not_removed_through() {
        let w = world("remove-swap");
        let real = w.library.join("Sub");
        let moved = w.library.join("Sub.moved");
        let target = w.outside.join("Sub");
        let swap = {
            let (real, moved, target) = (real.clone(), moved.clone(), target.clone());
            move || {
                std::fs::rename(&real, &moved).expect("moved away");
                must_link_folder(&target, &real);
            }
        };
        BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap.clone())));
        let note = real.join("Deep").join("note.md");
        assert!(remove_file(&w.library, &note).is_err());
        assert_eq!(read(&target.join("Deep").join("note.md")), "old\n");
        unlink_folder(&real);
        std::fs::rename(&moved, &real).expect("moved back");
        // An empty folder outside is not removed through the link either.
        std::fs::remove_file(target.join("Deep").join("note.md")).expect("emptied");
        BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
        assert!(remove_dir(&w.library, &real.join("Deep")).is_err());
        assert!(target.join("Deep").is_dir());
        unlink_folder(&real);
        std::fs::rename(&moved, &real).expect("moved back");
        // The link itself, asked for by its own name as a folder: on Windows it goes, by the
        // handle that was checked; on Unix it is refused, since nothing removes a name only
        // while it is a link, and a plain file put there in between would go instead (A1).
        // Its target stays either way.
        let link = w.library.join("Link");
        must_link_folder(&target, &link);
        #[cfg(windows)]
        {
            remove_dir(&w.library, &link).expect("the link is removed");
            assert!(!link.exists());
        }
        #[cfg(unix)]
        {
            assert!(remove_dir(&w.library, &link).is_err());
            assert!(std::fs::symlink_metadata(&link).is_ok(), "the link stays");
            // A plain file under a folder's name is refused too, and stays.
            let file = w.library.join("Plain");
            std::fs::write(&file, "kept\n").expect("written");
            assert!(remove_dir(&w.library, &file).is_err());
            assert_eq!(read(&file), "kept\n");
        }
        assert!(target.join("Deep").is_dir());
    }

    /// A link under the file's own name is not written through, and a new file is not made
    /// through one that leads nowhere.
    #[cfg(unix)]
    #[test]
    fn a_link_under_the_files_own_name_is_refused() {
        let w = world("final");
        let victim = w.outside.join("Sub/Deep/note.md");
        let link = w.library.join("Sub/Deep/linked.md");
        std::os::unix::fs::symlink(&victim, &link).expect("a link");
        assert!(replace(&w.library, &link, b"planted\n").is_err());
        assert_eq!(read(&victim), "old\n");
        let nowhere = w.outside.join("Sub/Deep/made.md");
        let dangling = w.library.join("Sub/Deep/dangling.md");
        std::os::unix::fs::symlink(&nowhere, &dangling).expect("a link");
        assert!(create_new(&w.library, &dangling, b"planted\n").is_err());
        assert!(!nowhere.exists());
    }

    /// On Unix a replaced file keeps its mode.
    #[cfg(unix)]
    #[test]
    fn a_replaced_file_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let w = world("mode");
        let note = w.library.join("Sub/Deep/note.md");
        for mode in [0o600, 0o640, 0o755] {
            std::fs::set_permissions(&note, std::fs::Permissions::from_mode(mode)).unwrap();
            replace(&w.library, &note, b"new\n").expect("replaced");
            let now = std::fs::metadata(&note).unwrap().permissions().mode() & 0o777;
            assert_eq!(now, mode);
            assert_eq!(read(&note), "new\n");
        }
    }

    /// Review finding A2: the library folder itself is swapped for a link to another folder
    /// after it was pinned (after undo's plan). Nothing is written there; on Windows the held
    /// folder cannot even be renamed away.
    #[test]
    fn a_library_folder_swapped_for_a_link_after_it_was_pinned_is_not_written_through() {
        let w = world("root-swap");
        let root = pin(&w.library);
        let moved = w.dir.join("library.moved");
        let swapped = std::fs::rename(&w.library, &moved).is_ok();
        assert!(
            swapped || cfg!(windows),
            "only Windows keeps a held folder from being renamed"
        );
        if swapped {
            must_link_folder(&w.outside, &w.library);
        }
        let new = w.library.join("Sub/Deep/new.md");
        let note = w.library.join("Sub/Deep/note.md");
        let made = super::create_new(&root, &new, b"new\n");
        let replaced = super::replace(&root, &note, b"new\n");
        let removed = super::remove_file(&root, &note);
        assert!(!w.outside.join("Sub/Deep/new.md").exists());
        assert_eq!(read(&w.outside.join("Sub/Deep/note.md")), "old\n");
        if swapped {
            assert!(made.is_err() && replaced.is_err() && removed.is_err());
            unlink_folder(&w.library);
            std::fs::rename(&moved, &w.library).expect("moved back");
            assert_eq!(read(&w.library.join("Sub/Deep/note.md")), "old\n");
        }
    }

    /// The library folder swapped for a link at the last moment, after the names were worked
    /// out and before the walk: the walk starts from the folder that was pinned, so the file is
    /// made there and nothing goes through the link. Unix only: Windows refuses the rename.
    #[cfg(unix)]
    #[test]
    fn a_library_folder_swapped_just_before_the_walk_is_written_where_it_was_pinned() {
        let w = world("root-late");
        let root = pin(&w.library);
        let moved = w.dir.join("library.moved");
        let swap = {
            let (library, moved, outside) = (w.library.clone(), moved.clone(), w.outside.clone());
            move || {
                std::fs::rename(&library, &moved).expect("moved away");
                must_link_folder(&outside, &library);
            }
        };
        BEFORE_REACHING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
        super::create_new(&root, &w.library.join("Sub/Deep/new.md"), b"new\n").expect("made");
        assert!(!w.outside.join("Sub/Deep/new.md").exists());
        assert_eq!(read(&moved.join("Sub/Deep/new.md")), "new\n");
        unlink_folder(&w.library);
        std::fs::rename(&moved, &w.library).expect("moved back");
    }

    /// Review finding C9: the library folder's way is swapped for a link between the moment its
    /// place is worked out and the moment it is opened (the folder itself, or the folder it is
    /// in), and swapped back after. The handle would name the folder the link led to while the
    /// path kept names the library, and writes would land there. Pinning refuses instead.
    #[test]
    fn a_library_folder_whose_way_is_swapped_for_a_link_while_it_is_pinned_is_refused() {
        for parent in [false, true] {
            let dir = scratch(if parent { "pin-parent" } else { "pin-self" });
            let (base, decoy) = (dir.join("base"), dir.join("decoy"));
            for root in [&base, &decoy] {
                std::fs::create_dir_all(root.join("library").join("Sub").join("Deep"))
                    .expect("folders");
            }
            let library = base.join("library");
            let (swapped, target) = if parent {
                (base.clone(), decoy.clone())
            } else {
                (library.clone(), decoy.join("library"))
            };
            let moved = swapped.with_extension("moved");
            let swap = {
                let (swapped, moved, target) = (swapped.clone(), moved.clone(), target.clone());
                move || {
                    std::fs::rename(&swapped, &moved).expect("moved away");
                    must_link_folder(&target, &swapped);
                }
            };
            BEFORE_PINNING.with(|hook| *hook.borrow_mut() = Some(Box::new(swap)));
            let pinned = Root::pin(&library);
            unlink_folder(&swapped);
            std::fs::rename(&moved, &swapped).expect("moved back");
            let new = library.join("Sub").join("Deep").join("new.md");
            if let Ok(root) = &pinned {
                let _ = super::create_new(root, &new, b"planted\n");
            }
            let decoy_new = decoy
                .join("library")
                .join("Sub")
                .join("Deep")
                .join("new.md");
            assert!(
                !decoy_new.exists(),
                "parent: {parent}: written where the link led"
            );
            assert!(pinned.is_err(), "parent: {parent}");
            // Once nothing is in the way, the folder is pinned and written to as before.
            let root = pin(&library);
            super::create_new(&root, &new, b"made\n").expect("made");
            assert_eq!(read(&new), "made\n");
            drop(root);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Review finding C8, where the removal is made: a program saves the file (a new file
    /// written beside it and renamed over it, or bytes written into it) between the moment it
    /// is read and the moment it is removed. What is removed is never the new file. On Windows
    /// the file is held while it is read and removed, so the save is refused and the file read
    /// goes; on Unix the save goes through and the removal sees it, and keeps the file.
    #[test]
    fn a_file_is_removed_only_as_it_was_read() {
        for by_path in [false, true] {
            let w = world(if by_path { "checked-path" } else { "checked" });
            let note = w.library.join("Sub").join("Deep").join("note.md");
            let root = pin(&w.library);
            let remove = |accept: &dyn Fn(&[u8]) -> bool| match by_path {
                true => super::remove_checked_at(&note, 64, accept),
                false => super::remove_checked(&root, &note, 64, accept),
            };
            let old = |bytes: &[u8]| bytes == b"old\n";
            // Bytes the caller does not take: kept, and the error says why.
            let refused = remove(&|_: &[u8]| false).expect_err("not taken");
            assert!(
                refused
                    .to_string()
                    .contains("changed after undo checked it")
            );
            assert_eq!(read(&note), "old\n");
            // More bytes than may be read: kept.
            std::fs::write(&note, vec![b'x'; 65]).expect("written");
            assert!(remove(&|_: &[u8]| true).is_err());
            assert!(note.is_file());
            std::fs::write(&note, "old\n").expect("written");
            // A save that renames a new file over it in between.
            let saving = note.with_extension("saving");
            let save = {
                let (note, saving) = (note.clone(), saving.clone());
                move || {
                    std::fs::write(&saving, "new\n").expect("written beside");
                    let renamed = std::fs::rename(&saving, &note);
                    let written = std::fs::OpenOptions::new().append(true).open(&note);
                    #[cfg(windows)]
                    assert!(
                        renamed.is_err() && written.is_err(),
                        "the file is held: {renamed:?} {written:?}"
                    );
                    #[cfg(not(windows))]
                    let _ = (renamed.expect("renamed over"), written);
                }
            };
            BEFORE_REMOVING.with(|hook| *hook.borrow_mut() = Some(Box::new(save)));
            let removed = remove(&old);
            #[cfg(windows)]
            {
                removed.expect("the file that was read is removed");
                assert!(std::fs::symlink_metadata(&note).is_err());
                assert_eq!(read(&saving), "new\n", "the save stays beside");
            }
            #[cfg(not(windows))]
            {
                let refused = removed.expect_err("the name leads to another file now");
                assert!(
                    refused
                        .to_string()
                        .contains("changed after undo checked it")
                );
                assert_eq!(read(&note), "new\n", "the saved file is kept");
                // Bytes written into the file while it is read: kept too.
                std::fs::write(&note, "old\n").expect("written");
                let append = {
                    let note = note.clone();
                    move || {
                        use std::io::Write;
                        let mut file = std::fs::OpenOptions::new()
                            .append(true)
                            .open(&note)
                            .expect("opened");
                        file.write_all(b"more\n").expect("written into");
                    }
                };
                BEFORE_REMOVING.with(|hook| *hook.borrow_mut() = Some(Box::new(append)));
                assert!(remove(&old).is_err());
                assert_eq!(read(&note), "old\nmore\n");
            }
            // Nothing in the way: removed.
            std::fs::write(&note, "old\n").expect("written");
            remove(&old).expect("removed");
            assert!(std::fs::symlink_metadata(&note).is_err());
        }
    }

    /// A link under the file's own name is not read through or removed by [`remove_checked`].
    #[cfg(unix)]
    #[test]
    fn a_link_under_the_name_is_not_removed_as_a_checked_file() {
        let w = world("checked-link");
        let victim = w.outside.join("Sub/Deep/note.md");
        let link = w.library.join("Sub/Deep/linked.md");
        std::os::unix::fs::symlink(&victim, &link).expect("a link");
        let root = pin(&w.library);
        assert!(super::remove_checked(&root, &link, 64, &|_: &[u8]| true).is_err());
        assert!(super::read(&root, &link, 64).is_err());
        assert!(std::fs::symlink_metadata(&link).is_ok());
        assert_eq!(read(&victim), "old\n");
    }

    /// On Windows the folders on the way are held: while they are, none can be renamed away.
    #[cfg(windows)]
    #[test]
    fn the_folders_on_the_way_cannot_be_renamed_while_they_are_held() {
        let w = world("held");
        let root = pin(&w.library);
        let (steps, _) = steps(&root.path, &w.library.join("Sub/Deep/new.md")).unwrap();
        let held = Folder::open(&root.dir, &steps).expect("reached");
        drop(root);
        for folder in ["Sub", "Sub/Deep"] {
            let from = w.library.join(folder);
            assert!(
                std::fs::rename(&from, w.library.join("Renamed")).is_err(),
                "{folder}"
            );
        }
        assert!(std::fs::rename(&w.library, w.dir.join("renamed")).is_err());
        // Files in them are written all the same, and once let go the folders move again.
        held.create_new(std::ffi::OsStr::new("new.md"), b"x")
            .expect("made");
        drop(held);
        std::fs::rename(w.library.join("Sub"), w.library.join("Renamed")).expect("free again");
        assert_eq!(read(&w.library.join("Renamed/Deep/new.md")), "x");
    }
}
