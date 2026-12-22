# Signed run records (`mdshared-app`, `runs` and `moves`, ROADMAP I14)

A run's record is a file in `<library>/.runs`. Undo reads it and puts files back where it says
they were, so whoever can write that folder could, with a record made by hand, have undo create
a file of their choosing at any path (the full review's I14: a `.runs/*.json` in a shared or
unzipped library, and a file in the Startup folder once the owner presses Undo). Stricter
checks of a record against itself were tried and rejected, because a record says whatever its
writer wants and each round broke undo of genuine older runs. The owner decided: sign the
records.

No application changes a line. `Record::create`, `Record::close`, `load`, `list`, `prepare`,
`undo`, `moves::prepare` and `moves::undo` have the signatures they had, and a genuine run is
written, listed, finished and undone as before.

## The key

One key per user account: 32 bytes from the system's generator, made the first time a record is
signed or checked, kept outside every library (`runs/key.rs`).

| System | Where | Why |
|---|---|---|
| Windows | `%LOCALAPPDATA%\mdshared\runs.key`, the key protected by the Data Protection API (`CryptProtectData`, no prompt) | The folder's access list keeps other accounts out. The protection adds that a copy of the file (a backup, the disk read from another system) does not give the key away. The Credential Manager would do the same with more calls. `windows-sys` and its `Win32_Security_Cryptography` feature were already in the crate's manifest |
| macOS | `~/Library/Application Support/mdshared/runs.key`, mode 0600 in a folder of mode 0700, the key in hex | The Keychain is reached through Security.framework's dictionaries: a new dependency or a good deal of hand-written FFI, and it asks the owner for leave when a binary signed differently reads the item |
| Linux | `$XDG_CONFIG_HOME/mdshared/runs.key`, or `~/.config/mdshared/`, the same file and modes | The secret service may be absent or locked, and a key that is sometimes there would make undo sometimes refuse |

Random bytes come from `ProcessPrng` on Windows and from `/dev/urandom` elsewhere (a file read,
so no `libc` call). On every system the file is written under a name of the process's own (on
Unix with mode 0600 from the start) and then hard-linked to its name, which fails when the name
was taken meanwhile and never replaces a file; a mode that gives others anything is tightened
when the key is read.

**Whose folder.** On Unix the key's folder must be owned by the user the process acts as
(`geteuid`, the one new `unsafe` line there): a folder that is another user's is not used and
there is no key. A folder the group or everyone may write is set to 0700 before anything in
it is read. The key's file must be that user's too.

A key folder that is a symbolic link is used when the link is the user's own and leads to a
folder of the user's that nobody else may write: that is what GNU Stow and the other dotfile
managers make of `~/.config/mdshared`. A link to a folder others may write is refused and the
folder's mode is left alone (a link's target is not this program's to change); so is a link
to nothing or to a file, and a link another user made. With a link refused there is no key,
records are written unsigned, and `runs::key_status` says why. On Windows the folder
is under the account's own `%LOCALAPPDATA%` and the key is protected for the account besides.

**Two processes at once.** A key that is there is read with no lock. Making the key, and
setting a corrupt file aside, is done under a lock of the system's on a file beside it
(`runs.key.lock`; `File::try_lock`, which is `LockFileEx` on Windows and `flock` elsewhere),
and what the holder finds is read again under the lock. The system lets the lock go when its
holder closes the file or dies, so no dead process leaves a lock behind, nothing grows stale
and nothing is taken over: the first version kept the lock as a file that was made and
removed, guessed from its age whether its maker lived, and could have one process remove
another's fresh lock. The lock's file itself is empty and is never removed. A corrupt file is moved only while it still holds the
bytes that were found corrupt. So two applications started together agree on one key, and
neither sets aside the key the other has just made. A process that cannot get the lock within
two seconds has no key for now and changes nothing. Only a lock that is held is waited for;
any other refusal (the folder's access list, a folder under the lock's name) fails at once.
A failure to get the key is remembered for five seconds, and the key itself for the life of
the process, so a window that lists twenty runs while there is no key waits once, not twenty
times. A variable that holds a
relative path counts as not set, as in `settings::data_dir`.

