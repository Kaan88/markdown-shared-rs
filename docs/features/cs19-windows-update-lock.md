# CS19 Windows self-update lock

One Windows installation owns one permanent `<main-exe>.lck` beside the executable. Install,
launch cleanup and companion recovery all use a nonblocking exclusive file lock on that name.
The file is opened without truncation or delete sharing. Windows releases the lock when the
holder closes its handle or exits, including after termination.

The updater checks the main executable's file identity under the lock, including after the
main payload has downloaded. A session from an earlier installation cannot replace the newer
files. It stages one payload at a time, using a newly created `.new` with exclusive access from
the first write through `sync_all`. The writer closes before the rename. The installation keeps
the lock through staging, swap, rollback and failure cleanup. Cleanup and install preparation
remove regular leftover `.new` files and refuse reparse points and directories. A target that
is missing keeps its `.old` as a backup. Companion recovery checks both the main file's identity
and whether the companion is still missing after downloading it.

## Adoption

Claude Switch, mdedit, mdview and Hub can adopt this when they move their toolkit pin. At launch,
pass the `Files` returned by `updater::installed_files(&app)` to `updater::Guarded::new(app, files)`
and retain the session for that process. It captures the main executable's identity before any
update check or download. Use that session for **all** writes by the updater in that process.
Other processes writing the same install directory need to adopt the same protocol for the
lock to coordinate them.

- Use `session.spawn_at_launch(due, fetch, post)` for background maintenance and the ordinary
  `Event::Checked`. For direct calls use `session.clean_up()` and `session.restore_engine(...)`.
  Maintenance skips a busy installation silently.
- Use `session.spawn_install(offer, fetch, post)` for the Update button. Route the callback's
  `Result<(), InstallError>` through the shell's event loop and call `Updates::finished_guarded`.
  For a blocking install use `session.install(&offer, fetch)`. Both record the installed version
  where the app's Windows uninstall entry exists. The window can still capture its restart path
  with `relaunch::target` using the `Files` it got at launch.
- Use `updater::install_and_restart_guarded(&app, fetch)` for `--install-update`.
- `InstallError::Busy` means another updater is active. `InstallerRequired` means the account
  could not open or create the lock with write access. `InstallationChanged` tells the user to
  reopen the app. The shared bar and CLI provide messages for each case.

The existing updater entry points continue to work for current callers. A guarded session on
Linux uses the existing AppImage updater and its lock protocol. On macOS it uses the bundle
updater and its lock, and also compares the bundle with the one it started from
([macos-guarded-identity](macos-guarded-identity.md)).

## Verification

All ten repository Cargo checks passed on Windows with Rust 1.99.1, along with the catalogue
and unsafe checks. The ten new tests cover contention and cleanup with real updater child
processes, exclusive stage writes, termination and lock reacquisition, a newer install
overtaking a download, rollback and backup preservation, and the guarded launch, UI and CLI
paths. Linux and macOS runtime tests and adoption in the four applications are outside this
worktree.
