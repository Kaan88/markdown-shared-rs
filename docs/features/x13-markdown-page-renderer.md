# X13. The Markdown page renderer

Copied without history from `markdown-viewer-rs` at `01f67b2`. `mdshared-md-core` carries
the parser, document model, rich selection, limits, selection, task boxes, find and links,
with their autolink, emoji, front matter, HTML and slug helpers. `mdshared-md-render` carries
the headless page layout, drawing, images and HTML export. `mdshared-md-engine` carries the
SVG, TeX and Mermaid rasterizer, still shipped as `mdview-engine`; `mdshared-md-engine-proto`
carries its versionless wire format. `mdshared-md-preview` carries the `MDVPREVIEW7` wire
format with no default features, plus the rendering loop behind `server`. Both wire
implementations are byte-identical copies, with independent fixed-byte tests.

The viewer keeps the session, updater, watcher, commands, status, file loading, window
placement, link previews, single-instance handling and slides, along with their app-only
tests and the `mdv-bench` and `mdv-app` binaries. The parser uses the toolkit's byte decoder
directly; mdview's file module had only re-exported it. Switching mdview and mdedit to the new
packages is mdapps' step. The [renderer README](../../crates/mdshared-md-render/README.md)
explains aliases, release profiles and how to ship the engine.

Core disables `mdshared-app` defaults and builds only `notes`, `wikilink`, `files` and
`paths`, with zero third-party dependencies from that crate. The default `full` feature
preserves the old API and dependency set: `notify` 8.2.1 everywhere (inotify on Linux,
FSEvents on macOS and ReadDirectoryChangesW on Windows), plus direct `windows-sys` 0.59.0
on Windows. A protocol-only preview client has no dependencies; the renderer and preview
server talk to the separate engine and do not depend on the engine crate.

The new direct registry dependencies are `pulldown-cmark` 0.13.6, `unicase` 2.10.0,
`gif` 0.14.2, `image-webp` 0.2.4, `resvg` 0.47.0, `ratex-layout`, `ratex-parser` and
`ratex-svg` 0.1.15, `ratex-types` 0.1.16 and `merman` 0.9.3 (the source manifest's exact
registry pin, not a git revision), with the source's 31 diagram features and `svg`.
The already-locked `memchr`, `regex-syntax`, `serde_json` (test-only), `parley`, `png` and
`zune-jpeg` are reused. No new CI system package is needed; Linux already installs Fontconfig.
The owner accepted the new third-party dependencies on 2026-11-26.

Left open: versioning the engine protocol, and giving callers a way to distinguish an
engine that was not found from other failures. Today an engine that is not found gives
only a placeholder for SVG, TeX or Mermaid; the rest of the page still renders.

The copied suites include parser specs/fuzzing, fixed Windows pixel goldens, raster jobs
and preview server tests. The parser, preview server, HTML export, raster store and two
integration suites are split into modules, all under 1,000 lines. The three oversized
data exceptions are the generated `mdshared-md-core/src/emoji_table.rs` and the unchanged
parser fixtures `fixtures/md/spec/spec.json` and `fixtures/md/spec/spec.txt`.
Fixtures live in `fixtures/md`: 21 top-level Markdown fixtures, eight images, eight goldens
and two spec files. Windows debug format, workspace Clippy
(`host,a11y`), and workspace tests (`host,a11y`, excluding the four `explorer_tests`) passed.
The moved suites and new wire tests, including the separate `server` run, account for
388 passing tests, zero failures and five upstream ignored tests. Windows release
workspace Clippy and tests (same Explorer exclusion) and all seven UI feature Clippy/test
pairs also passed. Locally, the cold release workspace build took 19m 36s at two jobs;
the Markdown test executables accounted for about 71s of test time, including 62s of fuzz
tests. No before/after CI build-time comparison was measured. Linux (with the cross-target
`pkg-config` stub) and both macOS targets passed Clippy, including the opt-in preview server;
compiled, not linked or run there. The output was pixel-tested on Windows, not seen by a
person in an application.

After the split and merge with main, Windows debug format, Clippy and workspace tests
passed again: 195 core and 148 render tests passed, unchanged. Across all five Markdown
crates (including preview with `server`), the total remained 388 passed, zero failed and
five ignored. Release and cross-target checks were not rerun for the split.

The review follow-up ran Windows debug format, workspace Clippy and workspace tests
again (2,364 passed, zero failed, four Explorer tests excluded). Clippy also passed for
preview with `server` (20 tests passed) and app without default features (41 tests passed).
The catalogue check exited zero. Release and other platforms were not rerun locally.

