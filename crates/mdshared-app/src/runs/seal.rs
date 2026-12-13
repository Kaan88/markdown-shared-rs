//! Whether a run's record is one this account wrote, and what undo may do with one that is not
//! known to be (ROADMAP I14).
//!
//! A record is a file in `<library>/.runs`, and whoever can write that folder can write a record.
//! Undo puts files back where a record says they were, so a record made by hand could have undo
//! write a file of its choosing anywhere. Checking a record against itself cannot stop that: it
//! says whatever its writer wants. So a record is signed.
//!
//! **The signature.** HMAC-SHA-256, with the account's key ([`super::key`], kept outside every
//! library), over the record exactly as it is written: the whole JSON text before its closing
//! brace, which holds the version, the state, every path and every digest. The signature is the
//! last member of the file, `"signature": "hmac-sha256-v1:<64 hex>"`. A reader that does not
//! know the member skips it. [`Record::to_json`] is as it was and holds no signature: it is
//! added when the file is written ([`Record::create`], [`Record::close`]).
//!
//! **What is trusted.** Undo is handed a [`Record`] in memory, not a file, so this module keeps
//! the fingerprints (SHA-256 of the record's own JSON) of the records it knows to be genuine in
//! this process: the ones it signed, and the ones it read from a file whose signature it checked.
//! [`standing`] looks a record up there:
//!
//! - [`Standing::Signed`]: undo acts as it always did.
//! - [`Standing::Refused`]: the file had a signature and it is not this key's over this text.
//!   Undo does nothing ([`RECORD_NOT_CHECKED`]). A signature that could not be checked because
//!   there was no key just then is not this: the record is unsigned until it is read again.
//! - [`Standing::Unsigned`]: no signature: a record from before signing, one an older version
//!   wrote again, or a [`Record`] the application built and never saved. Undo acts only when
//!   every file it would create or replace is inside the library folder, with every link on
//!   the way resolved, and then writes each one without crossing a link ([`super::confined`]),
//!   so a link put in the way after the check changes nothing. Whoever can write a record
//!   there can write those files already, so undo gives them nothing they did not have.
//!   Anything else is refused, with the path. A move with no signature is not undone at all
//!   ([`move_refusal`]).
//!
//! **Staying unsigned.** A record is signed when it is created, and when it is written again
//! over a file that is itself genuine. Written over anything else it stays unsigned, so finishing
//! or undoing a record made by hand never turns it into a signed one. A path at which this
//! process has read a record that was not genuine is never signed again in this process, so a
//! genuine file swapped in afterwards does not help either.
//!
//! With no key to be had the fingerprints still work: a run can be undone in the session that
//! made it, and its record, written without a signature, is unsigned to the next.
//!
//! Deliberately not here: the key's storage, and any check of what a record says against the
//! disk (that is undo's own, and stays as it was).

use super::key::{self, Key};
use super::{Kind, RECORD_MAX, Record, has_parent_dir, inside};
use crate::paths::same_path;
use crate::update::Sha256;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a signature adds to a record's file at most. A record is sized with this much left
/// over ([`super::rewrite_fits`], [`super::start_parts`]), so its signed file is never more than
/// [`RECORD_MAX`], which is all a version from before signing reads.
pub(super) const SIGNATURE: u64 = (HEAD.len() + 64 + FOOT.len()) as u64;

/// The signature's member, up to its 64 hex digits, and what follows them. A signed file ends
/// with exactly this, so the signed text is found without parsing.
const HEAD: &str = ",\n  \"signature\": \"hmac-sha256-v1:";
const FOOT: &str = "\"\n}\n";

/// Signed before the record's text, so the key signs nothing else that could be read as one.
const DOMAIN: &[u8] = b"mdshared runs record v1\n";

/// The most fingerprints and paths remembered. The oldest fingerprint is forgotten first, which
/// makes its record unsigned again until it is read again.
const SEEN_MAX: usize = 4096;

/// What undo says of a record whose signature is not this account's ([`Standing::Refused`]).
pub const RECORD_NOT_CHECKED: &str = "This run's record does not carry a signature this account \
    can check on this computer: the record was changed after it was written, or it was written \
    under another account or on another computer, or the signing key was lost. Undo acts only \
    on a record it can check, so nothing was changed.";

/// Whether a record is known to be one this account wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Standing {
    /// This process signed it, or read it from a file whose signature it checked.
    Signed,
    /// Nothing is known of it: its file had no signature, or it was never read from one. Undo
    /// acts on it only inside the library folder.
    Unsigned,
    /// Its file had a signature that is not this account's over that text. Undo refuses it.
    Refused,
}

/// Whether `record` is known to be one this account wrote, from what this process signed and
/// read ([`super::load`], [`super::list`], [`Record::create`], [`Record::close`]). It reads no
/// file. Any change to the record makes it another record: one that was `Signed` is `Unsigned`
/// after an edit in memory.
pub fn standing(record: &Record) -> Standing {
    let print = fingerprint(record);
    seen(|s| {
        if s.genuine.contains(&print) {
            Standing::Signed
        } else if s.refused.contains(&print) {
            Standing::Refused
        } else {
            Standing::Unsigned
        }
    })
}

/// Why undo does not act on `record` at all, when it does not: its signature is not ours, or it
/// has none and one of the files `writes` names (the ones undo would create or replace) is
/// outside the library folder.
fn refusal<'a>(
    record: &Record,
    library: &Path,
    writes: impl IntoIterator<Item = &'a Path>,
) -> Option<String> {
    match standing(record) {
        Standing::Signed => None,
        Standing::Refused => Some(RECORD_NOT_CHECKED.to_string()),
        Standing::Unsigned => writes
            .into_iter()
            .find(|path| !in_library(library, path))
            .map(unsigned_outside),
    }
}

