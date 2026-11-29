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
