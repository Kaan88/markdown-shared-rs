# Roadmap: what is still open

Only open work is here. What was built, with its commits, and the rows as they stood on
2026-12-22 are in [ROADMAP-DONE.md](ROADMAP-DONE.md): look there for an id that code, a feature
note or an application names and this file does not have. Small leftovers noted inside a finished
row are there too.

**What an application settles in its own repository is not planned here.** mdfile, mdmail and
mdplay each keep their own plan. A piece comes to this file when an application asks the toolkit
for it, and leaves when the application builds it itself or no longer wants it.

## How to claim an item

1. Write `claimed: <who>, <date>` in the row's Notes, in a commit of its own on your branch, so
   two agents do not build the same thing. If it is already claimed, pick another or ask the
   owner.
2. Read the modules under **Builds on** and the rules in [../AGENTS.md](../AGENTS.md) and
   [NEW-MODULE.md](NEW-MODULE.md).
3. When it merges, remove the row; anything left over becomes a new row. The record of what was
   built is its feature note and [CHANGES.md](CHANGES.md), not this file.
4. A piece goes to `main` once one application really uses it and it has been reviewed; it is
   marked provisional in the catalogue until a second application uses it.

Sizes are for the model, its drawing, tests and docs together: **S** up to about 300 lines,
**M** about 300 to 1,000, **L** 1,000 to 3,000, **XL** more, or several systems' glue. Risk is
how likely the piece is to need rework once a person uses it.

## Planned in an application

The application's plan says what is built, where and when. Do not start these here until the
application's session asks; the ids stay because its plan names them.