/// [`refusal`] for every kind of run but a move ([`move_refusal`]), asked before anything else:
/// the originals a rewrite or a run of parts puts back, and what "Move them in" took away.
pub(super) fn refusal_of(record: &Record, library: &Path) -> Option<String> {
    let originals = record.originals.iter().map(|o| o.path.as_path());
    match record.kind {
        Kind::Rewrite | Kind::Parts => refusal(record, library, originals),
        Kind::Copies => refusal(
            record,
            library,
            record
                .removed
                .iter()
                .map(|r| r.path.as_path())
                .chain(originals),
        ),
        // These remove what the run made, inside the reach undo checks for itself, and take
        // lines out of the library's files ([`library_files_refusal`]).
        _ => refusal(record, library, None),
    }
}

/// [`refusal`] for the library files undo rewrites to take a run's lines out: the group's
/// file, and every file the record holds the text of from before the run (`added`), which
/// undo may put back whole. Asked once undo's own check of the record's reach has passed,
/// which says a library file lies directly in the library folder; this adds that its name is
/// not a link to a file somewhere else, since the application's gate writes where it leads.
pub(super) fn library_files_refusal(record: &Record, library: &Path) -> Option<String> {
    let files = std::iter::once(record.group.file.as_path())
        .chain(record.added.iter().map(|a| a.file.as_path()))
        .filter(|file| !file.as_os_str().is_empty());
    refusal(record, library, files)
}

/// Why ordinary move Undo cannot act on `record`: its signature is not ours, or it has none.
///
/// A move is undone by the application's own file mover ([`crate::moves::Files`]), which takes
/// paths: it makes folders and renames files where the paths lead when it is called, and this
/// crate cannot hold those inside the library folder as it holds its own writes
/// ([`super::confined`]). An unsigned v1 move needs separate explicit approval and a signed
/// checkpoint before the mover can act.
pub(crate) fn move_refusal(record: &Record) -> Option<String> {
    match standing(record) {
        Standing::Signed => None,
        Standing::Refused => Some(RECORD_NOT_CHECKED.to_string()),
        Standing::Unsigned => Some(UNSIGNED_MOVE.to_string()),
    }
}

/// What undo says of a move whose record has no signature.
pub const UNSIGNED_MOVE: &str = "This move's record is not signed: it was written before \
    records were signed, or by an older version. Undoing a move puts files and folders back \
    by their paths, which cannot be kept inside the library folder while it is done, so a move \
    with no signature needs separate review. A completed version 1 move can be reviewed for \
    approval. Nothing was moved.";

/// How undo writes the files of one record: as it always did for a signed record, and for one
/// with no signature only through [`super::confined`], which cannot be led out of the library
/// folder by a link put in the way after the plan was made.
pub(super) struct Writes<'a> {
    library: &'a Path,
    /// The library folder the writes are held inside; `None` for a signed record.
    confined_to: Option<&'a Path>,
    /// That folder, opened before the plan was made, or why it could not be (every write is
    /// then refused with that reason).
    root: Option<std::io::Result<super::confined::Root>>,
}

/// The library folder, opened for an unsigned record's writes before undo makes its plan, so
/// that the folder the plan looked at is the one written to (review finding A2). `None` for a
/// signed record, whose writes go by path as they always did.
pub(super) fn pin(
    record: &Record,
    library: &Path,
) -> Option<std::io::Result<super::confined::Root>> {
    (standing(record) != Standing::Signed).then(|| super::confined::Root::pin(library))
}