**The cryptography is not ours.** HMAC-SHA-256 comes from the `hmac` and `sha2` crates, called in
one private module, `mac.rs`, which also compares signatures in constant time. (It was first
written by hand in `runs/seal.rs`; the signatures are the same, so records signed before the
change still check.)

**A lost or corrupt key.** A key file that is there and plainly holds no key is moved to
`runs.key.bad-<seconds>` and a new key is made. The records signed with the lost key are no
longer undone (they read as "does not carry a signature this account can check"); new runs are
signed with the new key. Nothing set aside is ever replaced or removed, so a key this program
was wrong about can be put back by hand.

"Plainly no key" is narrow on purpose. On Windows it is bytes that do not begin as a Data
Protection blob does (its version and provider identifier), or a blob the API calls bad data
(`ERROR_INVALID_DATA`, `NTE_BAD_DATA`), or one that holds something other than 32 bytes.
Every other failure of `CryptUnprotectData` says nothing about the bytes: the blob is another
account's (`runas /env` shares `%LOCALAPPDATA%`), or the account's master key is not to be had
just now (`NTE_BAD_KEY_STATE` after a password change). The file is then left exactly as it
is, there is no key for that session, and records are written unsigned. The same holds for a
file that cannot be read (the disk refuses, or a folder or a link has the key's name). On Unix
"plainly no key" is anything but 64 hex digits.

**A key the system keeps refusing.** Leaving the file alone is right for a fault that passes,
and wrong for one that does not: while there is no key every record is written unsigned, and
an unsigned move can never be undone, so an account whose key file came from another profile
(a copied `%LOCALAPPDATA%`, `NTE_BAD_KEY_STATE` for good) would lose undo of its moves
without a word. So the failures are counted, in a small file beside the key
(`runs.key.failures`: sessions, the time of the first, a digest of the key's file). When
three processes in a row have failed on the same key file, the first of them 24 hours ago
or more (a fault can last hours and still pass: a domain laptop away from its network, which a
shorter span would have cost its good key), the file is set aside as a corrupt one is (its own
name, never removed) and a new key is made. Reading the key, or a different key file, starts the count again; a count that
makes no sense is no count.

**Another account's key.** Two accounts that share one `%LOCALAPPDATA%` (`runas /env`) would
take the key from each other this way. So on Windows the owner of the key's file is asked
before a failure is counted. It is another account's only when it resolves
(`LookupAccountSidW`) to a user account that is not the user the process acts as and is not
among the token's groups (`CheckTokenMembership`, which covers the Administrators and the
SID history of a migrated account). Then nothing is counted and nothing is moved, there is no
key, and `key_status` says the key belongs to another account and to remove or rename
`runs.key` for a new one. That account writes unsigned records for as long as it uses the
folder. Every other owner is counted as an unreadable key always was, so that the key is set
aside after a day and the account does not stay unsigned for good: the system and
TrustedInstaller (the owners of files an elevated process or an installer wrote), a group such
as the Administrators, an identifier that no longer resolves (the user's own from before a
reinstall, restored with its ACLs). A question the system cannot answer (the owner cannot be
read, a domain controller is away) is a third state, "owner unknown", which is not "no": the
key may well be another account's, so nothing is counted and nothing is moved while it lasts,
and `key_status` says so. That covers the owner's identifier not being readable and the name lookup (`LookupAccountSidW`) failing for any reason but "no such account" (`ERROR_NONE_MAPPED`, which stays an answer: not a user). Whether an unreachable domain controller gives `ERROR_NONE_MAPPED` or another code was not tried. The owner is asked of the very handle that read the key
(`GetSecurityInfo`), not of its name, which may mean another file by then. A new key file is given
its maker as owner (`SetNamedSecurityInfoW`), because an elevated process's files are the
Administrators' otherwise. The other side: a key file restored with another user's owner kept
(a profile copied with its security) is never replaced, and has to be removed by hand.
Putting the user's identifier into the count instead was not enough: the second account's own
three sessions would still have set the first one's key aside.

**Telling the application.** `runs::key_status()` says whether records are being signed, and
when they are not, why, in a sentence: the folder is not known, the folder or the key is not
the user's own, the disk refuses, another process holds the lock, the system would not give
the key back (with the session count). A window can then say that undo protection is off
before a run is made that could not be undone later.

**No key at all** (no account folder, no random bytes, a disk that refuses, a key the system
cannot give back just now): nothing fails. Records are written without a signature. A run can
still be undone in the session that made it, and is a record without a signature to the next
session. A signed record read while there is no key cannot be checked, which is not the
record's doing: it is treated as unsigned for now, nothing is remembered against it or its
path, and it is a signed record again the next time it is read with the key there.

## The signature

HMAC-SHA-256 with the account's key over a fixed label and the record exactly as it is written:
the whole JSON text before its closing brace. That text is the program's own, deterministic
encoding of the record, and holds everything undo acts on: the version, the kind, the state,
every path and every digest, and the original text a rewrite puts back. The signature is the
file's last member:

```json
  "originals": [],
  "signature": "hmac-sha256-v1:<64 hex digits>"
}
```

`Record::to_json` is unchanged and holds no signature (mdedit measures a record with it). The
member is added when the file is written. A signed file is never longer than `RECORD_MAX`,
which is all a version from before signing reads: `rewrite_fits`, `start_parts` and the other
checks of whether a record fits leave room for the signature (101 bytes), and a record an
application sized to the limit by its own measure is written without a signature sooner than
too long (it is then an unsigned record to the next session). A reader from before signing
skips the member; when such a version writes the record again it writes it without one, and
the record is then unsigned.

Paths inside the library are written relative to it, as before, so a library that is renamed or
moved keeps its signatures, and so does one the application moves with "move the library",
which carries the records along.

**No library identifier in the signed text.** The review suggested binding a record to its
library, so that a signed record cannot be replayed in another library of the account. The
only identifier that someone who can write the runs folder cannot copy along with the record
is the library's path, and a record bound to the path stops being signed the moment the
library is renamed, moved, or reached by another spelling (a mapped drive, a junction): every
"Move them in" and every rewrite outside the library made before the rename would lose its
undo. An identifier kept in the library (a file beside the records) binds nothing, since it
is copied with the record. What a replay can do is bounded as the threat model below says,
so the binding was left out and this note says plainly that a signed record is valid in any
library of the account. It can be added later without touching older records: a member
`"library"` under the signature, and a record whose library is another one treated as
unsigned.

## What undo trusts

Undo is handed a `Record` in memory, not a file, and the application may hold one for a while
(the question, then the answer). So `runs/seal.rs` keeps, for the life of the process, the
fingerprints of the records it knows to be genuine: the ones it signed, and the ones `load` and
`list` read from a file whose signature it checked. A fingerprint is the SHA-256 of the
record's JSON with every path in full. `prepare`, `undo`, `moves::prepare` and `moves::undo`
look the record up before anything else:

- **Signed:** undo acts as it always did.
- **Refused:** the file had a signature that is not this key's over that text. Undo does
  nothing, creates and moves nothing, and does not write the record again. The refusal is
  `runs::RECORD_NOT_CHECKED`, in `UndoPlan::refusal`, `UndoReport::refusal` and
  `moves::Report::start_error`, where the applications already show a refusal.
- **Unsigned:** see below.

Any change to a record in memory makes it another record, of which nothing is known.

**A record is not signed by being written again.** `create` signs: a new record is the
application's own. `close` signs only when the file it replaces is a genuine record at that
moment. Written over a record with no signature, or with a bad one, the new text has none, so
finishing or undoing a hand-made record never turns it into a signed one. A path at which the
process has read a record that was not genuine is never signed again in that process, so a
genuine file swapped in between the read and the write does not help.

## Records from before signing

A genuine record written before this change has no signature, and neither has a hand-made one;
nothing tells them apart. The rule chosen keeps old undo working wherever it is provably safe:

> An unsigned record is undone only when every file undo would create or replace is inside the
> library folder, with every link on the way resolved, and each of those files is then written
> without crossing a link. Otherwise undo refuses the whole run and names the first such path.
> A move with no signature is not undone at all.

Why that is safe: the record lies in `<library>/.runs`, so whoever could plant it can write the
library folder already. Undo confined to that folder gives them nothing they did not have.
What undo would remove outside the library, in the folder a group's library file names, is
never removed for good for an unsigned record: it goes to the Recycle Bin or it stays (OH2,
below). A
path is inside when it is absolute, has no `..`, and lies below the library once the disk has
resolved both (the rule `runs` already used for what it removes), so a folder in the library
that is a symbolic link or a junction to somewhere else is outside.

**The library's own files count too.** Undo takes a run's lines out of library files, and may
put back the whole text a file had before the run (`added`). A library file lies directly in
the library folder, but its name can be a symbolic link to a file anywhere, and the
application's gate writes where the name leads. So for an unsigned record the group's library
file and every file in `added` are among the paths that must lead inside the library, at the
plan and again just before the gate is called. The gate is the application's and writes by
path, so the second check narrows the moment a link could be put under the name and does not
close it: that needs the applications' gates to open their files without following a link.

**The check and the write are not one moment.** Undo plans, then writes; a program running
beside it could put a junction or a symbolic link where one of the library's folders was in
between, and a write by path would follow it. So for an unsigned record the file is not
reached by its path (`runs/confined.rs`). The library folder is opened, then each folder below
it by name, never through a link, and the file is made or replaced in the folder reached:

- **Unix:** every step is `openat` with `O_NOFOLLOW` relative to the folder before, the file
  is created with `O_EXCL` or written beside itself and renamed over with `renameat`, all
  relative to the last folder. No path is looked up a second time, so nothing done to the
  names afterwards changes where the bytes go. These three calls are the `unsafe`
  (`runs/confined/unix.rs`).
- **Windows:** the same, with the calls Windows has for it. Every folder below the library is
  opened relative to the handle of the one before (`NtCreateFile` with a root directory), as
  itself and not as what it links to (`FILE_OPEN_REPARSE_POINT`), and checked not to be a
  link. The file is created relative to the last folder's handle, or written beside itself
  and renamed by its own handle (`NtSetInformationFile`). These calls are the `unsafe`
  (`runs/confined/windows.rs`); they need three more features of `windows-sys`, the crate
  already used, and no new crate.

A link under the file's own name is refused, never written through. A signed record is
written exactly as before (`files::replace`, a plain create).

**What counts as a link on Windows.** Not every reparse point is one. The files and folders
of a cloud drive that are not on the disk yet (OneDrive, and the other users of the cloud
files API), compressed and deduplicated files and projected folders carry a reparse tag and
are the file or folder itself; refusing them would refuse a library kept in OneDrive. A
folder or file is refused when its tag stands for another name, which Windows marks with one
bit (`IsReparseTagNameSurrogate`): `IO_REPARSE_TAG_MOUNT_POINT` (junctions, mounted volumes),
`IO_REPARSE_TAG_SYMLINK`, `IO_REPARSE_TAG_GLOBAL_REPARSE`, `IO_REPARSE_TAG_LX_SYMLINK`,
`IO_REPARSE_TAG_WCI_LINK` and `_1`, `IO_REPARSE_TAG_PROJFS_TOMBSTONE`, and any other maker's
tag with that bit. Three tags without the bit are refused too: `IO_REPARSE_TAG_DFS` and
`IO_REPARSE_TAG_DFSR` (a folder served from another server) and `IO_REPARSE_TAG_APPEXECLINK`.
Another maker's tag without the bit is taken as the file itself: what its filter driver does
cannot be known from here.

**What the first fix on Windows got wrong** (the second review's finding 1). It held each
folder open and then wrote by path, on the reasoning that a held folder cannot be replaced.
It shared writing, so another program could open an empty held folder and turn it into a
junction. Sharing reads only stops that as the reviewer's script did it (the open fails with
a sharing violation), but not altogether: an open that asks for `FILE_WRITE_ATTRIBUTES` alone
takes no part in sharing, and on Windows 11 it is enough to set the reparse point. A test
does exactly that to a held folder and succeeds. So holding was never the guarantee, and a
check of where the file landed afterwards (`GetFinalPathNameByHandleW`) would only have found
out once the file was outside. The fix is that nothing goes by path any more: with the folder
turned into a junction under it, the create by handle fails (the folder that was opened
refuses the name) and nothing appears where the junction leads. The folders are still held,
sharing reads only, as a second line.

Two things the tests turned up on the way. `SetFileInformationByHandle` takes a bare new name
as relative to the process's current directory, and moved the file there; the native call is
used instead, for which a bare name with no root directory means the file's own folder (the
documented form of `FILE_RENAME_INFORMATION` for a rename within a folder), and a test checks
that nothing lands in the current directory. Passing the held folder's handle as the root
directory was tried and fails with a sharing violation: the system opens that folder to write
to it, which the hold does not share. It would take holding the file's folder sharing writes. And while a folder is held sharing
reads only, other programs cannot rename or create files in it: for the milliseconds of one write they get a
sharing violation, in the library's folders that are on the way to the file.