| Id | What | Where it is decided |
|---|---|---|
| F3 | File operations with undo | mdfile builds the engine itself: `mdfile-core/src/ops` and `mdfile-win/src/ops` on its `m3/*` branches (mdfile #39 open on 2026-12-22). Its plan (section 6, item 11) may move the finished engine here; it then arrives as a pull request, not as work planned here |
| F5 | Shell icons and thumbnails | mdfile's plan, section 6, item 9. Inbound wants the same call in its own process |
| F7 | The shell's context menu for a file | mdfile's plan, section 6, item 14, and its spike S4 |
| L8 | Dragging files out to other applications | mdfile's plan, section 6, items 15 and 18, and its spike S3. Inbound wants it too. The host's part that turns winit's drop target off is built: [features/host-winit-drop-target.md](features/host-winit-drop-target.md) |
| L9 | Files on the clipboard | mdfile's plan, section 6, item 12. Pictures: mdmail handles its own |
| W1b (tabs) | Tabs torn into windows. Several windows in one host loop are built: [features/w1b-several-windows.md](features/w1b-several-windows.md) | mdfile's plan, section 6, item 16, and its spike S6 |

mdfile also waits for CS3, CS10 and CS11 below (its item 13).

## Window host, tray and words

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| W1b | **The rest of the window host**, apart from tabs torn into windows (above): on Linux a backdrop, which needs a present with alpha (stock softbuffer presents Xrgb8888, so frosted chrome is black); on macOS the native frame's specifics, the menu bar and the open-documents event; key releases | L, high | `host`, `shadow`, `menu_bar`, `open_documents` | |
| W7 | **Notifications on macOS**, through `objc2-user-notifications` as decided below. Windows is done; Linux is built and has not been tried on a desktop | M, high | `notify` | |
| W9 | **Translations.** Every text the toolkit itself draws goes through a table an application can replace; plural forms; `fmt` taking a locale's separators | L, medium | `fmt`, `overlay`, `notice`, `settings`, `stale` |  |
| W10 | **The tray on Linux when its watcher restarts** (Sözlük). The StatusNotifierItem registers with the `StatusNotifierWatcher` once, in `Tray::new`, and not again when the watcher restarts or comes up after the application. The icon is then gone while the application thinks it is there, and a window hidden to the tray has no way back. Wanted: watch the watcher's name on the bus (`NameOwnerChanged`), register again when it comes back, and tell the application when the icon is gone or back (an `Event` beside `Clicked`). The Linux backend has not been tried against a real tray either | M, medium | `tray` (`tray/sni.rs`), `host` (`Cx::show_window`) | |
| W15 | **The tray's window for a hand-over (mdmix).** `tray::Tray` keeps its hidden window private, so `single_mutex`'s hand-over cannot be addressed to it in an application that runs from the tray with its window closed | S, low | `tray`, `single_mutex`, `handover` |  |
| L19 | **The other edit menus in the application's words.** `seltext::SelectableText::context_menu_items` and the settings forms' `context_menu` are English only; `EditLabels` is there to reuse (W9 is the whole job) | S, low | L14, W9 |  |

## Files and filing

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| F8 | **Keep filing destinations inside their intended folder through redirected parents.** Check the full parent chain for symlinks and Windows junctions, and keep the destination contained through the write. Exercise a redirect above an existing destination directory. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M, high | `moves::in_the_way`, `moves::copy_in` |  |
| F9 | **Compare canonically equivalent file names on macOS.** Match the destination file system's Unicode normalization rules when comparing names claimed by a run. Test a composed name and its decomposed equivalent. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M, medium | `paths::same_path`, `moves::copy_in` |  |
| F10 | **Avoid quadratic name comparisons when filing 2,000 rows.** Measure a run of that size and index destination claims while preserving collision order and the existing comparison rules. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M, medium | `moves::copy_in` |  |
| F11 | **Known limits in library move recovery.** The seven findings from the review of `3422d35a` are recorded under [Known limits](features/release-library-run-writes.md#known-limits). | — | `mdshared-app` `moves`, `runs` | deferred by the owner, 2026-12-13 |

### Filing parts into new notes (2026-12-12)

From the review of mdedit #51 (finding 9, and the gap left after its fix), of toolkit #369
(findings 14 and 15), of toolkit #371 (findings 4, 6, 9, 11, 13), and of mdedit #63
(toolkit findings 1 and 2). Open.

- **A save between undo's last read and the bin's own open:** undo reads a made note (and every
  run kind's file) again just before it hands the path to the application's bin, and keeps it
  when it changed; but a save in the instant between that read and the bin's open of the path
  still goes to the bin. It can be taken back from there, and a bin that would remove a file for
  good is never handed it (`Bin::removes_for_good_at`). Wanted: a bin call that takes the handle
  undo checked (the Recycle Bin is asked by path, so this may need the file moved aside by its
  handle first, then binned from there), or a check after the bin that the file it holds is the
  one undo checked. (Review of toolkit #369, finding 15: still so.)
- **Unix: removal for good checks the file by a handle, then removes it by name** (review of
  toolkit #369, finding 14; `runs/seal.rs` and `runs/confined/unix.rs`): undo opens the made
  note without following a link, checks its bytes and its identity (device and inode) through
  that handle, then `unlinkat`s the name; a file another program renames over that name in
  between is the one removed. Unix has no removal by handle. Wanted: move the name aside first,
  in one step that cannot replace (`renameat2(RENAME_NOREPLACE)` on Linux, `renamex_np(RENAME_EXCL)`
  on macOS) to a name of undo's own in the same folder, check that the file now under that
  name is the one checked (identity and bytes), and remove it there; when it is not, move it
  back with the same no-replace rename (or leave it under the aside name and say so). Needs a
  test on Linux and macOS that swaps the file between the check and the removal (a hook like
  `seal::AFTER_PLAN`); not run on this machine, which is Windows, so not changed here.
- **Record a per-note link receipt.** Approved undo now proves its removals from the
  before-text and post-add digest. A future record format can track planned and committed
  lines separately and accept receipts from applications that write their own lines. This
  would let undo verify ownership after unrelated edits to the group file. Migrate existing
  records and literal callers through an additive API.
- **Reconcile an interrupted undo automatically.** The persistent undo intent now blocks a
  retry if the process stopped before clearing it, until `runs::clear_undo_intent` removes it
  (by hand, once the owner has looked). Recovery still needs a receipt for each
  gate, bin or file operation so it can prove which effects happened before spending their
  claims or making them available again.
- **Restore through one handle** (review of mdedit #63, second round, finding 6): undo reads
  a file again just before it writes the original over it (`restore_original`, `put_back`,
  the parts source), but the read and the replace are two steps, so a save between them is
  written over. Wanted: a compare-and-replace by one handle, as `confined::remove_checked_at`
  is for removals. Narrower now: the new text is written out in full first and the file is read
  once more just before the rename, so only a save between that read and the rename is lost.
- **A split's record is not measured when it is made** (same review, finding 7): `write_of`
  creates and closes its record without `reads_back`, so a split near `RECORD_MAX` can still
  be refused its undo for want of checkpoint room. Records of copies, rewrites and parts are
  measured.
- **The question still offers a group file undo will keep** (same review, finding 3):
  `UndoPlan::group_file` is set whenever the run made the file; whether it holds only what
  the run wrote is known once the lines are out, so it is judged at removal.
- **Later runs' claims read again as undo acts** (finding 6): `claimed_later` is read when
  the plan is made; a run started between the question and the answer is not seen by the
  removals. Wanted: `claimed_later` read again in `undo_with` just before the lines, notes,
  group file and folders go, and the plan's removals cut down by it (not grown), with a hook
  to make a later record appear between the plan and the undo in a test.
- **Compact claims of later records** (finding 9): `claimed_later` holds every candidate
  record parsed at once (each up to `RECORD_MAX`, 4 MiB, with its originals' texts) before it
  finds the undone record's own among them. Wanted: read each record, keep only what it claims
  (its paths, files written, lines, places, kind, number, state) and whether it is the undone
  one, and drop the rest before the next is read.
- **Saying that `create_new` left a temporary name** (finding 11): after a hard link made the
  file, a temporary name that cannot be removed (a scanner holding the file on Windows) stays
  beside it, and the answer is still that the file is made (an error would say it was not).
  Wanted: a variant that returns what it left (`create_new_reporting`), so an application can
  say so or remove it later.
- **Runs across a clock set back** (finding 13): a run started after the system clock was put
  back has a record named as started earlier, so undo of the run before it does not see its
  claims. A record's name cannot order these. Wanted: a sequence number kept in the folder
  (the highest written, read and raised by each new record), or the file's creation time where
  the system keeps one, as a second order; and the same field question as the first row.
- **A later run that counted on this run's line** (found writing finding 13's tests): a later
  run of parts whose planned line the library already held (this run's) records no line, and
  lists its note by this run's line; undo of this run takes that line out, and the later run's
  note is then listed by nothing (the file stays). The later record cannot say whether it had
  no line or relied on one. Wanted: a parts record that keeps "held" lines as relied on, and
  `leaves_own_line` counting those as the later run's.

## Terminal

For Claude Switch, with its own requests in the next section.

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| T3 | **Reflow on resize.** Re-wrap lines when the width changes, using the `wrapped` flag lines already carry | M, medium | `mdshared_term::screen` |  |
| T5 | **The rest of xterm that people meet.** OSC 8 hyperlinks, OSC 52 clipboard, colour queries (OSC 4/10/11), synchronized output (2026), underline styles and colours, the kitty keyboard protocol | M each, low | `mdshared_term::parse`, `screen`, `input` |  |
| T7 | **Colour schemes and IME at the cursor.** The 16 colours and the default pair as a scheme (with the palette's light and dark), and the IME composition window placed at the terminal's cursor with the preedit drawn in the cells | M, medium | T1, `textfield::Preedit`, winit `set_ime_cursor_area` |  |
| T8 | **Run the Unix pseudo-terminal.** `mdshared-pty` on Linux and macOS was compiled and linted from Windows and never run: start a shell, type, resize (`SIGWINCH`), exit status and signal, a background child holding the terminal open, `SIGHUP` on drop | S, medium | `mdshared-pty` | partly: since the CI runs of `mdshared-pty`'s tests, Linux and macOS start a shell, read its output and exit, end by a signal, outlive a background child and hang up on drop. Open: typing and a resize (`SIGWINCH`) on those systems |
| X7 | **Compare `mdshared-term` with a real terminal.** Run a known test suite (vttest, esctest) through `Screen` and note the differences; nothing was compared with xterm | M, low | `mdshared-term` |  |

## Claude Switch

Claude Switch (`Kaan88/claude-switch`) is a terminal application on this toolkit. Its
`docs/TODO.md`, "For the toolkit", numbers these; its numbers are in brackets. When one lands on
`main`, tell the Claude Switch session the commit, so the app can raise its pin.

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| CS3 | **Insert and F13-F24 in `keys::KeyName`** [10]; `mdshared_term::input::Key` has them already. Added keys only (the enum's rules in AGENTS.md apply) | S, low | `keys`, `host` |  |
| CS4 | **The wheel in lines** [13]. `Event::Wheel` gives pixels only, and Shift+wheel arrives as `dx`: say whether the system sent lines or pixels, and the lines | S, medium | `host`, W1 |  |
| CS6 | **The selection's colours in `termview`** [14]. `draw::look` replaces a selected cell's background after `Scheme::cell_colors`; with `selection_text: None`, explicit backgrounds and inverse glyphs can lose contrast against the fill, and a full-block glyph can cover it | S, medium | `termview` |  |
| CS7 | **A local line in `mdshared_term::Screen`** [12]: text the application adds (an end-of-program notice) without feeding escape sequences | S, low | `mdshared_term::screen` |  |
| CS10 | **Relative time and the local offset in `fmt`** [5]: "3 h ago", and the local time-zone offset | S, medium | `fmt` |  |
| CS11 | **Models for a confirm dialog and a text prompt** [6] | S, low | `overlay`, `textfield`, K4 |  |
| CS12 | **`InfoBar::hit` and `parts` without a `Painter`** [7] | S, low | `infobar` |  |
| CS13 | **Getters on `mdshared_pty::Command`** [9] besides `program()`: the arguments, the folder, the environment | S, low | `mdshared-pty` |  |
| CS14 | **`host::App::raw` without a winit type the toolkit does not re-export** [11]: re-export it, or give `raw` a type of the toolkit's | S, medium | `host` |  |
| CS15 | **The settings forms** [17, 18]: colour rows and a card style on `settings::pages::Form`; the grouped form's style reaching its own dropdown menus and colour-picker flyouts | M, medium | `settings`, `settings::pages`, `menu::Look` |  |
| CS16 | **List the installed font families.** Give each family once, sorted by name, with a monospace flag. Use the fontique collection `mdshared_text::fonts::shared_fonts` already loads; read `post.isFixedPitch` and PANOSE, and cross-check against equal glyph advances. Done when a test finds at least one monospace and one proportional family on each OS, and the API is in the catalogue | S, medium | `mdshared_text::fonts`, fontique |  |
| CS17 | **Let the app choose the painter's fonts.** An additive setter in `gfx` for the interface family, the monospace family and a size scale. Changing any of them triggers a relayout and repaint; the private `UI_FAMILY` and `MONO_FAMILY` stay the defaults. Done when a pixel test shows the chosen family in buttons, menus and fields and the defaults are byte-identical | S-M, medium | `gfx`, `mdshared_text::fonts` |  |
| CS18 | **A font-picker row for settings.** Closed, it shows the family in its own face and the size. The popup has a search field above the CS16 list, names drawn in their own faces, a preview line and a monospace-only filter. Apply, Cancel and a click outside work as they do in the colour picker. Depends on CS16 and the colour picker confirm fix | S, medium | `settings`, `colour_picker`, `textfield`, CS16 |  |
| CS21 | **A public caret point on `TextField`**: `FieldInput`'s `caret_point` is private, so an app that routes a bare field itself opens the keyboard's edit menu (Menu key, Shift+F10) at the field's left edge instead of at the caret | S, low | `textfield` |  |
| CS22 | **`Dropdown::input_event` and `MenuButton::input_event` without a host `Cx`**: a public route like the one the toolkit's own tests use, so an app can test its wiring of the control | S, medium | `dropdown`, `menu`, `host` |  |
| CS23 | **A "still the same executable" query on `updater::Guarded`**: let an app say before an update check that the running file was replaced, not only at install time | S, low | `mdshared-app::updater` |  |
| CS24 | **Shadow strength above 1 in `gfx::set_shadow_scale`**: the scale is held to 0..1, so an app whose "soft shadows" setting goes to 2 cannot drive every shadow (the toolkit's own cards and menus) from it | S, low | `gfx` |  |
| CS25 | **HTML beside plain text on the clipboard**: `platform::set_clipboard_text` takes plain text only; a call that sets both formats, so a copied Markdown answer pastes as rich text | S, medium | `platform` |  |
| CS26 | **A uniform default background under `BackgroundOpacity`** (with CS1): draw every default-background cell at the `normal` opacity and use 255 only for the selection, a block cursor, inverse video and explicit backgrounds, so a translucent terminal has no patchwork of opaque cells | S, low | `termview` |  |
| CS27 | **Text input beyond `KeyName`** (with CS3): IME composition, and Ctrl+Alt+letter on AltGr layouts reaching the app as the typed character rather than a chord | M, medium | `host`, `keys`, `textfield` |  |
| CS28 | **Tell wrap padding from a printed blank.** When a wide character does not fit in the last column, `Screen::print` leaves that cell blank and wraps; `Selection::text`, `Line::push_text` and word selection then take it for a typed space ("aaaaaaaaa漢字" at 10 columns copies as "aaaaaaaaa 漢字"). Mark the cell or the line as padded, leave it out where wrapped rows are joined, keep a space that was printed there, and let applications ask for it (Claude Switch's Find and output grid need it) | S, low | `mdshared_term::screen`, `line`, `select` |  |

## Text sharpness

These are candidates for later review, not part of vertical-only hinting. On Windows, TS6 (done)
replaced the toolkit's rasteriser with DirectWrite's, so TS2 to TS5 stay open for Linux and
macOS only (the owner's decision, 2026-11-29).

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| TS2 | **Round the final device font size at fractional scales.** For example, 13 px at 125% is 16.25 device px; compare using 16 px instead. | S, medium | `gfx`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |
| TS3 | **Whole-pixel glyph positions.** Try them for small UI text (under about 14 px at 100%) and use them throughout the terminal grid. Keep quarter-pixel positioning for body text. | M, medium | `gfx`, `termview`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |
| TS4 | **Small light text on dark backgrounds.** Compare stem darkening with a separate gamma for this case. | M, medium | `mdshared_text::text` masks and blend tables | open for Linux and macOS only; Windows: covered by TS6 |
| TS5 | **Follow system ClearType settings.** Respect on/off, contrast and stripe order rather than assuming RGB. The Windows UI already reads on/off and stripe order when `Gfx` is created; review contrast and coverage across text entry points. | M, medium | `platform::subpixel_order`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |

## Known faults and debts

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| PV2 | **Bound the preview queues.** The preview can accumulate requests and updates while the other side is busy. Set limits or coalesce work while preserving request ordering where it matters and accounting for every request in the update acknowledgements. | M, medium | `mdshared-md-preview` `serve`, `serve_stdio`, preview clients | open, predates #373 |
| I6 | **Bound the image store's decoded memory.** From the full review. One paragraph naming many distinct huge images decodes them all, and on Windows one file under many spellings is decoded once per spelling. Fixes only. Three approaches were tried and rejected in review: a per-frame budget; retained thumbnails with disk spill; canonical file identity (it hit hard links, ReFS ids, NTFS streams and inode reuse) | M, medium | the image store |  |
| H1 | **Hand-over fixes, pre-existing on `main`.** A stalled file-system lookup blocks later requests; serial uploads can time out a concurrent sender; text is read before the destination is checked; a paths-only listener reports Taken for a document with no file (pinned by a test); the updater prints the install path on success. Fixes only | S, medium | `mdshared_app` single instance, the updater |  |
| GC1 | **The painter's label cache keeps one layout per colour.** `Gfx`'s cache key holds the colour, since the colour is a style of the parley layout, so a label drawn in several colours (a hover or theme fade) is shaped and kept once for each, up to the clear past 4000. Measured on Sözlük (2026-11-29, toolkit ffffe3e, a scratch count, one run: five words looked up, Settings, the line check, the full view): 2298 entries for 1198 distinct face, size, wrap and text, about 7 MB of Rust heap in all. Fix: colour the glyphs when drawing, or keep the colour out of the key some other way; and evict by use rather than clear all | S, medium | `gfx`, `mdshared_text::text` |  |
| X12 | **Faster region blends.** `anim::region::Snapshot::crossfade` and `moved` work one pixel at a time on one core: 3.5-6 ms for an 860k-pixel region on Purge's machine. Whole words at once and bands of rows across cores would bring it to about 1-1.5 ms, and Purge could go back to `PageTransition` from its own transitions; `PageEffect` could also gain Scale and Depth. Pixel-identical to today's blends. Asked for by Purge, 2026-11-25, not blocking | M, medium | `anim::region`, `anim::PageTransition`, `pool` |  |
| R4 | **Review minors left open, fixes only**: fetch 1 (WinHTTP watchdog across a closure of calls), 2 (`ready` unbounded), 3 (failure entries), 6 (cache file permissions); app 20 (`ReadDir` error loop), 21 (pool burst), 22-26, 31, 32, 34 (library, notes and runs); highlight 39 (`Instant::now` in the model); md 41, 42 (the fix breaks I1's guard test, which builds its decoy on this bug: change both together), 43, 44, 47, 49, 50 (46 is covered by I5's fix and the existing NaN guards); ui 53 (`shadow/client`, `corners`), 54, 55, 59, 61, 62 (`thumbs`, `plan`) and the rest of 63 (tray, media session, KWin script, portal threads, `open_url`, `blur/wl`, `desktop_entry`, `shadow` doc, `a11y` scale) | L, medium | several crates |  |
| R5 | **Rules and docs from the review (64)**: AGENTS.md's `unsafe` list (add `mdshared-pty`, `tray/win`, `notify/toast`, `media_session/smtc`, `window_state`; `desktop_entry` has none) and its crate table (the five `mdshared-md-*` crates); missing `SAFETY` lines (`platform.rs:790`, `place.rs:49, 327`, `window_state.rs:392`, `snap.rs:597`, `shadow/wl.rs:130`; `platform.rs:226-230` above the wrong line); "Deliberately not here" sections; closures other than a wake (`single::deliver`, `updater` `post`, `foldersearch`, `tree`); ranges not pinned exactly; CI actions named by tag. Files over 1,000 lines are SZ1 | M, low | AGENTS.md, several crates, `ci.yml` | partly: the files with `unsafe` are listed in `.github/unsafe-allowed.txt` and checked by CI, the CI actions are pinned to commits (#357, `2ce2ec58`), and AGENTS.md's crate table has the `mdshared-md-*` crates (2026-12-22). The rest was not checked again |
| R6 | **A rounded box or outline with an absurd radius allocates without bound.** Found while building TK-8 (PR #227): `Painter::rbox` / `outline` with a radius like `1e9` loops and allocates about 34 GB instead of clamping the radius to half the short side first, as `gradient` and TK-12's `hatch` already do. Pre-existing. Clamp once where the path is built, with a test at `1e9`, infinity and NaN | S, medium | `mdshared-ui` `gfx` | partly: read in the code on 2026-12-22, `rbox_dev` and `outline` hold the radius to half the short side. Open: try the reported call again, and a test at `1e9`, infinity and NaN |
| R7 | **A flaky single-instance discovery test in `mdshared-app`.** `single::overlap_tests::fixture::discovery_opens_the_gate_and_lifetime_lock_read_only` (`fixture.rs:146`) failed once on Linux CI for PR #247, which does not touch `mdshared-app`; a rerun is the workaround. It depends on port and file timing. Find the race (what the fixture waits on before it asserts) and make it wait on the event itself, with no longer sleeps. | S, medium | `mdshared-app` `single` |  |
| W13 | **`propgrid::PropGrid` has no `cancel`**, so a press lost halfway can only be ended by `release`, which can make a click | S, low | `propgrid`, [W13's note](features/w13-press-let-go.md) | |
| TF1 | **Text field: Unicode line and paragraph separators on Ctrl+V.** Since `8da9b3d`, non-secret keyboard Ctrl+V converts them to spaces, where it used to keep them (pinned by a test). The owner decides whether to restore the old behaviour | S, low | `textfield` | open, owner decides |
| TG1 | **Task-toggle guard and a literal `$$`.** The guard refuses every write in a document that shows a literal `$$`. By design and conservative; narrow it only if it gets in the way | S, low | the task-toggle guard |  |
| SZ1 | **Split files that were already over 1,000 lines on main**: `mdshared-app/src/runs.rs` (about 7,500 lines), and in `mdshared-ui` `settings.rs`, `menu.rs` and `palette.rs`. A pure move with no behaviour change, in its own PR | M, low | those files |  |
| FG2 | The single-page settings form (`settings.rs`) and its frozen copy (`settings/frozen.rs`) keep the old bottom underline on a focused text row, because two tests compare the live form with the frozen copy pixel for pixel; it goes when the single-page form is retired. The frozen copies are untouched on purpose (`settings/frozen.rs`; `settings/pages/frozen.rs` also exists): whether the colour picker's frozen copies keep the old bar was not checked here |  |  |  |
| K-range-fixture | **Fix a debug-only underflow in the TextArea range test fixture** when `many_ranges_give_what_each_single_range_gives` passes empty text to `many_ranges`. See the [verification notes](features/k-appmenu-textarea-context-menu.md#verification). |  |  |  |

## Small things applications asked for

Asked for by mdedit, except where a row says otherwise. All additive.

- **The scrollbar's mouse in the toolkit's other menus** (asked for by Claude Switch): the edit
  menus of `FieldInput` and `TextArea`, `MenuButton`, the breadcrumb's menus and the date
  picker's time list draw a scrollbar when they are taller than their room, and a press on it
  still acts on the row underneath. Wanted: `bar_press`, `pointer_with_bar` and `bar_release` in
  their own routes, as `Dropdown` has them — open.
- `Guarded::restore_engine` takes the manifest's bytes, so a caller fetches the manifest before the
  lock is tried: a repair while another copy holds the installation still makes that one request
  (found in mdedit#39's review). Wanted: a form that takes a fetch for the manifest and tries the
  lock first — open.
- `runs`' private `in_library` (`runs/seal.rs`), the test undo uses for an unsigned run's writes,
  is rebuilt by mdedit from `paths::comparable` and `same_path` to mark such runs before Undo is
  pressed (mdedit#42; its review noted the copy can drift). Wanted: export it, additively — open.
- `wipe_string` is `pub(crate)`, so mdedit wipes its typed API key with a copy of it (mdedit's
  `feat/p1-bars`). Wanted: make it public, additively — open.
- **A joined menu taller than the room under its control:** `Around::Clear`, the way the
  toolkit's drop-downs cut a menu to the room below its control and scroll it, is not public, so
  an app cannot hang a tall joined menu from its button. mdedit's main menu is drawn apart from
  its button in any window under about 830 px tall (1280 x 800 among them). Wanted: a public,
  additive way to place a joined menu cut to the room below its control, scrolling.
- **A submenu's copy when its parent changes:** the cascade would watch the parent for the
  submenu's blur, but an app that draws its popups one by one (mdedit's `draw_popup`) cannot
  use that, so mdedit hashes the parent's pixels where the submenu's blur reads them
  (`Popup::glass_over`) to know when to take a new copy. Wanted: a call that tells a frosted
  submenu its parent was drawn anew under it, without the app hashing pixels.
- **The opening frame of a frosted menu:** taking the copy costs 8.8 ms at scale 1.5 on a busy
  machine (4.0 ms at scale 1), over the 4 ms frame budget once per opening, in mdedit and
  mdview alike. Wanted: a cheaper first copy (a smaller blur source, or the copy taken off the
  frame that opens the menu), measured on a quiet machine first.
- **The info bar's action in a narrow window:** `InfoBar` keeps its action on the title row only
  while the title has `MIN_INLINE_TEXT` (160 px) beside it, so under about 440 px mdedit's AI
  bar grows to a second row (80 px). Wanted: an `inline_actions` option that lets the title
  shrink below 160 px (ellipsised) so the bar stays one row.

## Needs a person or a real machine

| Id | What | Size, risk | Builds on | Notes |
|---|---|---|---|---|
| X1 | **See the animations in a window.** mdmix runs the motion (the owner has seen it and likes it); still unseen: the spinner and bar on `cycle`, a caret on `blink`, a page switch cut short by a resize | S, medium | `docs/ANIMATION.md` |  |
| X2 | **Check the Linux reduced-motion reading on a real desktop.** KDE Plasma and GNOME: the three portal keys, the `SettingChanged` signal, the wake | S, low | `platform`, LINUX.md |  |
| AI1 | **Before release: run the real mdview and mdedit AppImages through the updater checks**, mounted and extract-and-run (the 2026-11-27 run in [LINUX.md](LINUX.md) used a stand-in image) | S, medium | LINUX.md, the apps' AppImages |  |
| MU2 | **See MU1 on a real Mac:** an app dragged from its `.dmg` to Applications, quarantined by a browser download and allowed in System Settings, updates and restarts; opened inside the `.dmg` and from Downloads it says to move it. Also: what macOS 13 and later does about "App Management" when one build of an ad-hoc signed app replaces another in `/Applications` |  |  |  |
| IB2 | The InfoBar's overflow menu has not been seen in a window; the specimens of F were chosen by the owner from rendered sheets |  |  |  |
| K3 | Native child windows moved between two monitors with different scales | S, low | `platform::child_window`, the `webview_child` example | The rest of K3 is done |

Beyond these, each feature note says what nobody has seen in a window.

## Parked

Not to be started until the owner, or an application, asks.

- **Accessibility and high contrast** (the owner: not for now): the rest of W8 (AT-SPI on Linux, NSAccessibility on macOS,
  Narrator never tried), K12 (text ranges, tree items, grids), TK5b (the palette query box's edit
  menu as UI Automation nodes), and `platform::system_high_contrast()` waiting up to 500 ms on
  Linux for the settings portal.
- **Caustica parity** (CA1 to CA16 but for the built CA8 and CA11): every row is a maybe, with the
  spike's measurements in [ROADMAP-DONE.md](ROADMAP-DONE.md#caustica-parity-maybe-owner-2026-11-29).
- **X6**, chord sequences and keymaps per context in `commands`: no application asks for it.

## Dropped on 2026-12-22

The applications settled these themselves. An id that is wanted again comes back as a new row.

| Id | What | Why |
|---|---|---|
| K2 | Popups in surfaces of their own above a native child | mdmail shows its pages as composition layers (`layers`, J1), so its menus and dialogs draw over the live page |
| K13 | A time-grid model for a calendar | mdmail has its own: lanes, quarter-hour snapping, move and resize |
| K6, K-j | A whole skin as data; skin shape tokens | mdmail has a token module of its own and removed its corner radius setting; mdfile drives its look from its own `Skin` |
| W11 | A truthful `Presented::ok` on Windows | mdmail asked for the documentation only, and that is [written](features/host-present-result.md#what-ok-cannot-see-on-windows). Comes back if an application traces a real flash to it |
| M6 | Decoding audio | mdplay is an interface for foobar2000, which decodes and plays |
| M1 on macOS | The media session on a Mac | mdplay leaves the media keys to foobar2000, and no application here plays on a Mac. Windows and Linux are built (`media_session`) |

## Decided by the owner

Decisions that still hold for what is built or open. The dated wording and the finished ones are
in [ROADMAP-DONE.md](ROADMAP-DONE.md#decided-by-the-owner-2026-11-24).

| Question | Answer |
|---|---|
| Reject partial vertical hinting (TS1) | 2026-11-26: use `skrifa = "=0.44.0"` directly in `mdshared-text` for pedantic glyph draws. Match the version already resolved for swash; do not add a second version. |
| Markdown viewing (X13) | 2026-11-26: “markdown viewing is useful for many apps. shared it is.” Move the page renderer into this toolkit. |
| JPEG and other decoders (F6, M5, F5) | `zune-jpeg =0.5.15`, pure Rust, behind the image module's decoder slot |
| Accessibility (W8) | AccessKit: `accesskit` + `accesskit_winit`, behind an opt-in feature `a11y` |
| WinRT for the media session (M1) and notifications (W7) | The `windows` crate at `=0.62.2` (already in `Cargo.lock` through fontique) with the WinRT features, behind opt-in features (`media-session`, `notify`); on macOS `objc2-media-player` and `objc2-user-notifications` 0.3 (the objc2 0.6 family); on Linux MPRIS and `org.freedesktop.Notifications` over zbus, which is there |
| Files and images on the clipboard (L9) | Hand-written formats, no new crate |
| The tray icon (W6) | Hand-written per system, no new crate: `Shell_NotifyIcon`, StatusNotifierItem over zbus, `NSStatusItem` through objc2-app-kit (the agent's choice; no dependency involved) |

F2 dirwatch: notify can silently miss events on Windows; the toolkit re-reads periodically and restarts the watch rather than wait for an upstream fix (owner, 2026-11-26).