#[cfg(test)]
thread_local! {
    /// A test's moment between undo's plan and its first write.
    pub(super) static AFTER_PLAN: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

impl<'a> Writes<'a> {
    /// The way to write for `record`, asked once the plan is made and before the first write.
    /// `pinned` is what [`pin`] gave before the plan.
    pub(super) fn of(
        record: &Record,
        library: &'a Path,
        pinned: Option<std::io::Result<super::confined::Root>>,
    ) -> Writes<'a> {
        #[cfg(test)]
        if let Some(now) = AFTER_PLAN.with(|hook| hook.borrow_mut().take()) {
            now();
        }
        let confined_to = (standing(record) != Standing::Signed).then_some(library);
        let root = pinned.or_else(|| confined_to.map(super::confined::Root::pin));
        Writes {
            library,
            confined_to,
            root,
        }
    }

    /// The pinned library folder, or why nothing can be written.
    fn root(&self, path: &Path) -> std::io::Result<&super::confined::Root> {
        match &self.root {
            Some(Ok(root)) => Ok(root),
            Some(Err(e)) => Err(unpinned(e)),
            None => Err(super::confined::outside(path)),
        }
    }

    /// Whether the library file `file` may be handed to the application's gate to be rewritten
    /// now: always for a signed record, and for one with no signature only while the name
    /// still leads to a file inside the library folder. Asked again just before the gate is
    /// called, since the plan was made a while ago; the gate writes by path, so this narrows
    /// the moment a link could be put under the name and does not close it.
    pub(super) fn may_rewrite(&self, file: &Path) -> bool {
        self.confined_to
            .is_none_or(|library| in_library(library, file))
    }

    /// Removes the file `path`: [`std::fs::remove_file`] for a signed record, and for one with
    /// no signature only inside the library folder, reached without crossing a link. One in
    /// `home` (the folder the group's library file names) outside the library is kept (OH2).
    pub(super) fn remove_file(&self, path: &Path, home: Option<&Path>) -> std::io::Result<()> {
        match self.confined_to {
            None => std::fs::remove_file(path),
            Some(library) => match root_of(library, home, path) {
                Some(root) if root == library => {
                    super::confined::remove_file(self.root(path)?, path)
                }
                Some(_) => Err(unsigned_kept(path)),
                None => Err(super::confined::outside(path)),
            },
        }
    }

    /// [`Writes::remove_file`] for a library file undo removes only as it reads now: the file
    /// is opened once, `accept` judges at most `max` of its bytes, and that same file is
    /// removed ([`super::confined::remove_checked_at`]; for a record with no signature
    /// [`super::confined::remove_checked`], only inside the library folder). A file `accept`
    /// refuses, or one saved over in between, is kept, and the error says so.
    pub(super) fn remove_file_checked(
        &self,
        path: &Path,
        max: u64,
        accept: &dyn Fn(&[u8]) -> bool,
    ) -> std::io::Result<()> {
        match self.confined_to {
            None => super::confined::remove_checked_at(path, max, accept),
            Some(library) => match root_of(library, None, path) {
                Some(_) => super::confined::remove_checked(self.root(path)?, path, max, accept),
                None => Err(super::confined::outside(path)),
            },
        }
    }

    /// Removes the empty folder `path`: [`std::fs::remove_dir`] for a signed record, and for one
    /// with no signature only inside the library folder, reached without crossing a link. A
    /// folder in `home` outside the library is kept: an unsigned record removes nothing for good
    /// outside the library (OH2).
    pub(super) fn remove_dir(&self, path: &Path, home: Option<&Path>) -> std::io::Result<()> {
        match self.confined_to {
            None => std::fs::remove_dir(path),
            Some(library) => match root_of(library, home, path) {
                Some(root) if root == library => {
                    super::confined::remove_dir(self.root(path)?, path)
                }
                Some(_) => Err(unsigned_kept(path)),
                None => Err(super::confined::outside(path)),
            },
        }
    }

    /// Reads the exact record revision, through the pinned runs folder for unsigned runs.
    pub(super) fn record_text(&self, path: &Path) -> std::io::Result<String> {
        let bytes = if self.confined_to.is_none() {
            super::read_regular(path, RECORD_MAX, false)
        } else {
            let root = self.root(path)?;
            let folders = super::confined::folders_to(root, path)?;
            if !matches!(folders.as_slice(), [only] if is_runs_dir(only))
                || !super::has_extension(path, &["json"])
            {
                return Err(not_a_record(path));
            }
            super::confined::read(root, path, RECORD_MAX).ok()
        };
        bytes
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| not_a_record(path))
    }

    /// Replaces the revision the caller read or last saved while holding the run lock.
    pub(super) fn checkpoint(
        &self,
        record: &Record,
        path: &Path,
        library: &Path,
        expected: &str,
    ) -> std::io::Result<String> {
        let current = self.record_text(path)?;
        if current != expected {
            return Err(std::io::Error::other(
                "The run record changed before it could be saved.",
            ));
        }
        let body = record.to_json(library);
        if body.len() as u64 + SIGNATURE > RECORD_MAX {
            return Err(std::io::Error::new(
                std::io::ErrorKind::FileTooLarge,
                "The undo checkpoint exceeds the run record limit.",
            ));
        }
        let text = for_close_over(record, path, library, body, &current);
        if self.confined_to.is_none() {
            crate::settings::write_atomic(path, &text)?;
        } else {
            super::confined::replace(self.root(path)?, path, text.as_bytes())?;
        }
        Ok(text)
    }

    /// Makes `path` with `bytes` when nothing has its name: never over a file.
    pub(super) fn create_new(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        match self.confined_to {
            Some(_) => super::confined::create_new(self.root(path)?, path, bytes),
            None => std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .and_then(|mut file| {
                    file.write_all(bytes)?;
                    file.sync_all()
                }),
        }
    }

    /// Serializes toolkit writers in this library. After staging and syncing, checks the
    /// bytes under the same name the rename will replace. An external save can still land
    /// in the interval between that check and the rename.
    pub(super) fn restore(&self, path: &Path, bytes: &[u8], digest: &str) -> std::io::Result<()> {
        self.restore_checked(path, bytes, digest, || Ok(()))
    }

    pub(super) fn restore_checked(
        &self,
        path: &Path,
        bytes: &[u8],
        digest: &str,
        check: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let _lock = crate::library::LibraryLock::try_acquire(self.library)?;
        let target = crate::files::TargetLock::try_acquire(path)?;
        self.restore_guarded(path, bytes, digest, &target, check)
    }

    pub(super) fn restore_guarded(
        &self,
        path: &Path,
        bytes: &[u8],
        digest: &str,
        target: &crate::files::TargetLock,
        check: impl FnOnce() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let accept = |current: &[u8]| {
            target.check_current(path)?;
            if crate::update::sha256_hex(current).eq_ignore_ascii_case(digest) {
                check()
            } else {
                Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "the file changed before its restore",
                ))
            }
        };
        match self.confined_to {
            Some(_) => super::confined::replace_checked(
                self.root(path)?,
                path,
                bytes,
                super::DIGEST_MAX_BYTES,
                accept,
            ),
            None => crate::files::replace_guarded(
                path,
                bytes,
                target,
                |resolved| {
                    accept(&crate::files::read_bounded_with(
                        resolved,
                        super::DIGEST_MAX_BYTES as usize,
                        false,
                    )?)
                },
                |_| Ok(()),
            ),
        }
    }
}

