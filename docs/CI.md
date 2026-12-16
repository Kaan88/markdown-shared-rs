# CI (GitHub Actions)

Three workflows live in `.github/workflows/`: `ci`, `changes-entry` and `audit` (the last section).

`.github/workflows/ci.yml` runs on a push to `main`, on every pull
request and by hand (`workflow_dispatch`). Runs of the same workflow and pull request share a
concurrency group: a newer run cancels the older one. Other runs have a group of their own, so
pushes to `main` neither cancel an active run nor replace a pending one. Permissions:
`contents: read`; no secrets.

CI uses the release output paths with LTO off and 16 codegen units. These settings match
`cargo test --profile ci` locally. Ordinary release builds keep their original settings.
Linux also runs the vendored resvg pixel comparison against the original blur implementation.

The workspace jobs are `linux` (ubuntu-latest), `windows` (windows-latest, MSVC) and `macos`.
The Mac matrix skips pull requests, runs `macos-15` (Apple Silicon) and adds `macos-15-intel` (x86_64) only on
pushes to `main`. Each runner starts with:

1. `cargo fmt --all --check`
2. `cargo clippy --release --workspace --all-targets -- -D warnings`
3. `cargo test --release --workspace` (`--no-fail-fast` on Windows and macOS)

The workspace test runs include the Linux AppImage exchange and macOS bundle swap tests on
their respective runners. The macOS job also runs the bundle tests with `exchange-required`.

Then one all-targets Clippy check and one test run in release for the UI's combined `recycle`,
`media-session`, `notify`, `a11y`, `host` and `term` features. These can share a build: none of the
added features hides code that the merged checks need to cover. The test run keeps the original
name filters: `recycle`, `media_session`, `notify`, `a11y`, `host::` and `termview`.

Three release checks stay separate:

- Clippy and tests for `host` alone: the host and its examples must also build without `a11y`,
  including the Windows path that does not use the accessibility adapter.
- Clippy and tests for `mdshared-md-preview` with `server`: building it with the UI would turn
  on `mdshared-app`'s default features, which the preview server does not ask for.
- All-targets Clippy for `mdshared-app` with default features off: the minimal build must be
  checked on its own so no other package can turn those features back on.