**What undo removes goes the same way.** For an unsigned record the removals this crate makes
itself are made like its writes, by handle from the library folder down, and only inside the
library folder: the group's library file when the run made it, the folders the run made (only
while empty), and the notes and pictures when the application calls `undo`, which removes them
for good. A file or an empty folder in the folder the group's library file names, outside the
library, is kept, with the reason in `bin_failures` (or among the folders kept): that folder
is read from a library file, which whoever planted the record can write, and a removal there
would be for good (security review finding OH2). A link under the name is what goes,
never what it leads to. On Windows a removal by handle is the one the standard library makes
(`FileDispositionInfoEx` with POSIX semantics, ignoring the read-only attribute): a read-only
file goes, and so does the name of a file a preview or a virus scanner has open, at once, so
its folder can be removed after it. Where that is not known (`ERROR_INVALID_PARAMETER`,
`ERROR_NOT_SUPPORTED`, `ERROR_INVALID_FUNCTION`: an old Windows, some file systems, drivers such as
WinFsp or cloud filters) the old `FileDispositionInfo` is
used, which refuses a read-only file and keeps an open one's name until it is closed. An
application that calls `undo_with` with a bin of its own (the
Recycle Bin) has its bin take the notes and pictures by path, as before, inside the library, and
in the group's folder outside it only when the bin says what it takes can be taken back
(`Bin::recoverable`, review finding C10, in [runs-undo-confine-2.md](runs-undo-confine-2.md));
see the threat model. A bin that removes for good (`Bin::removes_for_good`, `true` for `Delete`)
is handed no file at all: undo asks its `may_remove` and removes each file itself, by the handle
it read the file through (C8), and for an unsigned record only inside the library. When the
system's bin cannot take a file (no bin on that drive, or the application built without the
feature `recycle` and so calling `undo`) the file stays: undo never falls back to removing it
for good. The crate cannot see what an application's bin does: `recoverable` is `false` unless
the bin says otherwise, so an application bin over the Recycle Bin must say so, and a recycler
that works by path can still be raced by a link (what it takes then goes to the bin, where it
can be taken back).

