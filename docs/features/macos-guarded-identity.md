# A guarded macOS update keeps a bundle that replaced its own

Found while reviewing Claude Switch, which uses `updater::Guarded`. Until this change a guarded
session recorded the installation's identity only on Windows. On macOS `Guarded::install`
called the ordinary bundle installer, which takes the bundle's lock and stages and exchanges
without asking whether the bundle at the path is still the one the process started from. So if
the reader (or another account's copy, on a shared `/Applications`) put a newer `X.app` in place
while an older process was downloading, the older process then installed its download over the
newer bundle.

## What a session now captures on macOS

`Guarded::new`, when `files.app` is a bundle folder, records `bundle::Identity`:

- the device and inode of the bundle folder. The toolkit's own update exchanges the staged folder
  with the installed one (`renamex_np` with `RENAME_SWAP`, or two renames), and Finder's
  drag-replace puts a new folder at the path; both keep the path and change this inode;
- the device, inode, size and modification time of the main executable
  (`Contents/MacOS/<running executable's name>`). A copy over the folder's contents (`ditto` or
  `cp -R` into it) keeps the folder but writes the executable anew: a new inode, or the same
  inode with another size or time.

Editing another file in the bundle changes neither. Both paths are followed through links, as
the rest of the bundle installation follows them. A bundle without an executable of the running
one's name gives `InstallError::InstallationChanged` from `Guarded::new`, as an unreadable file
does on Windows.

## Where it is compared

`Guarded::install` on macOS:

1. takes the bundle's lock (`.<name>.app.update-lock`) and compares, before downloading, then
   lets the lock go for the download, as Windows does;
2. after the size and hash checks, the bundle installer takes the lock again and compares before
   anything is staged;
3. compares once more after staging, just before the exchange.

A lock held by another installation is `InstallError::Busy` (it used to come back as
`Failed("another copy of the app is installing an update")`). A different bundle is
`InstallError::InstallationChanged`, and nothing beside the bundle is left behind. Other failures
stay `Failed` with the text they had. Finder takes no lock, so a bundle replaced by hand in the
moment between the last comparison and the exchange is not seen.

A session also refuses a second installation after its own update succeeded: the bundle at the
path is then the one it put there. Windows behaves the same way. The reader reopens the app.

`updater::install_and_restart_guarded` now uses the guarded session on macOS too.

Unchanged: the ordinary `updater::install`, `clean_up` and `spawn_install` (no identity, the same
error texts); `Guarded::clean_up` and `restore_engine` on macOS (the bundle's ordinary cleanup,
under its lock); a macOS target that is not a bundle folder, which keeps the ordinary installer
unchecked; Linux, where the AppImage updater verifies the running image itself. The public API
is source-compatible: no signature, field or enum variant was added or changed.

## Verification

Run on Linux (x86_64, Rust 1.99.1): the ten repository Cargo checks, the catalogue and unsafe
scripts, and `mdshared-app`'s tests, including the new ones that run there:
`bundle::tests` (an untouched bundle keeps its identity when other files change; an exchanged,
a deleted-and-copied and an executable-rewritten bundle each read as another; a missing bundle
or executable has none) and the mapping of the bundle installer's refusals to `InstallError`.

Compiled, not run, for `aarch64-apple-darwin`: `cargo clippy --release -p mdshared-app
--all-targets --target aarch64-apple-darwin -- -D warnings`, also with `--features
exchange-required` and with `--no-default-features`. The macOS tests in
`bundle::macos::tests` (an update by the session, then a second one refused as changed; a
bundle dragged over and one whose contents were copied over left in place; a held lock is
`Busy` before any download; the installer refusing an identity other than the bundle's before
staging; a bundle without the running executable's name) run in CI's macOS job, not here.
Not run on a real Mac with an installed application, and not adopted by any application yet.

## After review (2026-12-09)

A Fable review found three gaps, now closed. The retired bundle an earlier update left beside the
app is removed with the other leftovers before staging, so nothing as slow as deleting a whole
bundle runs between the last identity check and the exchange. A session whose `files.app` was not
a folder at launch (a bare executable, or nothing readable there) records no identity, and
`install` now refuses with `InstallationChanged` if a bundle is at that path by then, instead of
installing over it unchecked. A bundle made unwritable after launch reports the blocker's text,
checked before the first lock, as `install` did before this change, not "the installation cannot
be locked". Not built or run on a Mac here; CI's macOS jobs build it.