/// The folder a removal starts from: the library folder, or the group's folder when the path
/// lies below that and not below the library.
fn root_of<'a>(library: &'a Path, home: Option<&'a Path>, path: &Path) -> Option<&'a Path> {
    let roots: Vec<&Path> = std::iter::once(library).chain(home).collect();
    super::confined::root_of(&roots, path)
}

/// How undo gets rid of a note or a picture it found to be the run's own, holding the bytes the
/// record names: worked out once per undo, before its plan, from the record's standing and what
/// the application's bin says of itself (review findings OH2, C8 and C10).
///
/// - A bin that removes for good ([`super::Bin::removes_for_good`], [`super::Delete`]) is not
///   handed the file: undo asks the bin's [`may_remove`] and then removes the file itself, by
///   the handle it reads it through, so what goes is the file whose bytes were checked
///   ([`super::confined::remove_checked`], C8). For a record with no signature only inside the
///   library folder, from the folder pinned before the plan; a file outside it is kept (OH2).
/// - A bin that says what it takes can be taken back ([`super::Bin::recoverable`]: the system's
///   Recycle Bin) is handed the file by path, as always, wherever the record's reach allows.
/// - Any other bin is handed the file by path for a signed record, as always; for one with no
///   signature only inside the library folder, and a file in the group's folder outside it is
///   kept: nothing says the bin would not remove it for good (C10).
///
/// A bin that is handed files by path is asked first, for each one, whether it would remove
/// that one for good ([`super::Bin::removes_for_good_at`]: a drive with no Recycle Bin): such a
/// file is removed by undo itself as for a bin that removes for good, by the handle it checked
/// it through and, for a record with no signature, only inside the library folder. Every other
/// file is read again just before it is handed over, and kept when it no longer holds the bytes
/// undo checked (review of mdedit #51, finding 9). The bin opens the file by its path after
/// that read, so a save in the instant between the two still goes to the bin, which keeps it
/// where it can be taken back from; no handle can be held across the bin's call, which must be
/// free to move the file.
///
/// [`may_remove`]: super::Bin::may_remove
pub(super) enum Disposal<'a> {
    /// Handed to the bin by path. `unsigned` is the library folder, pinned before the plan, for
    /// a record with no signature: where the bin would remove a file for good, undo removes it
    /// itself, only inside that folder. `None` for a signed record.
    Recycle { unsigned: Option<Pinned<'a>> },
    /// Handed to the bin by path inside the library folder; kept outside it.
    RecycleInside(Pinned<'a>),
    /// Removed by undo itself, through the handle it read the file by, from the folder the
    /// path leads to (a signed record).
    Remove,
    /// Removed by undo itself, through the handle it read the file by, only inside the library
    /// folder, from the folder pinned before the plan (a record with no signature).
    RemoveInside {
        library: &'a Path,
        /// The library folder, opened before undo's plan, or why it could not be.
        root: std::io::Result<super::confined::Root>,
        home: Option<PathBuf>,
    },
}

/// The library folder of a record with no signature, opened before undo's plan, and the folder
/// its group's library file names.
pub(super) struct Pinned<'a> {
    library: &'a Path,
    /// The library folder, opened before undo's plan, or why it could not be.
    root: std::io::Result<super::confined::Root>,
    /// The folder the group's library file names, when it names one: only to tell a file there
    /// (kept, with the reason) from one outside both.
    home: Option<PathBuf>,
}

/// What a test does at [`BEFORE_DISPOSAL`], given the file about to be disposed of.
#[cfg(test)]
pub(super) type DisposalHook = Box<dyn FnOnce(&Path)>;

#[cfg(test)]
thread_local! {
    /// A test's moment between undo's check of a note or a picture and its disposal.
    pub(super) static BEFORE_DISPOSAL: std::cell::RefCell<Option<DisposalHook>> =
        const { std::cell::RefCell::new(None) };
}

