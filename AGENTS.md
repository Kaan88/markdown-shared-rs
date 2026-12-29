# Guide for agents working in this repository

Read this first. It says what the repository is, how it is built and checked, and the rules a
change has to keep. It is written for an agent (or a person) who has never seen the code.
`CLAUDE.md` points here; keep this file the one place these rules live.

Before writing anything, read [docs/CATALOGUE.md](docs/CATALOGUE.md): it lists every public
module and what it already does. Most "new" widgets are a few calls to things that exist.

## What this is

`markdown-shared-rs` is a Rust workspace of libraries: a small GUI toolkit and the application
plumbing that goes with it. It began as the code two applications share, the Markdown viewer
`mdview` (markdown-viewer-rs) and the Markdown editor `mdedit` (markdown-editor-rs), and is
now the toolkit for the owner's other applications too, among them `mdmix` (a Sound Blaster G6
control panel), `mdmail`, Claude Switch and Purge. The
[catalogue](docs/CATALOGUE.md#other-sibling-libraries) lists them with their pins.

The toolkit draws everything itself. There is no native widget and no GPU: a software painter
(`mdshared_ui::gfx::Painter`) draws a whole frame into a `Bitmap` of BGRA bytes, which the
application shows with softbuffer. **There is no window loop here**, except the opt-in window
host `mdshared_ui::host` (feature `host`, one window or several). Each other application owns its
winit 0.30 loop, redraws only on events (`ControlFlow::Wait` / `WaitUntil`), and calls into
these crates for geometry, state and drawing. An idle window does no work; keep it so.

## The crates

| Crate | Role | Depends on |
|---|---|---|
| `mdshared-text` | `Bitmap`, the text engine (parley shapes, swash rasterizes, subpixel masks), the shared font context, PNG decoding | parley, swash, png |
| `mdshared-highlight` | Syntax highlighting: syntect for what it bundles, hand-written line scanners for the rest, an incremental line highlighter | syntect |
| `mdshared-fetch` | Downloads with strict limits: WinHTTP on Windows, the system libcurl loaded at run time elsewhere; the image cache | nothing of ours |
| `mdshared-app` | Plumbing with no window system: paths, files, settings file layer, recents, single instance, watching, worker thread and pool, fuzzy match, formatting, updates, crash reports, the notes library | notify, sha2, hmac |
| `mdshared-ui` | The toolkit: painter, palettes, icons, widgets, list and layout models, animation, key parsing, and the OS glue (`platform`) | `mdshared-app`, `mdshared-text`, winit, zeno |
| `mdshared-term` | A terminal emulator's model: VT parser, screen, selection, key and mouse encoding | unicode-width; nothing of ours |
| `mdshared-pty` | A pseudo-terminal: start a program in a terminal of its own, bytes out and in, resize, exit status | nothing of ours (`windows-sys`, `libc`) |
| `mdshared-md-core` | The Markdown page's document model: parser, find, links, selection, task boxes | `mdshared-app` |
| `mdshared-md-engine-proto` | The wire format between the renderer and the engine process | nothing of ours |
| `mdshared-md-engine` | The rasterizers for SVG, TeX and Mermaid, run as a separate process | `mdshared-md-engine-proto`, resvg |
| `mdshared-md-render` | Headless page layout and drawing, and HTML export | `mdshared-md-core`, `mdshared-md-engine-proto`, `mdshared-text`, `mdshared-highlight` |
| `mdshared-md-preview` | The page drawn for another window: the wire format, and with `server` the loop that answers it | `mdshared-text`; with `server` also `mdshared-md-core`, `mdshared-md-render` |

`mdshared-ui` depends on winit for types (`Window`, key events); only its `host` feature runs a loop.
`mdshared-term`, `mdshared-pty` and `mdshared-fetch` depend on none of the other crates, on purpose.

## How the applications use it

Each application names a commit of this repository in its `Cargo.toml`:

```toml
mdshared-ui = { git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<commit>" }
```

So nothing here reaches an application until its pin moves, and each application moves on
purpose and runs its own tests then. The other side of that: **an application that moves its
pin must still compile and behave as before without changing a line.** See "Compatibility".
For work on both sides at once, an application uses a local `[patch]` to a checkout on disk.

The applications' side of this is [docs/PORTING.md](docs/PORTING.md): how an application
depends on these crates, the rules it keeps and what to use when. What reaches them when a pin
moves is [docs/CHANGES.md](docs/CHANGES.md); keep it current ("Commits" below).

The applications live in other repositories. Do not edit them from here, and do not edit other
checkouts or worktrees of this repository than the one you were given.

## Build, test, lint

CI (`.github/workflows/ci.yml`) runs these on Linux, Windows and Apple Silicon with Rust 1.99.1.
The Intel Mac runs only on pushes to `main`. New runs cancel superseded runs of the same PR,
but pushes have distinct concurrency groups, so no push to `main` supersedes another.

```sh
cargo fmt --all --check
cargo clippy --release --workspace --all-targets -- -D warnings
cargo test --release --workspace            # --no-fail-fast on Windows and macOS
cargo clippy --release -p mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term,layers -- -D warnings
cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term,layers recycle -- media_session notify a11y host:: termview
cargo clippy --release -p mdshared-ui --all-targets --features host -- -D warnings
cargo test --release -p mdshared-ui --features host host::
cargo clippy --release -p mdshared-md-preview --features server --all-targets -- -D warnings
cargo test --release -p mdshared-md-preview --features server
cargo clippy --release -p mdshared-app --no-default-features --all-targets -- -D warnings
```

Run all ten before you say a code change is done. The Linux job also checks the host's shadow
(`--features host-shadow`, clippy and `host::` tests); run those after a change to `host` on
Linux. CI's Linux job also runs three scripts, from the repository root:
`bash .github/scripts/check-catalogue.sh` and `bash .github/scripts/check-unsafe.sh` (the
`unsafe` rule below) first, and after the toolchain `bash .github/scripts/check-app-docs.sh`
(it needs cargo and jq: every Cargo feature, with its crate, has a row in docs/PORTING.md's
features table, and every `#[deprecated]` function, named by its whole path, one in
docs/CHANGES.md's deprecations table). A pull request also runs `changes-entry`
(`.github/workflows/changes-entry.yml`): a change to a crate's `src/`, `Cargo.toml` or
`build.rs`, or to the workspace's root `Cargo.toml` (tests, benches, examples and Markdown
aside), fails it unless it adds an entry to docs/CHANGES.md (rewording or deleting lines does
not count) or its description says "No app-visible
change". It ends with the engine's hook tests
([docs/CI.md](docs/CI.md)). Keep `host` without `a11y` for the host's
non-accessibility build, and keep the preview server and no-defaults `mdshared-app` checks
separate so the UI build cannot turn on `mdshared-app`'s default features. The Windows job also
runs the host's example for two seconds (`cargo run --release -p mdshared-ui --features host,a11y
--example host -- --seconds 2`): run it too after a change to `host`. The debug forms are faster
(`cargo test -p mdshared-ui --lib <module>::`, `cargo clippy -p mdshared-ui --all-targets -- -D
warnings`). Two traps:

- In a shell pipeline, `cargo clippy ... | tail && git commit` commits even when clippy failed:
  the pipe hides the exit code. Check the result before committing.
- Clippy reads doc comments as Markdown. A line of a `///` comment that starts with `1)` or `-`
  is a list item to it (`doc_lazy_continuation`); reword the sentence.

The tests are headless: nothing opens a window. Sheets for a person to look at are `#[ignore]`d
tests that write PNGs under `target/specimen/` (`cargo test -p mdshared-ui specimen --
--ignored`, and `shapes_sheet`, `slider_sheet`, `icon_sheet`).

To type-check the Linux code from Windows (CI does it for real), a stub `pkg-config` that
prints a version and exits 0 is enough: `PKG_CONFIG=<stub> PKG_CONFIG_ALLOW_CROSS=1 cargo
clippy -p mdshared-ui --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`. Nothing
is linked or run that way; say so when you report it.

## Rules

### Dependencies

- **No new third-party dependency without a reason written in the commit.** Look in
  `Cargo.lock` first: a crate that is already there costs nothing to name. `zeno` (paths),
  `png`, `zbus`, `objc2-*`, `windows-sys` are there.
- A new direct dependency is pinned exactly: `name = "=1.2.3"`. (Some older entries are ranges;
  do not loosen any and do not copy that.) `Cargo.lock` is committed.
- A dependency that only one platform needs goes under that platform's `[target]` table, and
  one that only some applications need goes behind a feature (`recycle`, `client-margin`, `media-session`, `notify`, `a11y`).
- Hand-written is the house style where the job is bounded: the HTML-to-Markdown converter,
  the language scanners, the VT parser, the date arithmetic are all written here. Cryptography is
  not: use reviewed crates (`sha2` and `hmac` in `mdshared-app`).

### Shape of the code

- **Model and drawing are separate.** A widget is (a) a model: plain state and pure functions
  of rectangles and numbers, testable with no painter, and (b) `draw_*` functions that take a
  `&mut Painter`, a `&Palette` and the model, and change nothing. `rows::Rows`, `table::Table`,
  `slider::Slider` are the pattern.
- **No callbacks, no retained widget tree.** The application owns the events. It passes a
  press, a key or a wheel turn into the model (`press`, `drag`, `release`, `key`, ...), which
  returns what happened (a `bool`, an `Outcome`, a hit), and the application acts on it. The
  one closure in the tree is the wake of a worker (`job`, `pool`, `watch`), which nothing here
  interprets.
- **Nothing remembers the layout.** Models are given the rectangle on every call (or lay out
  on an explicit `layout(width)`), so a resize needs no telling.
- **No clock is read inside a model.** Time comes in as an argument (`Instant`, or
  `anim::Clock`), so tests run on a clock moved by hand.
- **Small, focused modules.** One file, one job, and a module doc that says what it refuses
  ("Deliberately not here: ..."). If a file passes a thousand lines, split it into a directory
  module (`settings/`, `plan/`, `anim/`).
- **Nonsense in, nothing out.** Public functions take NaN, infinities, empty lists, zero sizes
  and hand-edited settings lines without panicking, and the tests feed them these.
- **`unsafe` only at the system's edge.** It lives in the modules that call the OS (`platform`,
  `snap`, `mdshared-pty`, `mdshared-fetch/winhttp`, the native examples' `platform.rs`), and in
  a few tests that must call the system to set a case up. Which files those are is in
  [.github/unsafe-allowed.txt](.github/unsafe-allowed.txt), one path a line, sorted; CI runs
  `bash .github/scripts/check-unsafe.sh`, which fails when a file that uses `unsafe` is not in
  the list, or a listed file no longer uses it. A file's first `unsafe` therefore comes with
  its line in that list, in sorted order; do not name the modules here. Every block has a
  `// SAFETY:` line.
  A model, a widget or a parser has none.
- Logical pixels in every public API; the painter multiplies by the scale and snaps to device
  pixels. Functions that take device pixels say so in their name or doc (`fill_dev`, `blit`).

### Doc comments

Long and in plain English. A module starts with a `//!` that says what it is, who owns what
(the caller usually owns events, hits and values), and what it deliberately does not do. A
public item's `///` says what it does to what, what the edge cases give, and why where the why
is not obvious. Write for someone who has not seen the code: full sentences, the same word for
the same thing every time, no jargon that is not explained. Look at `rows.rs` or `job.rs`
before writing your first.

### Tests

- Every public function is tested, in a `#[cfg(test)] mod tests` at the foot of its file (or
  `<name>_tests.rs` when long). Test names are sentences that state a fact:
  `a_drag_moves_the_cut_by_as_much_as_the_pointer_and_stops_at_the_least_sizes`.
- **Drawing is tested by pixels.** Draw into a `Bitmap`, read pixels back, compare with the
  palette's colours or with another drawing. The strongest form: "the new drawing at rest is
  the old drawing, pixel for pixel" (`segments`, `slider`, `splitter` do this).
- **Time is tested on `anim::ManualClock`**, never with sleeps. Threads are tested with
  channels and gates with timeouts, never with a sleep as the condition.
- Check arithmetic against a second, plain way of computing the same thing (the rubber band
  against the overlap test of every rectangle; the bezier solver against a fine sampling),
  and state machines against pseudo-random input from a small LCG with a fixed seed.
- A thing a person must judge gets an `#[ignore]`d sheet test that writes a PNG, light and
  dark, at scale 1 and 1.5.
- `cargo test` must pass on all three systems. Code under `cfg(windows)` needs its tests under
  the same `cfg`; a test that needs a desktop service must pass without it.

### Compatibility

`mdview` and `mdedit` must compile and behave exactly as before after any change here.

- **Add; do not change.** A new behaviour is a new function beside the old one
  (`draw_segments_animated` next to `draw_segments`), a builder method that defaults to off
  (`Menu::access_keys`), or a new module. Do not change a signature, a public field's type or
  what an existing function draws.
- Adding a variant to a public enum, or a public field to a struct that applications build
  with a literal, breaks them. Private fields and new methods are safe.
- If two functions now do one job, make the old one call the new one and test that its output
  is unchanged against a copy of the old code (`plan::thousands` → `mdshared_app::fmt::count`).
- If a change cannot keep this rule, stop and ask the owner; do not decide it yourself.

### Reporting

Report plainly, including what was not run. "Nothing counts as working on Windows until it has
run on Windows", and the same for Linux and macOS: code that was only compiled is "compiled,
not run". The owner approves how a thing looks by looking at it; tests and screenshots do not
stand in for that, so say "not seen by a person" where it is true. Every feature's entry in
the docs ends with what was run and what was not.

## Commits

- One piece of work per commit; do not mix a feature with an unrelated fix.
- Subject: `<crate or area>: <what, in plain words>`, for example
  `mdshared-ui: splitter, an area cut into two panes by a handle that is dragged`.
  Areas in use: `mdshared-ui`, `mdshared-app`, `mdshared-text`, `mdshared-highlight`,
  `mdshared-fetch`, `mdshared-term`, `mdshared-pty`, `shared` (several crates), `docs`, `ci`.
- Body: what was added and how it behaves, then what was run and what was not. A new
  dependency is justified here.
- Before merging, update the docs the change affects and check the pull request's docs list.
- **A change an application can see gets a line in [docs/CHANGES.md](docs/CHANGES.md)**, at the
  top, in the merge's pull request: a new public item or opt-in (and how to turn it on), a
  deprecation (and its replacement), a change in what an application gets without doing
  anything (pixels included), a new dependency or feature, or an action an application should
  take when its pin passes the commit. Tag it as the file's head says. A change no application
  can see (tests, CI, a refactor, docs) needs none; say "No app-visible change" in the pull
  request's description then, which the `changes-entry` check reads. Applications learn of
  changes only here.
  When merging `main` into a branch, check the "I want to ..." index and the sibling revision
  table for entries the merge made stale.
- If you work in a sibling repository and change its toolkit pin or add or move a reusable
  crate, send the catalogue update to this repository's session or open a PR here.
- An agent's commit ends with a trailer naming the model that wrote it, for example
  `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.
- Do not push, and do not touch `main`, unless the owner asked. Work on the branch you were
  given.

## Platforms

Windows is the first platform; Linux and macOS are supported and checked by CI.

- **Windows:** undecorated windows drawn by the application, DWM for corners, shadow and
  backdrop, WinHTTP for downloads, `windows-sys` for everything else.
- **Linux:** read [docs/LINUX.md](docs/LINUX.md) before touching anything under
  `cfg(not(windows))`. It says what was run on which desktop (KDE Plasma on Wayland, sway) and
  what was only compiled, how the window shadow needs patched forks of winit and softbuffer
  (feature `client-margin`, `docs/patches/`), and how the settings portal is read. System
  libraries (libcurl, the portal) are loaded or asked at run time and may be absent: every
  such call fails soft and has a time limit.
- **macOS:** AppKit through winit, rfd and `objc2`; the menu bar (`menu_bar`), the
  open-documents Apple Event (`open_documents`). `keys::Mods::ctrl` is Command there.

## Where things are written down

| File | What |
|---|---|
| [docs/CATALOGUE.md](docs/CATALOGUE.md) | **Update it with every module you add or extend**, including the "I want to ..." line for each need it meets. Replace any "not yet: ROADMAP \<id>" marker with the module. Name each crate by its Cargo package name in backticks. |
| [What exists outside these crates](docs/CATALOGUE.md#what-exists-outside-these-crates) | Update the sibling revision table when an app moves its toolkit pin or adds or moves a reusable crate. |
| [docs/NEW-MODULE.md](docs/NEW-MODULE.md) | The checklist for adding a module |
| [docs/PORTING.md](docs/PORTING.md) | The guide for applications: depending on the crates, the rules they keep, what to use when, testing, moving the pin. Update it when a rule for applications or the recommended way to do something changes, and keep `crates/mdshared-ui/examples/app_skeleton.rs` its working start. |
| [docs/CHANGES.md](docs/CHANGES.md) | What changed for applications, newest first: one line per pull request an application can see ("Commits") |
| [docs/ROADMAP.md](docs/ROADMAP.md) | Open work only. Claim an item before starting it. When it merges, remove the row, and point each index line that sent readers to that item at the module instead. What an application settles in its own repository is not planned here. Finished rows, for looking up an old id, are in [docs/ROADMAP-DONE.md](docs/ROADMAP-DONE.md), which is not updated |
| [docs/features/](docs/features/), indexed by [docs/FEATURES.md](docs/FEATURES.md) | One file per feature added since the applications began using the crates: design notes, API added, what was verified. A new feature is a new file, `docs/features/<slug>.md` (roadmap id first when it has one), plus one line in the index, which is sorted by file name. Do not append sections to FEATURES.md or to another feature's file |
| [docs/ANIMATION.md](docs/ANIMATION.md) | The animation model and how an application wires it into its loop |
| [docs/PLAN.md](docs/PLAN.md) | Why the repository exists and the original order of work (the shared window frame, step 4, is still open; see the roadmap) |
| [docs/LINUX.md](docs/LINUX.md), [docs/SISTER.md](docs/SISTER.md), [docs/CI.md](docs/CI.md) | Linux support, the hand-off protocol between the two Markdown applications, CI |
| `docs/next/` | Notes for a release in preparation |