The Windows job then runs the host's example for two seconds, a real window that draws a few
frames and closes on its timer. The Linux job ends with the engine's hook tests, which need an
engine built with `test-hooks` and are ignored in a plain run: the engine's ignored tests with the
feature, then the same engine built and the renderer's `stalled` deadline test. The Linux job checks the
catalogue, the `unsafe` list and the pages applications read (`check-app-docs.sh`: a row in
docs/PORTING.md's features table for every Cargo feature of every crate, matched by feature and
crate, as `name` (`crate`); one in docs/CHANGES.md's deprecations table for every
`#[deprecated]` function, matched by its whole name, `Type::function`, where a row may add a
module path in front or arguments after; a free function is matched by its own module's path,
read from its file's path, as `module::function`, or `function` or `crate::function` in the
crate's root). A `#[deprecated]` with a trailing `//` comment is read as one line. The script reads the features with `cargo metadata`
and `jq`, so it fails, rather than passes, when either is missing; an optional dependency that
no feature names with `dep:` is a feature of its own and needs a row. It reads the deprecations
from the source by indentation, and fails on a construct it does not understand (a
`#[deprecated]` on anything but a function, an `impl` header of an unusual shape) instead of
guessing. The Linux job has a 60-minute timeout;
the Windows job and both Mac runners have 90 minutes.

A second workflow, `changes-entry`, runs on every pull request when it is opened, pushed to,
reopened or has its description edited (Dependabot's aside): a change to a crate's `src/`,
`Cargo.toml` or `build.rs`, or to the root `Cargo.toml`, tests, benches, examples and READMEs
aside, must add an entry to docs/CHANGES.md (it counts the `- \`` lines at the merge base and
at the head, so rewording or deleting lines does not count), or the
description must say "No app-visible change" (`.github/scripts/check-changes-entry.sh`). It
cannot judge whether a change is visible; it makes the author decide.

The Rust toolchain is pinned in the workflow (`RUST_TOOLCHAIN`, 1.99.1, `dtolnay/rust-toolchain`);
there is no `rust-toolchain.toml`. `Swatinem/rust-cache` caches the registry and `target`. The
Linux job installs the system packages the windowing crates link against (fontconfig, freetype,
X11/xcb, xkbcommon, cmake).

The separate `linux-host-gtk` job installs GTK3, Xvfb and a D-Bus session daemon. It lints
`host-gtk`, runs the headless deadline test, and runs `host_gtk_smoke` under Xvfb and a session
bus with a 15-second watchdog. The `linux` workspace job builds without GTK3.

The `linux-child-x11` job builds the isolated WebKitGTK 4.1 example. It runs two
embedded pages at scales 1 and 2 under Xvfb and Openbox, tests winit and GDK on
separate Xvfb servers, and checks the native Wayland fallback under headless Weston.

The `macos-appkit-smoke` job (macos-15) runs two real windows: `webview_child_appkit` (WKWebView
children and a native context menu) and `layers_appkit` (composition layers: a WKWebView and a
plain view under the toolkit's pixels, with its frames, presses, colours read back from the
window server, focus, rebuild and removal checked; it prints `RESULT PASS` or `RESULT FAIL`,
and says SKIP for colour and focus checks the runner cannot give).

The two applications (mdedit, mdview) pin these crates by commit, so a change here reaches them
only when their pin moves; their own CI builds against the pinned commit.

There is no release workflow here: the crates are not published, the applications' releases are
made in their own repositories (`docs/CI.md` there).

No check is allowed to fail. Tests marked ignored are not run.

Finding from the first runs: on real Windows `paths::tests::canonical_paths_have_one_identity_on_windows`
failed because `%TEMP%` on the runner is the 8.3 short path (`C:\Users\RUNNER~1\...`): a file
that exists was canonicalized to the long form, a missing one kept the short spelling, so one
file had two identities. `canonical_or_absolute` now canonicalizes the nearest existing folder of
a missing file, so the identity is the same with or without the file (and the CI job needs no
`TEMP` override).

Finding from the first Linux and macOS test runs: no font is shipped, so the tests measure text
in the system's own interface font. That is Segoe UI on Windows, SF on macOS, and on the Linux
runner DejaVu Sans, which is wider than Segoe UI (the Linux list is Inter, Noto Sans,
Cantarell, DejaVu Sans, and the runner has only the last). Tests that held only with Segoe UI's
widths failed there. They now measure: the pane's switch names, the settings form's
beside-or-under rule and its fit, and the text field's caret column (the painter rounds an edge
to the nearest pixel, and the test truncated it). Where a number is the design's own, measured
with Segoe UI, it is still asserted on Windows only. With DejaVu Sans the sample settings pages
are cut in two places: the value "365 days of use" in its stepper (103 of 92 px), and at the
minimum size the label "Looked at for less than". Those control widths are the design's and
were not changed, so on Linux that test checks only that the pages fit in height.

Known limits: no ARM Windows or ARM Linux. The tests run headless; the Windows smoke run
deliberately shows a window.

## audit.yml and the pinned actions

`audit` runs `cargo audit` (cargo-audit 0.23.0, a prebuilt binary installed by
`taiki-e/install-action`, itself pinned by commit) on `Cargo.lock` against the RustSec advisory
database. It runs on a push to `main`, on every pull request and every Monday, and by hand; it is
a separate workflow so the weekly run does not start the build matrix. An advisory fails the run.
Do not silence one: update the crate, or, for an advisory that does not apply, ignore it in
`.cargo/audit.toml` with the reason in a comment. cargo-audit's version is in `audit.yml`; move it
by hand.

Every `uses:` in every workflow is pinned to a full commit SHA with the tag in a trailing comment
(`dtolnay/rust-toolchain` to a commit of `master`; the toolchain comes from its `toolchain:` input).
Dependabot's `github-actions` entry moves the SHAs. When adding an action, pin it the same way.