impl<'a> Disposal<'a> {
    /// The way undo of `record` disposes of what it removes, with the application's `bin`.
    /// Asked before the plan: for a record with no signature, the library folder is opened here.
    pub(super) fn of(record: &Record, library: &'a Path, bin: &dyn super::Bin) -> Disposal<'a> {
        let signed = standing(record) == Standing::Signed;
        let home = || super::declared_home(&record.group.file, library);
        let pinned = || Pinned {
            library,
            root: super::confined::Root::pin(library),
            home: home(),
        };
        match (bin.removes_for_good(), signed) {
            (true, true) => Disposal::Remove,
            (true, false) => Disposal::RemoveInside {
                library,
                root: super::confined::Root::pin(library),
                home: home(),
            },
            (false, true) => Disposal::Recycle { unsigned: None },
            (false, false) if bin.recoverable() => Disposal::Recycle {
                unsigned: Some(pinned()),
            },
            (false, false) => Disposal::RecycleInside(pinned()),
        }
    }

    /// Disposes of the file at `path`, which undo found holding the bytes whose SHA-256 is
    /// `sha256` a moment ago; `bin` is the application's. `Err` says why the file is where it
    /// was.
    pub(super) fn dispose(
        &mut self,
        bin: &mut dyn super::Bin,
        path: &Path,
        sha256: &str,
    ) -> Result<(), String> {
        self.dispose_checked(bin, path, sha256, &|| Ok(()))
    }

    pub(super) fn dispose_checked(
        &mut self,
        bin: &mut dyn super::Bin,
        path: &Path,
        sha256: &str,
        check: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        #[cfg(test)]
        if let Some(now) = BEFORE_DISPOSAL.with(|hook| hook.borrow_mut().take()) {
            now(path);
        }
        match self {
            Disposal::Recycle { unsigned } => recycle(bin, path, sha256, unsigned.as_ref(), check),
            Disposal::RecycleInside(pinned) => {
                match root_of(pinned.library, pinned.home.as_deref(), path) {
                    Some(root) if root == pinned.library => {
                        recycle(bin, path, sha256, Some(pinned), check)
                    }
                    Some(_) => Err(not_recoverable(path).to_string()),
                    None => Err(super::confined::outside(path).to_string()),
                }
            }
            Disposal::Remove => remove_at(bin, path, sha256, check),
            Disposal::RemoveInside {
                library,
                root,
                home,
            } => remove_inside(bin, library, root, home.as_deref(), path, sha256, check),
        }
    }
}

/// Hands the file at `path` to a bin that takes files by path, or, where the bin would remove
/// that one for good, removes it as a bin that removes for good has it removed: by path for a
/// signed record (`unsigned` is `None`), only inside the pinned library folder otherwise.
/// Just before the bin is handed the file, it is read again and kept when it no longer holds
/// the bytes `sha256` names (finding 9).
fn recycle(
    bin: &mut dyn super::Bin,
    path: &Path,
    sha256: &str,
    unsigned: Option<&Pinned>,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    if bin.removes_for_good_at(path) {
        return match unsigned {
            None => remove_at(bin, path, sha256, check),
            Some(pinned) => remove_inside(
                bin,
                pinned.library,
                &pinned.root,
                pinned.home.as_deref(),
                path,
                sha256,
                check,
            ),
        };
    }
    if !super::digest_of(path).is_some_and(|d| d.eq_ignore_ascii_case(sha256)) {
        return Err(changed_before_bin(path).to_string());
    }
    check()?;
    bin.recycle(path)
}

/// Removes the file at `path` itself, for a signed record: the bin's [`may_remove`] asked, then
/// read and removed through one handle, only while it holds the bytes `sha256` names (C8).
///
/// [`may_remove`]: super::Bin::may_remove
fn remove_at(
    bin: &mut dyn super::Bin,
    path: &Path,
    sha256: &str,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    let accept = |bytes: &[u8]| crate::update::sha256_hex(bytes).eq_ignore_ascii_case(sha256);
    bin.may_remove(path)?;
    check()?;
    super::confined::remove_checked_at(path, super::DIGEST_MAX_BYTES, &accept)
        .map_err(|e| e.to_string())
}

/// [`remove_at`] for a record with no signature: only inside `library`, from the folder pinned
/// before the plan (`root`); a file in `home` outside the library is kept (OH2).
fn remove_inside(
    bin: &mut dyn super::Bin,
    library: &Path,
    root: &std::io::Result<super::confined::Root>,
    home: Option<&Path>,
    path: &Path,
    sha256: &str,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    let accept = |bytes: &[u8]| crate::update::sha256_hex(bytes).eq_ignore_ascii_case(sha256);
    match root_of(library, home, path) {
        Some(inside) if inside == library => {
            bin.may_remove(path)?;
            check()?;
            let removed = match root {
                Ok(pinned) => {
                    super::confined::remove_checked(pinned, path, super::DIGEST_MAX_BYTES, &accept)
                }
                Err(e) => Err(unpinned(e)),
            };
            removed.map_err(|e| e.to_string())
        }
        Some(_) => Err(unsigned_kept(path).to_string()),
        None => Err(super::confined::outside(path).to_string()),
    }
}

/// Why undo did not hand a file to the bin: it no longer held the bytes undo checked a moment
/// before (finding 9).
fn changed_before_bin(path: &Path) -> std::io::Error {
    std::io::Error::other(format!(
        "{} changed after undo checked it (a program wrote to it just then), so it was kept",
        path.display()
    ))
}

/// Why undo keeps a file or folder of a record with no signature that lies outside the library
/// folder: it would be removed for good, and nothing proves the run made it (OH2).
fn unsigned_kept(path: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!(
            "This run's record is not signed, and {} is outside the library folder: undo would \
             remove it for good, so it was kept. It goes to the Recycle Bin when one is \
             available.",
            path.display()
        ),
    )
}

/// Why undo keeps a file of a record with no signature that lies outside the library folder when
/// the application's bin does not say that what it takes can be taken back (C10).
fn not_recoverable(path: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!(
            "This run's record is not signed, and {} is outside the library folder: the \
             application's bin does not say that what it takes can be taken back, so it was \
             kept.",
            path.display()
        ),
    )
}

/// Why undo does not write a record again over `path`: it is not a run's record directly in
/// the library's runs folder, reached from the library folder pinned before the plan (C7).
fn not_a_record(path: &Path) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::PermissionDenied,
        format!(
            "{} is not a run's record in the library's runs folder now, so it was not written \
             over",
            path.display()
        ),
    )
}

/// Whether `name` is the runs folder's.
fn is_runs_dir(name: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    return name
        .to_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(super::RUNS_DIR));
    #[cfg(not(windows))]
    return name == super::RUNS_DIR;
}

