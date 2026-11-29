# What a document or a release build may reach (`updater`, `mdshared-md-render`, 2026-11-29, `fix/r3-app`, ROADMAP R3)

Four findings of the full review of 2026-11-27, which the owner decided to fix as behaviour
changes under one rule: a document or a release build does not reach outside its folder or the
user's machine, or honour a developer's hook, without saying so. Each is a change an
application can see; each section says what an application that relied on the old behaviour
does now. One commit each.

## Developer hooks in the environment (review minor 10)

**Before.** `updater::App::manifest_url` took the manifest from the environment variable named
by `App::manifest_env` in every build, and `mdshared-md-render`'s engine search took the
formula and diagram helper from `MDV_ENGINE` in every build. A variable left in the
environment, or set by another program that starts the application, chose what an installed
application downloads and runs, or which executable it hands a document's formulas to.

**After.** A debug build honours both as before. A release build honours them only after the
program says so in code:

- `mdshared_app::updater::allow_manifest_env()`: from then on `manifest_url` (and so `check`,
  `spawn_check`, `spawn_at_launch`) reads the variable. `updater::install_and_restart`, the
  `--install-update` entry point, calls it itself: the person typed that flag, and it is how the
  macOS runners try an installation against a trial manifest.
- `mdshared_md_render::allow_engine_env()`: from then on the engine search reads `MDV_ENGINE`
  again. `set_engine_path` still wins over it.

Both are process-wide, one-way, and additive; no signature changed. The alternative, debug
builds only with no opt-in, was rejected because two release uses are real: the macOS
installation trial (`tests/mac-update.sh` in mdedit sets `MDEDIT_UPDATE_MANIFEST` on a release
build run with `--install-update`), and mdedit's renderer build, which starts
`mdview --preview-server` with `MDV_ENGINE` set to the engine beside mdedit.

**Who is affected.**

- An application's normal update check in a release build ignores its `*_UPDATE_MANIFEST`
  variable and reads its own manifest. `--install-update` behaves as before. An application
  that wants a trial manifest in its window too calls `allow_manifest_env` behind a flag of its
  own. mdedit's `repair_manifest_url` reads the variable itself, so its Repair still honours it;
  that is mdedit's code to change if wanted.
- A release mdview started as `mdview --preview-server` by mdedit ignores the `MDV_ENGINE`
  mdedit sets, and looks for the engine beside mdview instead (none there: placeholders for
  formulas and diagrams), until mdview calls `allow_engine_env()` when it is started with
  `--preview-server`, or passes the path in code. mdedit's embedded preview calls
  `set_engine_path` and is not affected, except that a person's own `MDV_ENGINE` is no longer
  honoured there in a release build (it skips its own `set_engine_path` when the variable is
  set, so it then finds the engine by the sibling search, which is the same file).
- mdedit's CI preview test runs a release build with `MDV_ENGINE` set, and the toolkit's own
  `mdshared-md-render` integration tests did; their helper (`tests/common`) now hands the path
  over with `set_engine_path`.

**Tests.** `a_release_build_honours_the_named_manifest_only_once_it_is_allowed`,
`a_named_manifest_replaces_the_application_s_own_and_none_leaves_it` (`updater_tests.rs`),
`a_release_build_reads_mdv_engine_only_once_it_is_allowed` (`engine.rs`).

## One temporary per save (review minor 18)

**Before.** `settings::write_atomic` and `write_atomic_bytes` wrote every save of a file through
the one name `<name>.tmp`, created over whatever had that name. Two writers of one file (two
windows saving the session, two threads of the thumbnail cache storing one key) could write into
the same temporary at once and rename a mix of both into place.

**After.** Each save makes its own temporary, `<name>.<process id>.<number>.tmp` in the same
folder, with `File::create_new`: a name that is taken is left alone and the next number is
tried (up to 64), so no file is ever written over or removed. A failed write or rename removes
the temporary, as before. The last rename wins, whole. No signature changed.

**Who is affected.** Nothing that reads the saved files: the file at `<name>` is written as
before. Only the temporary's name changed. A crash or a power cut between a save's creation of
its temporary and its rename leaves `<name>.<pid>.<n>.tmp` behind where the old code left
`<name>.tmp`, which the next save then wrote over; nothing removes the new one. An application
that looked for, or cleaned up, `<name>.tmp` itself would no longer find it; none in the
toolkit does (the runs folder lists `.json` files, the thumbnail cache trims `.png` files).

**Tests.** `two_writers_of_one_file_never_publish_half_a_file` (two threads saving 256 KiB
files twenty times each while a third reads),
`a_file_with_the_temporary_s_name_is_left_alone`, and the existing save tests now check that the
folder holds only the file. Two runs tests made a save fail by putting a folder at
`<record>.tmp`, which no longer blocks anything; they now refuse the write with a test-only
guard, `settings::refused::writes_to(path)` (`#[cfg(test)]`, this crate only).

## Hand-over paths without loss (review minor 13)

**Before.** The single-instance hand-over (`single::forward`, `Request::encode`, so
`single::forward_request`, `deliver_request`, `sister::send` and `deliver`) wrote each path as
a UTF-8 line through `to_string_lossy()` or `display()`. A Linux or macOS name that is not UTF-8,
or a Windows name with an unpaired surrogate, arrived garbled: the receiver answered `ok` and
opened nothing. `forward` skipped a name with a line feed, but `Request::encode` wrote it, so the
rest of the name was read as more lines: another path, or an option such as `?line=`.

**After.** A path that is valid Unicode with no line feed is sent byte for byte as before (one
ending in a carriage return now ends its line with CRLF in `Request::encode` too, as `forward`
already did). Any other goes as `?raw=<percent-escaped bytes>`: the path's own bytes on Unix,
its UTF-16 units as WTF-8 on Windows, written and read by hand in `sister::raw` rather than
through `OsStr::as_encoded_bytes`, whose form is not promised. `Request::parse` reads `?raw=`
as a path. A receiver that reads it answers `ok raw` (`ok doc raw` with a document); the full
protocol, including how a mixed selection first asks with a `?raw` line alone, is in
[SISTER.md](../SISTER.md#paths-a-line-cannot-carry). No signature changed; nothing was added to
the public API.

**Who is affected.** Between two builds with this change, such a path now opens. A new sender
and an older running receiver: the receiver opens nothing for such a path (it did not open the
garbled one either), and the sender is told, where before it got `ok`: `forward` returns false
(the application then opens the paths itself, so a selection with one such path opens in a new
window), and `deliver_request` / `sister::deliver` return `Older` (`send` false). A selection
with ordinary paths beside such a path is not split: the older receiver gets none of it. An
older sender and a new receiver: nothing changes, since an older sender never writes `?raw`. A
`forward` of a path with a line feed now delivers it where it used to skip it (the test that
pinned the skip now pins the delivery). An application that builds or reads the message with
`Request::encode` and `Request::parse` itself gets the same: `?raw=` lines out, paths in.

**Tests.** `single/raw_tests.rs`: the encoding and that a Unicode path's message is unchanged
byte for byte; a name that is not Unicode reaching a new receiver unchanged, alone, in a mixed
selection, with options and in a 300-path selection sent in batches; a line feed that can no
longer add a path or an option; an older receiver (the old payload reader, which skips `?raw`)
that opens nothing, with `forward` false, `deliver_request` `Older` and the ordinary half not
sent. `sister/raw.rs`: escaping and WTF-8 against their inverses and malformed input. The names
are `cfg`'d: bytes `caf\xe9 \xff` on Unix, an unpaired U+D800 on Windows.