**Why a move is refused whole.** A move is undone by the application's own file mover
(`moves::Files`), which this crate hands paths: it makes the folders and renames the files
where those paths lead at that moment. The crate cannot hold those inside the library as it
holds its own writes, so a move with no signature is not undone (`runs::UNSIGNED_MOVE`). The
first version of this change undid such a move when its files went back inside the library;
the review's race (finding 2) applies to it, and it is gone.

What that means for each kind of run without a signature:

| Run | Undo |
|---|---|
| Split, Markdown, Write notes, File them, Copy them in | As before. These remove what the run made and take lines out of the library's own files, inside the reach undo already checks; they write nowhere else |
| Move them in | Refused when an original was outside the library, which is the usual case and is I14 itself. The copies stay in the library; the files can be moved back by hand |
| Rewrite, filing a note's parts | As before for files inside the library folder; refused when a file is outside it |
| Move (a group's notes, or the whole library) | Refused: the files go back by paths the application's own mover follows |

The other option, showing every unsigned record as "cannot be undone safely", was simpler and
would have taken undo from every run made before the update, most of which never write outside
the library. Refusing a whole run, and not putting back only the files that are inside, keeps
the record from being marked "undone" with half of it done.

Records are pruned past the newest twenty once they are ninety days old, so the unsigned ones
age out.

## What someone who can write the runs folder can and cannot do

- **Cannot** have undo create, replace or move a file outside the library folder: that takes a
  signature, and the key is not in the folder. Changing a signed record, moving a signature
  from another record, or signing with another key is refused whole.
- **Cannot** turn an unsigned or changed record into a signed one through Finish, Undo or any
  other write of the record.
- **Can** take the signature off, or plant a record without one. Undo then writes only inside
  the library folder, which they can write themselves, and a link put in the way while undo
  runs does not lead a write out of it. A move is then not undone at all.
- **Can** put a genuine signed record back: an older state of the same run, or the record of
  any run of the same account, from this library or from another one. The signature covers
  the record's text, and a path inside the library is written relative to it, so a signed
  record is as valid in another library of the account as in its own, and its relative paths
  then mean files of that library. Undo does what that genuine undo does, with every check
  against the disk it always made: it removes a file only while it holds the recorded bytes
  and nothing lists it, puts an original back only where nothing is and only with the
  recorded bytes, and replaces a file only while it holds what the run wrote. So the most a
  replay does is bring a file the account once had back to where it once was, or take away a
  copy whose bytes the record names. Nothing in it is chosen by whoever replays it.
- **Cannot** have undo remove a file or a folder outside the library folder for good (OH2).
  An unsigned record can still have undo take away a note or a picture in the folder a
  group's library file names, only while the file holds the exact bytes the record gives, has
  an extension a run writes, and no library file lists it, and then only into the system's
  Recycle Bin, through `undo_with` with a bin that says so (`Bin::recoverable`, C10), where the
  owner can take it back. With no bin (`undo`, a bin that removes for good or does not say it
  gives back, or a drive with no Recycle Bin) the file is kept and the report says why; the empty folders there are kept too. A genuine older run whose group lives
  outside the library is still undone this way. A signed record removes as before.
- **Only narrowed, for an unsigned record:** what goes through the application's own code.
  The application's gate rewrites library files by path, and the application's bin (the
  Recycle Bin, through `undo_with`) takes notes and pictures by path. Undo looks at each file
  just before it hands it over, and a file that leads outside by then is kept; but a link put
  in the way in the instant after that look is followed by the application's code. Closing
  that takes the applications' gates and bins opening their files without following links;
  it is not this crate's to do.
- **Not covered:** someone who can read the account's own folders (they can read the key).

A library used from two computers or two accounts: a run is undone fully on the computer and
account that made it. Elsewhere its signature cannot be checked and undo refuses, where before
this change it would have run.

## API added (`mdshared_app::runs`)

```rust
#[non_exhaustive]
pub enum Standing { Signed, Unsigned, Refused }
pub fn standing(record: &Record) -> Standing;
pub const RECORD_NOT_CHECKED: &str;
pub const UNSIGNED_MOVE: &str;

#[non_exhaustive]
pub enum KeyStatus { Signing, NotSigning(String) }
pub fn key_status() -> KeyStatus;
```

`key_status` reads the key, and makes it when the account has none, as the first record
written would. It may wait up to two seconds once for another process; a failure is kept for
five seconds. It is meant to be asked where a run is about to be made, not every frame.

`standing` reads no file: it says what this process knows of a record it loaded or made, so a
window can mark a run it will not undo before the owner asks. The error type of undo is a
sentence (`Option<String>`), so no enum gained a variant and no struct a field: `Record` is
built with a literal by mdedit and has all its fields public, which is why the signature is the
file's and not the record's.

## Files

- `crates/mdshared-app/src/runs/seal.rs`: the signature, the fingerprints, the rule for
  unsigned records.
- `crates/mdshared-app/src/mac.rs`: HMAC-SHA-256, from the `hmac` and `sha2` crates.
- `crates/mdshared-app/src/runs/key.rs`: the key's file on each system.
- `crates/mdshared-app/src/runs/key/windows.rs`: `ProcessPrng`, `CryptProtectData`,
  `CryptUnprotectData`; `crates/mdshared-app/src/runs/key/unix.rs`: `geteuid`. Both use
  `unsafe` and are listed in `.github/unsafe-allowed.txt`.
- `crates/mdshared-app/src/runs/confined.rs`, with `confined/unix.rs` (`openat`, `renameat`,
  `unlinkat`) and `confined/windows.rs` (`NtCreateFile`, `NtSetInformationFile`,
  `GetFileInformationByHandleEx`, `SetFileInformationByHandle`), both `unsafe` and listed: the
  writes of an unsigned record's undo.
- `runs.rs`: `create` and `close` sign, the reader reports what it read, `plan_of` asks first.
  `moves.rs`: `plan_undo` asks first.

## What was run and what was not

Windows 11, Rust 1.99.1, `cargo test --release -p mdshared-app`: 887 passed, 3 ignored (818
before this work), and the integration test. The 69 new tests, by module:

- `runs::tests::signed` (19): a new record is signed and reads back; genuine runs undone by
  a process that knows only the file; seven kinds of change to a signed record, a signature
  from another record and from another key, each refused; I14 as reported; unsigned rewrites
  inside and outside the library; a junction inside the library that leads out; a record
  written again is not signed; no key, and a signed record read without one; nonsense; the
  size limit; a folder swapped for a junction between undo's plan and its write, and between
  plan and removal; a library file that is a link out, at the plan and between plan and gate;
  an unsigned run's files and folders removed as before.
- `runs::confined::tests` (8) and `runs::confined::windows::tests` (8): a file made, replaced
  and removed inside and refused outside however spelled; a junction out of the library; a
  folder swapped for a junction after the path was checked, one and two levels down, for a
  create, a replace and a removal; held folders cannot be renamed; the second review's script
  as a test (`FSCTL_SET_REPARSE_POINT` on a held empty folder: refused as the script opened
  it, converted with `FILE_WRITE_ATTRIBUTES` alone, and the file made by handle still goes
  nowhere else); names that are more than one step; nothing lands in the current directory;
  the reparse tags one by one, and a folder with another maker's tag reached while a junction
  is refused; the removal by handle: a read-only file, a file another handle holds open, and
  the three codes that fall back to the old way.
- `runs::key::tests` (20 on Windows) and `runs::key::windows::tests` (6): first use, a lost
  key, corrupt files set aside under names of their own, a key the system cannot give back
  (left alone; set aside after three sessions over a day; the count starting again), the
  status, twelve threads started together, a held lock, a lock's file left behind whatever
  its time, a lock that cannot be opened refused at once, a failure remembered for five
  seconds on a clock moved by hand, the name never replaced, the folder's owner and mode and
  a linked folder as decisions, the Data Protection API round trip and its failure codes, and
  the owner of the key's file: an account's own file, a file of the installer's, one that is
  not there, a group and an unknown identifier.
- `mac::tests` (2): HMAC-SHA-256 against RFC 4231 cases 1, 2, 3, 4, 6 and 7; the comparison.
- `runs::seal::tests` (3): hex; splitting a signed text; nonsense and the four answers of a
  check.
- `moves::tests` (3): a signed move is undone and the same record without its signature is
  not; an unsigned library move is not; a signed move changed by hand is refused.

Two tests that existed before were touched: one moves test that asks for the plan of a record
edited in memory now saves it first (an unsigned move is not undone), and one parts test
passes the new argument of a private function. Every other earlier test passes unchanged.

Taken out, the checks are missed: without the three refusals in `plan_of` and `plan_undo`,
eleven of the first version's tests fail; with the writes of an unsigned record sent by path
again, the race tests fail. `runs::key`'s tests ran 200 times in a row with the lock as it
is now.

What the tests do not reach. Every test uses a fixed key in memory or a key folder in the
temporary folder, so **the real key file under `%LOCALAPPDATA%` was never made or read by a
run**, and the cached key of a real process is covered only by its parts. A real failure of
`CryptUnprotectData` for another account's blob was not produced: a test switch stands in for
it. Threads with their own opens of the lock's file stand in for processes. No cloud
placeholder was at hand: the cloud reparse tags are tested as numbers. A test that needs a
folder link fails when it gets none; the two that need a file link say SKIPPED where Windows
gives no leave for one, and ran in full on the machine used.

Checks, all passing: `cargo fmt --all --check`; clippy for the workspace with all targets;
clippy for `mdshared-app` with no default features; the two `mdshared-ui` feature sets;
`check-unsafe.sh` and `check-catalogue.sh`. Clippy for `mdshared-app` on
`x86_64-unknown-linux-gnu` and `x86_64-apple-darwin`, type-checked from Windows: **compiled,
not run**. That is all of the Unix code: the key file (modes, owner and link checks,
`geteuid`, the hard link, `flock`, `/dev/urandom`), `confined/unix.rs` (`openat`, `renameat`,
`unlinkat`) and the Unix-only tests. CI's Linux and macOS jobs are their first run. No
application was built against this branch, and nobody has seen the refusals in a window.