After #49 (vertical-only text hinting), all eight Windows page goldens were refreshed.
With the fit temporarily bypassed, all eight PNG files matched the old files byte for
byte. With the fit on, only glyph pixels changed. Removing the text paints gave identical
pages in both runs; dimensions, 518 line records (including source ranges and metrics)
and 74 image-placement records also matched. No check tolerance or renderer code changed.
On Windows with the CI-pinned Rust 1.99.1, format and workspace Clippy passed, as did
workspace tests (2,370 passed, four Explorer tests filtered), release render (148 passed)
and release preview with `server` (20 passed). The catalogue check passed. On local
Rust 1.100.0, Clippy additionally flagged an unrelated range loop in `sections_tests.rs`;
no change was made there. Linux and macOS were not run for this refresh.

The Astra follow-up checks local image names before touching the filesystem, rejects
relative names without an absolute document directory, and reads only regular file
handles. Linux and macOS open first with `O_NONBLOCK` so a FIFO cannot wait for a writer.
Default SVG options ignore external image references. Applications look only beside
the running executable or at an explicit absolute engine path. WebP stills and animation
frames use a bounded header walk to check bitstream dimensions before decoding.

The preview passes its device size separately from the minimum text column, and the
renderer caps full-page and viewport raster bytes before allocation. A clipped table
lays out a prefix of rows that can reach the height limit; the reported content height
describes the measured prefix, not a second full layout. Inline math delimiter searches
and the span walks for HTML export and rich copy no longer rescan the same suffix or
paragraph for each opener or child.

The renderer review follow-up uses sets for inline atom membership and the ordered
remote-request queue. Draining the queue removes just the emitted requests from its set,
so a small batch does not scan the table left by a larger one. Scroll bands whose page
origin cannot be represented exactly fall back to a full repaint.
On Windows with Rust 1.99.1, format, workspace and preview-server Clippy, and the catalogue
check passed. With the engine helper built, release tests passed for the engine protocol (8),
renderer (165, including both golden checks; two ignored) and preview server (22).
Extra workspace and feature checks, other platforms, and manual visual review were not run.

## Left open from the Astra review (2026-11-26)

- **10 — Engine supervision:** reap a normally idle-exited helper without waiting for
  another job; start execution deadlines when the job starts and handle queue expiry separately.
- **11 — Preview message size:** a full 8192 × 8192 bitmap plus the fixed 72-byte update
  overhead is eight bytes above the reader's limit. Budget the full serialized update,
  including optional metadata, and enforce the same limit in the writer.
- **12 — Peer dimensions:** fixed in this follow-up. Check both preview band bounds and
  engine reply dimensions before multiplying or moving kept pixels.
- **13 — Preview request queue:** enforce per-kind lengths before allocating and bound
  queued work; coalesce superseded revisions without reordering input.
- **14 — Clipboard offsets:** fixed in this follow-up. Rich copy declines offsets inside
  a UTF-8 character.
- **15 — Layout cache identity:** a replacement document of the same byte length and
  block count can match the existing cache. The preview already calls `layout` on `Text`;
  other callers need to invalidate explicitly until the renderer has a revision key.
- **16 — Decoder input:** fixed in this follow-up. Check the image input cap at ingress
  and engine request lengths before assembling or copying the payload.

Checked on Windows with Rust 1.99.1: format, workspace Clippy and tests with `host,a11y`
(2,383 passed; four Explorer tests excluded), the catalogue, preview-server Clippy, release
renderer (156 passed, including all eight unchanged goldens), and release preview server
(22 passed). Nine regression tests failed when their corresponding fixes were temporarily
disabled. The FIFO test was cross-checked by Clippy for Linux and both macOS targets;
it was not linked or run on Unix. No application visuals were reviewed by a person.

Re-review follow-up: #1 now rejects a host base before normalization, including a
double-slash spelling on Unix. On Windows a caller-supplied canonical local drive
base is accepted; document-supplied device and UNC paths are still refused. For #3,
only renderer unit tests search ancestors; shipping with debug assertions does not
enable that search. The direct renderer uses one normalized scale for page margins,
layout and hit tests. These four re-review items are closed; #10, #11, #13 and #15
remain open.

All four re-review regressions failed before the fixes and passed after them on Windows.
Format, workspace Clippy with `host,a11y`, preview-server Clippy and the catalogue check
passed. Release renderer tests passed (159 passed, two ignored), including all eight
goldens, whose hashes did not change. Release preview-server tests passed (22 passed).
Linux renderer Clippy passed with the `pkg-config` stub; Unix runtime behavior was not tested.

PR #53 Windows CI: the `render` integration tests shared engine configuration. The
source-hit test could set the engine path between another test's full-page and slice
renders. Forcing that order reproduced `4663.8486 vs 3622` exactly. The suite now
sets up the engine before rendering fixtures, and the slice comparison still checks
the original height and pixel assertions with a second engine lookup between renders.
This did not involve the layout cache; #15 remains open.
On Windows with Rust 1.99.1, the regression passed in isolation and the entire render
integration binary passed 60 runs with 64 test threads. Format, workspace Clippy with
`host,a11y`, the catalogue, release render (159 passed) and release preview server
(22 passed) passed. Release workspace tests passed (2,304 passed, four Explorer tests
excluded to leave the desktop alone). All eight golden hashes were unchanged.
CI, Linux and macOS were not rerun for this test-only change.