/// Why nothing is written when the library folder could not be opened before the plan.
fn unpinned(e: &std::io::Error) -> std::io::Error {
    std::io::Error::new(
        e.kind(),
        format!("the library folder could not be opened: {e}; nothing was written"),
    )
}

/// What undo says of an unsigned record that would write `path`.
fn unsigned_outside(path: &Path) -> String {
    format!(
        "This run's record is not signed: it was written before records were signed, or by an \
         older version. Undoing it would write {}, which is outside the library folder, and an \
         unsigned record is undone only inside the library folder. Nothing was changed.",
        path.display()
    )
}

/// Whether `path` is a file inside the library folder, wherever its links lead: absolute, with
/// no `..`, and below the folder once the disk has resolved both.
fn in_library(library: &Path, path: &Path) -> bool {
    library.is_absolute()
        && path.is_absolute()
        && !has_parent_dir(path)
        && inside(library, Path::new(""), path)
}

// ---- what this process has seen --------------------------------------------------------------

#[derive(Default)]
struct Seen {
    genuine: VecDeque<[u8; 32]>,
    refused: VecDeque<[u8; 32]>,
    /// Where a record that was not genuine was read: never signed again in this process.
    not_genuine_at: VecDeque<PathBuf>,
    /// More such paths than are remembered: nothing is signed over an existing file any more.
    overflowed: bool,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    genuine: VecDeque::new(),
    refused: VecDeque::new(),
    not_genuine_at: VecDeque::new(),
    overflowed: false,
});

fn seen<R>(with: impl FnOnce(&mut Seen) -> R) -> R {
    with(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

fn remember(list: &mut VecDeque<[u8; 32]>, print: [u8; 32]) {
    if list.contains(&print) {
        return;
    }
    if list.len() >= SEEN_MAX {
        list.pop_front();
    }
    list.push_back(print);
}

impl Seen {
    fn not_genuine(&mut self, path: &Path) {
        if self.not_genuine_at.iter().any(|p| same_path(p, path)) {
            return;
        }
        if self.not_genuine_at.len() >= SEEN_MAX {
            self.overflowed = true;
            return;
        }
        self.not_genuine_at.push_back(path.to_path_buf());
    }
}

/// A record's fingerprint: the digest of its JSON with every path written in full, so it does
/// not depend on how the library folder was spelled when it was read.
fn fingerprint(record: &Record) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(record.to_json(Path::new("")).as_bytes());
    h.finish()
}

// ---- writing and reading a record's file -----------------------------------------------------

/// The text [`Record::create`] writes for `record`, whose JSON is `text`: signed when there is a
/// key. A new record is the application's own, so it is genuine from here on.
pub(super) fn for_new(record: &Record, library: &Path, text: String) -> String {
    sign(record, library, text)
}

/// Only the exact canonical serialization of the expected record qualifies here.
/// Parsing a record would lose unknown or incomplete rows and could hide an edit.
pub(super) fn matches_written(current: &str, expected: &str) -> bool {
    current == expected
        || key::key()
            .and_then(|key| with_signature(expected, &key))
            .is_some_and(|signed| signed == current)
}

/// The text [`Record::close`] writes over the file at `path`: signed only when that file is a
/// genuine record now and this process never read one there that was not.
pub(super) fn for_close(record: &Record, path: &Path, library: &Path, text: String) -> String {
    let current = super::read_regular(path, RECORD_MAX, false)
        .and_then(|bytes| String::from_utf8(bytes).ok());
    match current {
        Some(current) => for_close_over(record, path, library, text, &current),
        None => text,
    }
}

/// [`for_close`], with `current` the text of the file the record is about to be written over,
/// read by the caller from wherever it writes.
fn for_close_over(
    record: &Record,
    path: &Path,
    library: &Path,
    text: String,
    current: &str,
) -> String {
    if continues(path, current, library) {
        sign(record, library, text)
    } else {
        text
    }
}

fn sign(record: &Record, library: &Path, text: String) -> String {
    let key = key::key();
    let mut prints = vec![fingerprint(record)];
    // With no key the file says nothing of itself, so what it will read back as is remembered
    // too: it need not be the record to the letter (a path that is not Unicode, for one).
    if key.is_none()
        && let Some(read_back) = Record::from_json(&text, library)
    {
        prints.push(fingerprint(&read_back));
    }
    seen(|s| {
        for print in prints {
            remember(&mut s.genuine, print);
        }
    });
    // A record the application sized by itself may leave no room for a signature: it is
    // written without one sooner than as a file no version before signing could read.
    key.and_then(|key| with_signature(&text, &key))
        .filter(|signed| signed.len() as u64 <= RECORD_MAX)
        .unwrap_or(text)
}

pub(super) fn move_checkpoint(text: String) -> std::io::Result<String> {
    key::key()
        .and_then(|key| with_signature(&text, &key))
        .filter(|signed| signed.len() as u64 <= super::MOVE_RECORD_MAX)
        .ok_or_else(|| std::io::Error::other("A signed move checkpoint could not be written."))
}

pub(super) fn verified_move_checkpoint(text: &str) -> bool {
    checked(text) == Checked::Ours
}

/// Whether `text`, the file at `path` now, is a genuine record, and none that was not was read
/// there.
fn continues(path: &Path, text: &str, library: &Path) -> bool {
    if seen(|s| s.overflowed || s.not_genuine_at.iter().any(|p| same_path(p, path))) {
        return false;
    }
    if checked(text) == Checked::Ours {
        return true;
    }
    Record::from_json(text, library).is_some_and(|on_disk| standing(&on_disk) == Standing::Signed)
}

/// What [`super::load`] and [`super::list`] tell this module of each record they read: `text`
/// is the file at `path`, and `record` what it parsed as.
pub(super) fn after_read(path: &Path, text: &str, record: &Record) {
    let print = fingerprint(record);
    let checked = checked(text);
    seen(|s| match checked {
        Checked::Ours => remember(&mut s.genuine, print),
        _ if s.genuine.contains(&print) => {}
        Checked::NotOurs => {
            remember(&mut s.refused, print);
            s.not_genuine(path);
        }
        // The last file read says what the record is: one seen with a bad signature and now
        // with none is unsigned, which is what taking the signature off gets anyone.
        Checked::Unsigned => {
            s.refused.retain(|p| p != &print);
            s.not_genuine(path);
        }
        // Nothing was learned, so nothing is held against the record or its path: it is
        // unsigned for now, and signed again the next time it is read with the key there.
        Checked::CannotTell => {}
    });
}

/// What a file's signature turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Checked {
    /// This account's key, over this text.
    Ours,
    /// A signature that is not this account's key over this text.
    NotOurs,
    /// The file has no signature.
    Unsigned,
    /// It has one, and there is no key to check it with just now. That is not the record's
    /// doing: the key may be back in a moment (`key.rs` says when it is not to be had).
    CannotTell,
}

