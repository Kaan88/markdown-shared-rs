# Fable review, slice D

`Cascade::set_children_for` and `set_failed_for` accept a `ChildrenWanted` path and id;
they refuse an answer if the row at that path now has a different id. Ids must identify the
rows that can replace each other. The original path-only methods remain available. Refreshing
a failed lazy row before reopening it no longer starts a second request.

A property grid keeps a lead icon at the row's left edge when the label column is too narrow
for the lead, shrinking it to fit before the value. `TextMetrics::new` and `RowMetrics::new`
construct the public metric structs.
The updater recognises Cargo's custom profile `build` directory, and Unix library pinning uses
search-only opens for ancestors on Apple, FreeBSD and NetBSD.

## Run, and not run

On Windows, the original slice passed the release workspace tests and clippy, the selected
property-grid, submenu, updater and runs tests, UI all-features and host-only clippy and tests,
preview-server clippy, formatting, and the catalogue and unsafe scripts. The search-only test
was cross-compiled for macOS aarch64. Linux and macOS were not run here, and the appearance
has not been seen by a person. The preview-server test and app no-default-features clippy were
not run in that original pass because the shared build directory was busy.

For the follow-up on Windows, `cargo fmt --all --check`, `check-catalogue.sh`,
`check-unsafe.sh`, `cargo test --release -p mdshared-ui --lib propgrid` (106 passed, five
ignored), `cargo test --release -p mdshared-app runs` (225 passed), workspace release clippy and
UI release clippy with `recycle,media-session,notify,a11y,host,term` passed. The narrow-column
geometry test failed before the follow-up fix and passed after it. The expanded search-only test
was cross-compiled for Linux x86-64 and macOS arm64, and the Windows workspace release tests
passed. It has not run on Linux, Android, macOS or BSD here; it skips root because root can read
the folder.

Also passed on Windows in the follow-up: UI release tests with
`recycle,media-session,notify,a11y,host,term`, UI release clippy and tests with `host` alone,
preview-server release clippy and tests, and `mdshared-app` release clippy without default
features. The host example was not run because this change does not modify `host`.