## Task writeback review follow-up

Task writeback now uses the exact source byte behind each rendered task, including in
files with bare carriage returns. The offset parse starts after recognised front matter;
an unmatched or duplicate task event does not authorize a write. The loader's lossy UTF-8
decoding is mapped back to the original file bytes. The read stops at one byte beyond the
Markdown size limit and rejects the file if that byte exists. A file changed externally
but still presenting the same sequence of task states cannot be detected by `expected` alone.

On Windows with Rust 1.99.1, format, catalogue, release workspace Clippy, and the
release core suite passed (215 tests). The wrong-byte, front-matter, lossy UTF-8 and
bounded-read tests failed before their fixes; the long multibyte note already passed
with #61. Release workspace tests passed with the network, Explorer, native process
and engine-dependent checks excluded (2,327 passed). Linux and macOS were not run.

The second review made the display-math guard skip code block events and made writeback
check the opened handle is a regular file before reading it. On Windows with Rust 1.99.1,
format, catalogue, release Clippy and tests, and the additional feature checks passed.
Both code-fence cases failed with CRLF before the fix and passed with CRLF and LF after it.
The strengthened YAML fixture reproduced a wrong-byte write decision with the old scanner.
Linux-target Clippy checked the Unix FIFO regression; it was not run. macOS was not run.

The third review moved the display-math guard into the final page parse, including math
that the parser shows as literal text. The page does not assign opener and closer roles
to standalone literal `$$` lines, so writeback refuses a task between them rather than
guessing which lines pair. It also added a pre-open check (at first without following
symbolic links) in addition to the opened-handle check. A path replaced between the
first check and `open` can still make `open` block.

On Windows with Rust 1.99.1, formatting, catalogue, release Clippy and tests, and the
additional feature checks passed. The rejected-math case, stray delimiter case and
directory case each failed without their fix. Linux-target Clippy checked the Unix
tests, but Linux and macOS were not run.

The fourth review excludes hidden `<rp>` text from the display-math guard and restores
writeback through stable symbolic links to regular files. Both regular-file checks remain.
On Windows with Rust 1.99.1, formatting, catalogue, release Clippy and tests, and the
additional feature checks passed. The `<rp>` test failed before its fix and passed
after it. The Unix symlink test was checked by Linux-target Clippy but not run.

The fifth review excludes HTML code (`<code>`, `<tt>`, `<samp>`), keyboard labels and
ruby annotations from the display-math guard. Footnotes and summaries cannot supply a
delimiter to the main text. A `<details>` body has its own delimiter tracking whether
it starts open or closed; ordinary alert text stays in the main text flow. Markdown code,
`<pre>`, raw HTML, comments, image alt text, duplicate footnotes and `<rp>` were checked
as separate paths. On Windows with Rust 1.99.1, four regressions failed before the fix
and passed after it. Formatting, catalogue, release Clippy, tests and the feature checks
passed. Linux-target Clippy passed; Linux and macOS runtime tests were not run.

The sixth review gave each separate Markdown container its own delimiter run. The guard
recognises a standalone `$$` after the container's parsed source prefix, including quote
marks, list markers and indentation, and footnote labels. A footnote's delimiters cannot
pair with main text. A lazy line can still belong to an enclosing run, and an item
can complete a region that its list interrupted. The guard tracks prefixes even when
layout first flattens deep blocks and refuses writeback if its own nesting limit is reached.

On Windows with Rust 1.99.1, both reported cases and the lazy-alert case allowed writes
before the fix and refused them afterward. The lone footnote delimiter did not block
main-text tasks. Formatting, catalogue, release Clippy and tests, and the feature checks
passed. Linux-target Clippy passed; Linux and macOS runtime tests were not run.

The seventh review made a list item inherit both the possible display-math opener
and whether a task followed it. Closing an item sends its task observation back to
the parent, but leaves the item's own delimiter in that item. Other container runs
stay separate. Windows Rust 1.99.1 checks passed, including the reported regression
and its mirror. The reported case failed without inheritance; the mirror failed
when the exit merge was disabled. Linux-target Clippy passed; Linux and macOS
runtime tests were not run.

The eighth review removed the second container and tab-column parser. Writeback now
refuses the whole document if the final page parse emits literal `$$` in prose.
Footnotes may keep task markers in the model without a visible entry, and details
can open in the view. The document-wide rule also preserves the earlier refusal
whose delimiters and task land in three different parsed blocks. Complete math,
code and discarded text do not trigger the guard. No existing refusal was changed;
eight branch-only success fixtures changed or were narrowed to test an exclusion alone.

Both tab fixtures authorized writes before the change and now refuse them. On Windows
with Rust 1.99.1, formatting, the catalogue, release Clippy and tests, and the feature
checks passed. Linux-target Clippy passed; Linux and macOS runtime tests were not run.