fn checked(text: &str) -> Checked {
    let Some((body, signature)) = split(text) else {
        return Checked::Unsigned;
    };
    match key::key() {
        Some(key) if same_bytes(&mac(&key, body), &signature) => Checked::Ours,
        Some(_) => Checked::NotOurs,
        None => Checked::CannotTell,
    }
}

/// A signed file's text before the signature, and the signature; `None` when the file does not
/// end with one, written as this module writes it.
fn split(text: &str) -> Option<(&str, [u8; 32])> {
    let rest = text.strip_suffix(FOOT)?;
    let at = rest.len().checked_sub(64)?;
    let body = rest.get(..at)?.strip_suffix(HEAD)?;
    Some((body, unhex(rest.get(at..)?)?))
}

/// `text`, a JSON object, with the signature as its last member; `None` when it does not end
/// with a closing brace.
fn with_signature(text: &str, key: &Key) -> Option<String> {
    let body = text.trim_end().strip_suffix('}')?.trim_end();
    Some(format!("{body}{HEAD}{}{FOOT}", hex(&mac(key, body))))
}

fn mac(key: &Key, body: &str) -> [u8; 32] {
    hmac_sha256(key, &[DOMAIN, body.as_bytes()])
}

/// HMAC-SHA-256 (RFC 2104) of the `parts` one after the other, on the SHA-256 the crate has.
pub(super) fn hmac_sha256(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut block = [0u8; 64];
    if key.len() > block.len() {
        let mut h = Sha256::new();
        h.update(key);
        block[..32].copy_from_slice(&h.finish());
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(&block.map(|b| b ^ 0x36));
    for part in parts {
        inner.update(part);
    }
    let mut outer = Sha256::new();
    outer.update(&block.map(|b| b ^ 0x5c));
    outer.update(&inner.finish());
    outer.finish()
}

/// Whether two signatures are the same, in a time that does not depend on where they differ.
fn same_bytes(a: &[u8; 32], b: &[u8; 32]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub(super) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// 64 lower-case hex digits as 32 bytes; `None` for anything else.
pub(super) fn unhex(text: &str) -> Option<[u8; 32]> {
    let digits = text.as_bytes();
    if digits.len() != 64 {
        return None;
    }
    let value = |d: u8| match d {
        b'0'..=b'9' => Some(d - b'0'),
        b'a'..=b'f' => Some(d - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (o, [high, low]) in out.iter_mut().zip(digits.as_chunks::<2>().0) {
        *o = value(*high)? << 4 | value(*low)?;
    }
    Some(out)
}

/// For a test that plays a process started later: what this one knows of `record` is forgotten.
#[cfg(test)]
pub(crate) fn forget(record: &Record) {
    let print = fingerprint(record);
    seen(|s| {
        s.genuine.retain(|p| p != &print);
        s.refused.retain(|p| p != &print);
    });
}

/// For a test that plays a record from before signing: a signed file's text with the signature
/// taken off, as [`Record::to_json`] wrote it.
#[cfg(test)]
pub(crate) fn without_signature(text: &str) -> String {
    match split(text) {
        Some((body, _)) => format!(
            "{body}
}}
"
        ),
        None => text.to_string(),
    }
}

/// For a test that forges: `text` signed with `key`, as a record's file holds it.
#[cfg(test)]
pub(crate) fn signed_with(text: &str, key: &Key) -> String {
    with_signature(text, key).expect("an object")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex_text: &str) -> Vec<u8> {
        (0..hex_text.len() / 2)
            .map(|i| u8::from_str_radix(&hex_text[2 * i..2 * i + 2], 16).expect("hex"))
            .collect()
    }

    /// RFC 4231, test cases 1, 2, 3, 4, 6 and 7: a short key, a key shorter than the digest, a
    /// key of the block's length and more, and data over one block.
    #[test]
    fn hmac_sha256_gives_the_rfc_4231_vectors() {
        let cases: [(Vec<u8>, Vec<u8>, &str); 6] = [
            (
                vec![0x0b; 20],
                b"Hi There".to_vec(),
                "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7",
            ),
            (
                b"Jefe".to_vec(),
                b"what do ya want for nothing?".to_vec(),
                "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
            ),
            (
                vec![0xaa; 20],
                vec![0xdd; 50],
                "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe",
            ),
            (
                bytes("0102030405060708090a0b0c0d0e0f10111213141516171819"),
                vec![0xcd; 50],
                "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b",
            ),
            (
                vec![0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First".to_vec(),
                "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54",
            ),
            (
                vec![0xaa; 131],
                b"This is a test using a larger than block-size key and a larger than \
                  block-size data. The key needs to be hashed before being used by the HMAC \
                  algorithm."
                    .to_vec(),
                "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2",
            ),
        ];
        for (key, data, expected) in &cases {
            assert_eq!(hex(&hmac_sha256(key, &[data])), *expected);
            // The parts are one message, wherever it is cut.
            let (a, b) = data.split_at(data.len() / 3);
            assert_eq!(hex(&hmac_sha256(key, &[a, &[], b])), *expected);
        }
        // A key of exactly one block is used as it is, and one byte more is hashed first.
        assert_ne!(
            hmac_sha256(&[1; 64], &[b"x"]),
            hmac_sha256(&[1; 65], &[b"x"])
        );
        assert_eq!(hmac_sha256(&[], &[]), hmac_sha256(&[0; 64], &[&[]]));
    }

    #[test]
    fn hex_reads_back_and_takes_nothing_but_64_lower_case_digits() {
        let all: Vec<u8> = (0..32).map(|i| i * 8 + 3).collect();
        assert_eq!(unhex(&hex(&all)).map(|b| b.to_vec()), Some(all));
        assert_eq!(unhex(""), None);
        assert_eq!(unhex(&"a".repeat(63)), None);
        assert_eq!(unhex(&"a".repeat(65)), None);
        assert_eq!(unhex(&"A".repeat(64)), None);
        assert_eq!(unhex(&"g".repeat(64)), None);
        assert_eq!(unhex(&"é".repeat(32)), None);
    }

    #[test]
    fn a_signed_text_splits_into_what_was_signed_and_is_still_the_same_json() {
        let key = [9u8; 32];
        let text = "{\n  \"version\": 1,\n  \"originals\": []\n}\n";
        let signed = with_signature(text, &key).expect("signed");
        assert!(signed.starts_with("{\n  \"version\": 1,\n  \"originals\": [],\n  \"signature\""));
        assert!(signed.len() as u64 <= text.len() as u64 + SIGNATURE);
        assert_eq!(signed.len() as u64, text.len() as u64 + SIGNATURE - 3);
        let (body, signature) = split(&signed).expect("a signature");
        assert_eq!(body, "{\n  \"version\": 1,\n  \"originals\": []");
        assert_eq!(signature, mac(&key, body));
        assert_ne!(signature, mac(&[8u8; 32], body));
        let json = super::super::parse_json(&signed).expect("JSON");
        assert_eq!(
            json.get("version").and_then(super::super::Json::uint),
            Some(1)
        );
        // However the object ended, the signed text is the same.
        for end in ["}", "}\n", "\n}\n\n", " } \r\n"] {
            let other = format!("{{\n  \"version\": 1,\n  \"originals\": []{end}");
            assert_eq!(with_signature(&other, &key).as_deref(), Some(&signed[..]));
        }
    }

    #[test]
    fn nonsense_has_no_signature_and_is_not_signed() {
        let key = [9u8; 32];
        for text in [
            "",
            "}",
            "\n",
            "[]",
            "nothing",
            "{\"a\": 1} trailing",
            "\u{FEFF}",
        ] {
            assert!(split(text).is_none(), "{text:?}");
        }
        assert_eq!(with_signature("", &key), None);
        assert_eq!(with_signature("[1, 2]", &key), None);
        // A signature that is cut, in capitals, or not at the very end is none.
        let signed = with_signature("{\n  \"a\": 1\n}\n", &key).expect("signed");
        assert!(split(&signed).is_some());
        assert!(split(&signed[..signed.len() - 1]).is_none());
        assert!(split(&signed.to_uppercase()).is_none());
        assert!(split(&format!("{signed} ")).is_none());
        assert!(split(&signed.replace('\n', "\r\n")).is_none());
        assert!(split(HEAD).is_none());
        assert!(split(&format!("{HEAD}{FOOT}")).is_none());
        assert!(split(&format!("{HEAD}{}{FOOT}", "é".repeat(32))).is_none());
        assert_eq!(checked("{}"), Checked::Unsigned);
        assert_eq!(checked(""), Checked::Unsigned);
        // Signed, and checked with the key, with another key, and with none.
        assert_eq!(checked(&signed), Checked::NotOurs);
        key::FORCED.with(|f| f.set(Some(Some(key))));
        assert_eq!(checked(&signed), Checked::Ours);
        assert_eq!(
            checked(&signed.replace("\"a\": 1", "\"a\": 2")),
            Checked::NotOurs
        );
        key::FORCED.with(|f| f.set(Some(None)));
        assert_eq!(checked(&signed), Checked::CannotTell);
        assert_eq!(checked("{}"), Checked::Unsigned);
    }

    #[test]
    fn the_same_bytes_are_the_same_and_one_bit_is_not() {
        let a = [0x5a; 32];
        assert!(same_bytes(&a, &a));
        for i in 0..32 {
            let mut b = a;
            b[i] ^= 1;
            assert!(!same_bytes(&a, &b));
        }
    }
}
