# Changes for applications

What changed in these crates that an application can see, newest first: one entry per pull
request (or direct commit) on `main`, by its merge commit. Read it from your pin's date to the
commit you are moving to, every time the pin moves ([PORTING.md, "Staying current"](PORTING.md#10-staying-current)).
The toolkit keeps every change additive ([../AGENTS.md, "Compatibility"](../AGENTS.md#compatibility)),
so a move compiles and behaves as before; this page is how you learn what you could now turn on,
what is going away, and what looks or acts differently anyway.

Each entry names the crate and says what an application gains, then tags it:

| Tag | Means |
|---|---|
| **[opt-in: ...]** | Something new you may turn on, and how (a Cargo feature, a builder method, a function). Nothing changes until you do. |
| **[deprecated: X, use Y]** | X still works and warns; move to Y. |
| **[behaviour change: ...]** | What changes for an application that does nothing: pixels, timing, a default, a refusal. Compare your screenshots across the move. |
| **[action: ...]** | What an application should do when its pin passes this commit. |
| **[platform: ...]** | The change is on these systems only. |

**Keeping it.** A pull request an application can see adds its entry at the top of
"Changes", under the merge's date, in the form above ([../AGENTS.md, "Commits"](../AGENTS.md#commits)).
Docs, CI, tests, refactors and catalogue pin records need none; such a pull request says "No
app-visible change" in its description. CI holds both: the `changes-entry` check fails a pull
request that changes a crate's code without either, and `check-app-docs.sh` fails when a
`#[deprecated]` function is missing from the deprecations table below or a Cargo feature from
[PORTING.md](PORTING.md#features)'s features table.

The history before this page existed (2026-11-12 to 2026-12-08, 461 commits) was written in
one pass from the merge commits, the commits inside each merge, the feature notes and the
public API's diffs. Entries marked "described broadly" were read from commit subjects only.

## Moving from an older pin: the short list

The changes most likely to matter to an application moving from the pins in use in early
December (the oldest, `7613c96` of 2026-11-29, and older). Each has its entry below.

1. **Deprecations** (all from 2026-11-28): `TextField::press`, `drag`, `select_word_at`
   (use `FieldInput`), `Palette::press`, `pointer_move` and `PlanScreen::press`, `pointer`
   (use the `pointer_*` routes). Nothing has been deprecated since.
2. **Looks that change on their own:** a focused text box draws an accent border with a 2 px
   inner glow instead of the bottom bar (`a8d9b294` #169); italic text in faces without an
   italic now slants (`eec430b5` #238); the Information InfoBar fill follows a non-default
   accent (`InfoFill::Fixed` to keep it); DirectWrite draws text on Windows by default
   (`MDSHARED_DIRECTWRITE=0` for the old frames); shadow strength scales exactly
   (`3059a833` #187), which changes only applications that set a scale below 1.
3. **Updating in place:** on Windows the running executable is replaced in one rename
   (`d8f73ab5` #310) and installations are locked per install: at launch, when
   `updater::installed_files(&app)` gives the files, make one `updater::Guarded::new(app,
   files)?` and use it for every updater call (`cd8436ef` #309). Linux AppImages are swapped atomically (`010ac7ed` #311); macOS
   bundles are checked, locked and swapped in one step, and `mdshared-app`'s
   `exchange-required` feature can demand the exchange. On Windows, executables built by
   `cargo` skip self-update (#168).
4. **Release builds ignore developer environment variables** (#115): the update manifest's,
   and `MDV_ENGINE` (the Markdown engine's path), unless the application calls
   `mdshared_app::updater::allow_manifest_env()` or
   `mdshared_md_render::engine::allow_engine_env()`.
5. **Native children on Windows:** the host's present order changed so a child entering or
   leaving its slot no longer shows old pixels (`ee4089cf` #215), with per-child opt-outs
   (`PresentOrder`, #239) and covers (#267, #270) after it. A `Config::background` window the
   host cannot keep in the background now fails to open (`bd6bda6c` #158).
6. **Keys:** the Menu key arrives as `Event::MenuKey`, not a nameless key (#192); an open
   `Dropdown` or `MenuButton` takes `MenuKey`, `Text` and `Preedit` (#194); in the stock
   `TextArea` edit menu, key repeats after a key chooses a row are swallowed, and an
   application routing its own events passes the repeat flag through
   `TextArea::key_with_repeat` (#289); the wheel turns the stock edit menus the right way
   (#289, #291).
7. **Secret fields wipe released text** from memory; turn secret mode on before giving the
   field the credential (#294, #304).
8. **Dependencies and refusals:** `notify` is pinned at `=9.0.0` (an application that names
   `notify` itself moves to 9 too, #132); `mdshared-fetch` refuses local addresses even through
   a proxy (#147); `mdshared-pty` refuses `%` in batch paths and no longer finds `.cmd` and
   `.bat` implicitly (#196); undo fully trusts only signed run records (#124).
9. **Two enums became `non_exhaustive`** after they shipped: `rail::Background` (#269) and
   `richtext::block::Affinity` and `Step` (#261). Only an application pinned between
   2026-12-04 and 2026-12-05 that matched them exhaustively needs a `_` arm.
10. **Worth turning on:** `host-shadow` (and `client-margin`) on Linux, `host-gtk` for
    WebKitGTK children, AppKit children (`register_appkit_child`),
    `Config::release_when_hidden`, `Config::file_drop_points`, the present reports
    (`App::presented`), and the newer widgets (combo, date picker, property grid, token field,
    rich text block, search, rail, timeline, treemap, stepper, popover, rich toasts).

## Cargo features

| Crate | Feature | Turns on | Optional deps it pulls | Platforms | Added in |
|---|---|---|---|---|---|
| mdshared-app | `default = ["full"]` | Everything below `full`. | | all | 33e94cac #50 (2026-11-26) |
| mdshared-app | `full` | The whole crate. With default features off only notes, wiki-links and their path helpers build (for parsing-only users such as the md engine). | `libc`, `notify` (=9.0.0, FSEvents on macOS), `windows-sys` | all | 33e94cac #50; dep list later changed by ffffe3e7 #63 and f29dd1fa #132 (notify 8 → 9) |
| mdshared-app | `exchange-required` | The macOS bundle updater must use `renamex_np(RENAME_SWAP)`; if the volume cannot exchange, install fails with the old bundle in place instead of falling back to two renames. Applies to `install`, `spawn_install`, `--install-update`. | none | macOS only (no effect elsewhere) | 010ac7ed #311 (2026-12-06) |
| mdshared-md-engine | `test-hooks` | `MDV_ENGINE_STALL` makes every engine job hang, for the engine's own tests and the renderer's ignored deadline test. Never in a shipping build. | none | all | 8f0c57aa #114 (2026-11-29) |
| mdshared-md-preview | `server` (default off) | The drawing loop (what mdview and an editor drawing the page itself need). | `mdshared-md-core`, `mdshared-md-render` | all | 33e94cac #50 (2026-11-26) |
| mdshared-ui | `client-margin` | The client-drawn shadow margin (any Wayland compositor, X11). Needs the patched winit and, in the app, the patched softbuffer (docs/LINUX.md). Off: stock winit, KWin's shadow protocol only. | `x11rb` | Linux | 4bd7dc84 (2026-11-14) |
| mdshared-ui | `recycle` | `platform::recycle`, `recycle_refusal`, `open_recycle_bin` (Recycle Bin / freedesktop trash). | On Windows `windows` =0.62.2, `windows-sys/Win32_Storage_FileSystem` | Windows, Linux, macOS (through the Finder) | 8614deac (2026-11-22) |
| mdshared-ui | `media-session` | `media_session::MediaSession`: SMTC on Windows, MPRIS on Linux. Off: `MediaSession::new` answers Unsupported (types still exist). | `windows` (WinRT) | Windows, Linux | 294d330a #9 (2026-11-25) |
| mdshared-ui | `notify` | `notify::Notifier`: Windows toasts under an AppUserModelID written to HKCU, Linux notification server over zbus. Off: `Notifier::new` answers Unsupported. | `windows` (+`Data_Xml_Dom`, `UI_Notifications`) | Windows, Linux | 294d330a #9 |
| mdshared-ui | `a11y` | `a11y::*` AccessKit tree from widget models; host serves it via `host::App::accessibility`. Tree builds everywhere; adapter serves UI Automation on Windows only. | `accesskit` =0.25.2, `accesskit_winit` =0.34.3 | tree all; served Windows only | 294d330a #9 |
| mdshared-ui | `host` | `host::run`: the winit loop and softbuffer present of one window, toolkit events, timers, native children, IME, etc. | `softbuffer` =0.4.8, `objc2-core-foundation`, `block2`, extra `objc2-app-kit` and `windows-sys` (Xps, Input_Ime) features | all (child windows: Windows WebView2, macOS AppKit, Linux X11 via `host-gtk`) | 294d330a #9; deps grown by 15ee7d75 #91 (child windows), 6c3f53f8 #96 (IME), 7392007c #305 (AppKit children) |
| mdshared-ui | `host-shadow` | Implies `host`. The host gives its window the Linux drop shadow and rounded corners: KWin protocol on KDE Wayland (square corners); with `client-margin` too, the client-drawn margin with rounded corners. Off: window opens exactly as before. | (via `host`) | Linux only; no change on Windows/macOS | 6aef65ec #327 (2026-12-08) |
| mdshared-ui | `host-gtk` | Implies `host`. `host::run_gtk`: GTK3 and the X11 host on one thread; needed for WebKitGTK children in X11/XWayland layout slots. | `gtk` =0.18.2, `x11-dl` =2.21.0, `x11rb` (+`dl-libxcb`) | Linux only | a86a6d11 #306 (2026-12-06) |
| mdshared-ui | `term` | `termview`: a terminal screen drawn into a rectangle over `mdshared-term`'s `Screen`. | `mdshared-term` | all | ac4e4e56 #35 (2026-11-26) |

No other crate (`mdshared-fetch`, `-highlight`, `-md-core`, `-md-engine-proto`, `-md-render`,
`-pty`, `-term`, `-text`) declares features.

## Deprecations

All in `mdshared-ui`; all deprecated on 2026-11-28, so an app at the old pin 7613c96 already
sees these warnings. Nothing has been deprecated since.

| Item | Replacement | Deprecated in |
|---|---|---|
| `textfield::TextField::press` | `textfield::FieldInput` (or `textfield::Pointer`): drag, double/triple click, edge scroll, edit menu | e59b2c2c #68 |
| `textfield::TextField::drag` | same | e59b2c2c #68 |
| `textfield::TextField::select_word_at` | same | e59b2c2c #68 |
| `palette::Palette::press` | `pointer_press`, `pointer_motion`, `pointer_release`, `secondary_press`, `key_with_menu` | 84c0fc8f #69 |
| `palette::Palette::pointer_move` | `pointer_motion` (with the rest of the set above) | 84c0fc8f #69 |
| `plan::PlanScreen::press` | `pointer_press`, `pointer_motion`, `pointer_release`, `secondary_press`, `key_with_menu` | 84c0fc8f #69 |
| `plan::PlanScreen::pointer` | `pointer_motion` (with the rest of the set above) | 84c0fc8f #69 |

Not `#[deprecated]` but superseded (old entry points kept): the updater's unguarded entry points
(`spawn_at_launch`, `spawn_install`, `install_and_restart`) by `updater::Guarded` (cd8436ef
#309); `Cascade::set_children_for`/`set_failed_for` path-only forms by the `ChildrenWanted` forms
(266a94c8 #263).

## Changes

### 2026-12-28

- `<merge>` **mdshared-ui** `host` opens several windows in one loop. `Cx::open_window(Config)` opens another at any time and answers its `WindowKey`, or an `OpenError` that leaves nothing behind; `Cx::window_key` says which window a call is about, `Cx::with_window` reaches another, `Cx::close_window` closes one, and `Proxy::send_to` sends a worker's message to one window (dropped when it has closed). A window can be owned (`Config::owned_by`) or modal (`Config::modal_to`: its owner takes no input, Escape arrives as `CloseRequested`), and has `open_at`, `resizable`, `activate`, `escape_closes` and `window_icon`. `App::window_closed` tells of each that closed, and `App::last_window_closed` decides what the last one means: by default the end. **[opt-in: `Cx::open_window`]** An application with one window compiles and behaves as before. **[behaviour change: when the system, not the application, destroys the only window, the application now ends unless it writes `last_window_closed`; before, its loop went on without a window]** A program with one window is about 95 KB larger in a release build, and its first frame takes as long as before. A window without the outer sizing frame (one of a fixed size) that `place::set` or `Cx::restore_place` moves to a monitor of another scale now has the size and place asked for; before, winit's own scaling was left on top. **[behaviour change: Windows, only where it landed wrong]** A window kept in the background (`Config::background`) is not activated by a maximize, a restore or a show of the host's own any more, also when the program's other window has the keyboard. **[behaviour change: Windows, only with `Config::background`]** **[action: an application that opens a second window keeps its state per `WindowKey`, answers `CloseRequested` with `cx.close_window(cx.window_key())` instead of `cx.exit()`, and, if it hands over second launches, listens on `cx.app_window()`; its named timers belong to the window they were set in and go with it ([PORTING.md, "Time and threads"](PORTING.md#time-and-threads))]** The GTK hosts keep to one window at a time. **[platform: run on Windows; on Linux only the tests that open no window were run; macOS is only type-checked]** [Feature note](features/w1b-several-windows.md).

### 2026-12-25

- `<merge>` **mdshared-ui** The scrollbar of a long menu takes the mouse. It was drawn, but a press on it chose the row underneath. A `Dropdown`, a `ComboBox`, `settings::Form`, `settings::pages::Form` and a hosted `FolderPickerInput` do it by themselves: the thumb is dragged (also off the list), the track pages, no row is lit or chosen under the bar, and `cancel` lets go. From the press on a bar until its release or `cancel` nothing else lights up or gets the release, also when the list closes, is covered or is built again meanwhile. **[behaviour change: a press on the scrollbar of an open list scrolls it and no longer chooses a row]** A held track also repeats when the application wakes for it. The forms use their `text_scroll_deadline` and `tick_text_scroll`, and `ComboBox::on_timer` does it too. **[action: with a `Dropdown`, pass the host's timers to the new `Dropdown::on_timer`, or, without the host, wake at `bar_deadline` and call `bar_tick`; else the track pages once a press]** A `Menu` and a `Cascade` stay as they were until the application gives them the events. **[opt-in: `bar_press` before the click, `pointer_with_bar` in place of `pointer`, `bar_release` on every left release, and `press::LetGo` (`let_go`, the same as `bar_cancel`) on a lost press; `Cascade::deadline` and `tick` then include the repeat, a `Menu` has `bar_deadline` and `bar_tick`]** `Dropdown::press_at` and `ComboBox::press_at` take the event's time. While the pointer is on the bar it is drawn wide and no row is lit, so Enter closes a drop-down unchanged. In a menu with a filter field, Enter after the bar was pressed or scrolled the rows chooses nothing until a row is lit again or the query changes. **[behaviour change: Enter, and Space where it chooses, no longer choose a row that the wheel scrolled out of view, also in an application that does not use the bar's events: in a `Dropdown`, a `ComboBox`, a list of a settings form and a `Cascade` without a filter the first press brings the lit row back into view and the next chooses it, and in a menu with a filter field it does nothing; a folder picker still chooses its selection]** `ComboBox::route_pointer` and `ComboBox::route_wheel` are new, as `Dropdown` has them; `Menu::route_pointer` through `ComboBox::menu_mut` drags the thumb too. **[behaviour change: in every menu with a filter field, also one that does not use the bar's events, a query that changes takes the list to its top, as a folder picker's always did; before, a list the wheel had moved stayed there and Enter chose a first match out of view]** After the pointer was on the bar, Up and Down in a `Dropdown`, a `ComboBox` and the lists of both settings forms go on where the list is. **[action: call `cancel` on lost focus, or a held thumb is still held after Alt+Tab; with a `FolderPickerInput`, keep giving the next left release to `take_dismiss_release` after the cascade closed by a key too]** `list_scrollbar` on both settings forms gives the track and thumb of the open list. **[opt-in: `pointer_leave` on both settings forms when the pointer leaves the window, or the bar stays drawn wide; `Menu::scroll_to` for a menu built again in place of an open one]** The rule for applications is [PORTING.md](PORTING.md#4-the-rules-every-application-keeps)'s 14.

### 2026-12-22

- `<merge>` **mdshared-md-engine** ends at once on Windows when a picture needs more memory than its limit or nests too deep. Windows Error Reporting used to hold the ended engine for about 3 s, and the renderer tries such a picture twice, so its placeholder came after about 7 s; it now comes in well under a second. The Windows event log no longer has an entry for an engine that crashed, and no crash dump is written. **[behaviour change: a faster placeholder]** **[platform: Windows]**

- `7c1c86b0` #425 **mdshared-md-engine** draws SVG with stock `resvg` 0.51.0 instead of a patched copy of 0.47.0. Blurs are faster: a 1000 px picture blurred by 10 took 8 ms instead of 56, a 4800 px one blurred by 1 took 235 ms instead of 5.9 s (Windows, one machine). An SVG with a `width` and a `viewBox` but no `height` (or the other way round) now keeps the proportions of its `viewBox`. Mermaid diagrams, formulas and the approved pages look the same. Other SVG pictures can look different where 0.47 was wrong, for example: centred text with `textLength`, which badges in the shields.io style use (their labels move slightly), `transform` on the root `<svg>`, `transform` and `opacity` on a nested one, sizes in percent on a `<use>` of a `<symbol>`, the position and size of a `<symbol>`, `href` beside `xlink:href`, the direction of arrowheads on some curves, `pathLength` with dashes, patterns with fractional tiles (drawn about five times slower), `gradientTransform` taken through `href`, `linearRGB` gradients and masks, blurs in rotated groups, `feDisplacementMap`, `color="currentColor"`, a `<style>` with XML comments, and end-anchored text with `dx`. The engine program is about 0.9 MB larger. The library's functions take the crate's own `Options` (from `options()`, or `Options::default()` for no fonts) instead of `usvg::Options`, which changed in `resvg`; no application known here calls them. The protocol and the `mdview-engine` program's arguments are unchanged. **[behaviour change: faster blurs, corrected drawing of some SVG pictures, the size of an SVG with one side given]** **[action: only code that calls the `mdshared_md_engine` library passes `&options()`]**

- `6f127c5a` #424 **mdshared-term**, **mdshared-ui** The terminal keeps what joins a character: combining accents, vowel signs, variation selectors, skin tones and emoji joined by a zero-width joiner. They used to be dropped or shown as separate emoji. They are drawn on their character, copied with it and in `Line::text` and `Screen::row_text`; `Cell::ch` is still the first `char`, and the new `Line::marks(col)` gives the rest. Widths now come from the Unicode data (`unicode-width` 0.2.3, a new dependency) instead of a small table, so about 15,500 rarer characters take another number of cells, and a character asked for in its emoji form (`U+FE0F`) takes two. **[behaviour change: joined characters are kept, some widths differ]** **[action: code that builds text from `Cell::ch` cell by cell, a search for instance, appends `Line::marks(col)`; a list of columns kept beside that text needs an entry for each `char` of the marks too]** [Feature note](features/t4-terminal-clusters.md).

- `66cfc247` #423 **mdshared-ui** `platform::recycle` no longer uses the `trash` crate, whose repository is archived; its functions keep their signatures. Windows makes the same recycle-only call to the shell as before, so a file the bin does not take still stays where it is, and the usual reasons now read as plain words ("another program has the file open"). Linux moves the file into the home's Trash itself: a file that shares the home's drive but not its mount (a bind mount) no longer goes to a Trash folder on that mount. `recycle_refusal` still has nothing against such a file; `recycle` then fails, says that the Trash is on another drive or mount, and leaves the file where it was. A Trash whose `files` folder is on another mount fails the same way, where the file used to be copied there. When a network drive answers a move with an error that leaves open whether it took place, nothing is removed and the error says to look in the Trash; an empty file may stay there. A mount whose name is not UTF-8 no longer stops it, and a relative `XDG_DATA_HOME` is ignored, as the specification asks. macOS asks the Finder, as before. **[behaviour change: the texts of errors; bind mounts on Linux]** **[action: an application that compares the text of a `recycle` error updates it]**

- `fb40e401` #422 **mdshared-app** SHA-256 and HMAC-SHA-256 come from the `sha2` and `hmac` crates instead of code written here. `update::{Sha256, sha256_hex, verify_sha256, verify_sha256_file}` keep their signatures and give the same digests, so update manifests, signed run records and the single-instance handshake work with what older versions wrote; hashing a large file is faster. New dependencies: `sha2` 0.11.3 and `hmac` 0.13.0, only with the default feature `full`. **[behaviour change: faster hashing, two new dependencies]** **[action: when your `Cargo.lock` holds an older `sha2` 0.11.x or `hmac` 0.13.x, run `cargo update -p sha2 -p hmac` after moving the pin (name only those it holds, and write `sha2@<the old version>` when it holds a 0.10 too); an exact `=0.11.x` or `=0.13.x` of your own must name the same version. `sha2` 0.10 and `hmac` 0.12 can stay]**

- `0c39faaa` #420 **mdshared-ui** With `settings::Form::category_pages`, the first page no longer shows its group's heading above its rows. The category list names the page already, and the other pages never showed theirs. The heading had appeared with #312 (`feabf120`). A form whose first rows have no group keeps the heading, to part them from the group. **[behaviour change: one heading less on the first page; the rows under it move up]**

- `db23f847` #419 **mdshared-app** builds on Windows in a crate that does not also depend on
  `mdshared-ui`. Since `volumes` (`ffb3d49a`, 2026-12-14) it failed there with unresolved
  `windows-sys` imports. **[behaviour change: fix, build only]** **[platform: Windows]**

- `4d3c24cf` #402 **mdshared-app** `fmt::natural_cmp` compares numbered names without allocating
  temporary strings and keeps the same sort order. **[behaviour change: faster name comparisons]**

- `eb679982` #415 **mdshared-ui** No small square beside the active tab any more. `chrome::draw_tab` (and `_with`, `_animated`) used to paint the title row's flat colour, opaque, into the 8 px corner on each side of the active tab. It showed as a square between two tabs on a title row marked with `Cx::frost` before its tabs are drawn (Mica on Windows), and cut a notch out of the hover fill of the tab to its left. Now only the curve itself is drawn and the row stays as it is inside it. The lowest pixels of the active tab's sides are the tab's full colour too. On a flat row with no tab hovered nothing else changes with the default `Metrics`; a `tab_radius` above half of `title_h` is no longer cut down for the top corners, and with a small `tab_top_inset` the tab's bottom is square at any radius. **[behaviour change: fix, pixels beside the active tab]** **[action: an application that passes `TabStyle::with_row_fill` only because its strip has another background can drop the call; with it the corner is still painted]**

- `dad73686` #414 **mdshared-ui**, **mdshared-text**, **mdshared-md-render**, **mdshared-md-core** Dependency updates: `trash` 5.4.2, `zune-jpeg` 0.5.17, `swash` 0.2.11, `unicode-segmentation` 1.14.0, `accesskit_winit` 0.34.3 and `memchr` 2.8.4. On Windows, `platform::recycle` can no longer remove a file for good when the Recycle Bin turns out not to take it: the file stays where it is and the error says why. Some JPEGs with damaged data now show what could be read, where they used to be refused. The caret steps over characters as Unicode 18 divides them. **[behaviour change: recycling, damaged JPEGs, new Unicode data]** **[action: an application that pins one of these crates itself with `=` moves to the same version]**

### 2026-12-17

- `1641f1e3` #410 **mdshared-md-render** A list item with nothing in it (`3.` alone, or `2.` at the end of a list being typed) takes the line its number or bullet is drawn on. It used to add no height, so the list ended above the foot of its last marker and whatever was sized by the page or the block (a bubble, a clip) cut the marker off. Items with text lay out as before. **[behaviour change: an empty list item is one line taller]**

- `c6d34ee0` #409 **mdshared-ui** An action row of the settings form can be a form's footer: a secondary Cancel and the primary commit (Save, Create) side by side at the row's right, Cancel first, both Tab stops; no overflow slot is held and no pill drawn. When the two do not fit beside each other they stack (commit above Cancel) in a row tall enough for two, else keep one line and cut the commit's caption, which `Form::footer_fits(id)` reports so the application can shorten it. A Cancel press comes back as the new `Slot::Cancel`. **[opt-in: `RowControls::footer(cancel, commit)`, `Form::footer_fits`, `Slot::Cancel`]**

- `dab899e3` #408 **mdshared-ui** The inline settings page (`settings::Form::inline`) takes five more sizes from its `Style`: the controls' height, a switch's width and height (its knob scales), a least height for rows with a control, the face and size of the row labels, and a text box's width. All are off in `Style::CLASSIC`, and a dialog ignores them. **[opt-in: `Style::{control_h, switch_size, row_min_h, label_face, text_w}`]** [Feature note](features/kset-size-knobs.md).

### 2026-12-16

- `32a97446` #407 **mdshared-md-engine** Large SVG Gaussian blurs process adjacent pixels together. **[behaviour change: blurred images may now finish before the same deadline instead of showing a placeholder]**

- `10ddb7b3` #406 **mdshared-ui** `glyph::GEAR` is a six-tooth cog around a round bore, drawn on the 16 px stroke grid, in place of the ring with eight ticks that looked like a sun. **[behaviour change: the settings icon looks different wherever `GEAR` is drawn]**

- `1e060a6a` #405 **mdshared-ui** Scrolling charts keep backdrop marks, render subpixel lines with the normal painter and reject older points in a zero-span plot. **[behaviour change: thin lines and backdrop alpha]**

- `cd26abfc` #404 **mdshared-ui** Draw a scrolling line from regularly sampled values, with gaps and motion paced by the distance on screen. **[opt-in: `live_chart::Plot`, `draw_line` and `Scroll`]**

### 2026-12-15

- `cd17c64e` #400 **mdshared-app** Browse large folders with lossless OS names, link and
  placeholder flags, early rows and a worker-sorted snapshot. Large lists are
  released off the window thread. Handle `WouldBlock` on disposal or view queue
  saturation and cancel superseded `ViewJob`s. **[opt-in: `dirlist::CompactRead::start` with
  `CompactView`, `BatchOptions` and `StreamHooks`]** [Feature note](features/f1b-dirlist-compact.md).
- `cc35fe68` #399 **mdshared-ui** Lists can select rows by dragging from empty space, scroll at the
  edges and preview the result. Table headers can restore a column by double click or resize
  it with Shift+Left/Right. **[opt-in: `select::Marquee` and `draw_marquee`,
  `Table::with_deferred_resize(true)` for flex on the last shown column after the first
  resize (`false` keeps the ordinary flex policy), `reset_edge` and `resize_key`]**
  [Feature note](features/l22-marquee.md).
- `77610a8a` #398 **mdshared-ui** Six file manager icons, appended to `glyph::ALL`. **[opt-in: pass `glyph::{HOME, NEW_FOLDER, USB, GRID_VIEW, TREE_VIEW, TERMINAL}` to `Painter::icon`]** [File manager glyphs](features/mdfile-glyphs.md).

### 2026-12-14

- `227f3b1d` #393 **mdshared-ui** keeps the invisible system sizing frame of undecorated Windows
  `host` windows outside the left, right and bottom edges (`WM_NCCALCSIZE` at the window's DPI, top flush so
  Windows 11 snap layouts still work; `WM_GETDPISCALEDSIZE`, `WM_DPICHANGED`,
  `WM_WINDOWPOSCHANGING` and `WM_GETMINMAXINFO` adjusted so cross-DPI moves,
  `Window::request_inner_size`, and `set_min/max_inner_size` preserve exact client sizes;
  `Event::Moved`, `place` and `window_state` preserving the client rectangle
  `ClientToScreen` + `GetClientRect` at the target monitor's DPI without drift), so scrollbars
  along the right and bottom edges keep the pointer instead of losing 8 px to the in-client resize
  band; restored Linux `client-margin` windows likewise resize on their outer shadow margin alone
  (tiled X11 keeps the in-client band while its outer input band is zeroed). Added
  `window::ResizeBand` (`ALL`, `TOP_ONLY`, `OUTSIDE_ONLY`), `window::enable_outer_resize`,
  `window::has_outer_resize`, `Cx::add_no_resize`, `Cx::add_no_resize_bars`, and
  `ScrollArea::bar_tracks` (`window::EDGE` and `window::edge_at` are unchanged).
  On Windows, `place::set` checks the actual client rectangle after the move and reapplies the
  requested rectangle if winit's DPI resize moved or resized it. Winit's inner-size requests
  still receive the frame adjustment during a modal move or resize. The adjustment identifies
  winit's size-only requests by their `SetWindowPos` flags, which native callers can also use.
  Native integrations supplying dimensions that include the frame should wrap their synchronous
  `SetWindowPos` call in `snap::with_framed_resize` on the window's event-loop thread.
  **[behaviour change: restored `host` windows resize from outside the left, right and bottom
  edges on Windows (top stays an 8 px in-client band) and outside all four edges on restored Linux
  `client-margin`, freeing edge scrollbars]**
  **[opt-in: `Cx::add_no_resize`, `Cx::add_no_resize_bars`, `ScrollArea::bar_tracks`,
  `window::enable_outer_resize`, `snap::with_framed_resize`]**
  **[platform: Windows, Linux `client-margin`]**
  The Windows hidden-window regression passed with simulated DPI and modal-loop messages and a
  native resize. Physical cross-monitor moves and the on-screen resize band were unverified.
- `9e0e0f52` #392 **mdshared-app** `dirlist::FolderRead` can stream usable entry batches (bounded by entry
  count, a best-effort time slice checked between filesystem reads, and bounded pending-batch
  backpressure with coalesced wakes) and mid-read errors while reading a folder, tagged with a
  unique `ReadId` so callers can drop events from superseded reads, followed by
  `ReadEvent::Complete` once the full listing is ready for `take` / `take_checked`. Callers
  that wrap worker-thread blocking OS calls (such as per-server concurrency permits or
  `CancelSynchronousIo` thread registration) can supply a worker-scoped RAII guard via
  `StreamHooks::on_worker_start`. **[opt-in: `FolderRead::start_streaming(dir, BatchOptions,
  wake)`, `FolderRead::start_streaming_with(dir, BatchOptions, wake, StreamHooks)` and
  `FolderRead::take_events`]** [Feature note](features/f1b-dirlist-stream-batches.md).
- `9bf2a01d` #391 **mdshared-ui** Leave the host window free for an application's own OLE drop target
  and skip winit's `OleInitialize` call at window creation. The default is unchanged.
  **[opt-in: `host::Config::new(title).winit_drop_target(false)`]** **[platform: Windows]**
  [Feature note](features/host-winit-drop-target.md).
- `5025d6f8` #394 **mdshared-ui** Chrome (title row, tabs, command bar, caption buttons) and side panes accept
  caller-supplied sizes and corner radii through `chrome::Metrics` and `pane::Metrics` (both
  constructible from `tokens::Sizes` via `from_sizes` / `with_sizes`), and tabs accept per-tab
  placement (`y`), icon, close-button visibility and fills through `chrome::TabStyle` (roadmap CS5).
  Existing constants and functions are unchanged and delegate with defaults.
  **[opt-in: `chrome::Metrics`, `chrome::TabStyle`, `pane::Metrics`, and `*_with` functions]**
  [Feature note](features/cs5-chrome-pane-metrics.md).
- `53d40202` #395 **mdshared-ui** New breadcrumb path bar module (`breadcrumb::PathBar`) with generic
  `(label, key)` segments, per-segment hit rects for drop targets, generation-tracked (`RequestId`)
  asynchronous chevron menus, middle collapse (`"…"`) or horizontal scroll with whole-segment
  resting alignment and keyboard-reachable leading/trailing overflow indicators,
  `with_fit_content` space reporting for adjacent controls, optional Up and Star buttons (off by
  default), `menu_key`/`edit_menu_key`, `layout_mut`/`layout_with_mut` and `reconcile`, unified
  `Sizes` via `with_sizes`, inline `TextField`/`FieldInput` editing (`set_field_text`, IME preedit
  handling, query-and-generation-tracked async completions), an explicit extra row and message
  line, `a11y` nodes + `activate_a11y` (including `FieldInput` edit-menu cascade), and
  `glyph::{STAR, ARROW_UP}`.
  **[opt-in: `mdshared_ui::breadcrumb::PathBar`]**
  [Feature note](features/l6-breadcrumb-pathbar.md).
- `75cf508e` #396 **mdshared-app** adds the `volumes` module (roadmap F4) for mounted drives and volumes: fast local
  enumeration (`enumerate_fast`), bounded first-frame cache format (`encode_cache`/`decode_cache`,
  `write_cache`/`read_cache`, `seed_from_cache`, capped at 256 entries / 256 KiB), process-wide
  bounded & deduplicated deadline worker probes (`VolumeProbe`, `PathVolumeQuery`, with a local
  reserve so dead network or optical drives report `ProbeStatus::NotResponding` without blocking
  or starving local drives; Windows volume GUID paths and `WNetGetConnectionW` UNC targets), and
  opt-in non-blocking arrival/removal notifications (`VolumeWatcher`, never started implicitly;
  reports background init failure via `VolumeEvent::WatcherFailed`). **[opt-in:
  `mdshared_app::volumes` (requires default `full` feature)]** [Feature note](features/f4-volumes.md).

- **mdshared-ui**. Frosted menus can show pointer hover with just the usual fading fill. Keyboard
  highlights retain the low-contrast cue. **[opt-in: `Glass::with_pointer_hover_fill_only()`]**
  [Feature note](features/menu-glass-pointer-hover.md).

- `6f5532b2` #387 **mdshared-app** batches carry-enabled Move transfers whose reviewed links need
  no edit. Signed-v1 Undo preview resolves link dependency paths once and follows them
  without repeatedly probing the remaining notes. [Library and run writes](features/release-library-run-writes.md).

### 2026-12-13

- `6f5532b2` #387 **mdshared-app** verifies transferred copies against their destination receipts
  and batches plain Undo transfers in groups with link edits. Signed v1 preview and Undo keep
  link-dependent notes and return the independent ones. **[behaviour change: moving many run
  histories can temporarily report busy to other run writers]** [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** checkpoints ordinary same-volume Undo transfers in batches and
  keeps signed v1 notes in place if returning them would break a link to or from a kept note.
  Moves reserve the account lock before individual handles can exhaust a 256-descriptor limit.
  Parts Undo skips oversized loose root notes, and a busy Parts cut can retry without a saved
  outcome blocking it. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** batches checkpoints for ordinary note moves through the original
  writer. The original Undo preserves unrelated edits in stationary groups and can return
  unaffected notes from signed v1 moves with link carry. Split Undo skips oversized loose root
  notes as before. **[behaviour change: large moves may temporarily report a busy target to any
  other coordinated writer]** [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** restores signed v1 Undo for the existing move callers and cross-volume
  moves for legacy adapters that delegate to the toolkit's file creator. Move checkpoints protect
  the original gate's staged writes, sync renamed directories on Unix, and reserve for 2,000-note
  groups. Use `tree::listing_resolved` for ownership checks that must see differently named aliases.
  [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** binds unsigned v1 Undo to the ordered file pairs and exact rewrites
  shown in review. Display `LegacyMoveApproval::edits` with the resolved paths before confirming.
  Loose root-level notes and byte-preserving moves remain eligible. Whole-library Undo that would
  rewrite a stationary group leaves the files for manual recovery. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** derives unsigned v1 link edits from the reviewed move mapping.
  Unsigned library moves require a user-chosen return folder, and signed recovery pins the
  resolved locations across restarts. Ordinary Undo preparation leaves unsigned file review
  to a worker. Ambiguous paths, duplicate identities and unrelated line edits require manual
  recovery. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** can adopt completed unsigned v1 moves from released mdedit
  and mdview after explicit file review. Undo checks completed transfer receipts, finishes
  folder-only recovery after a restart, and respects existing case-distinct link targets.
  Manual v1 review lists each affected full path pair. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** proves the original names of untouched imports during Undo,
  reserves only import paths needed for link checks, and detects missing mixed-case targets.
  Folder-only Undo can remove a proved empty folder while keeping unowned ones. A legacy
  copy retry syncs the survivor's physical ancestry, and signed v1 case-only moves receive a
  manual-recovery report. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** preserves never-started forward rows across an interrupted
  Undo and returns proved files from unowned directories while keeping the directories.
  Undo checks directory setup and links to and from imports before transferring files.
  Moves refuse case-only paths, and legacy cross-volume cleanup keeps the source on an
  ancestor sync failure. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** requires the complete Undo selection to be ready before
  transferring any file. A refusal reports the blocking paths and keeps the existing journal
  for retry. Interrupted Undo can resume from authenticated files already home.
  Move setup retries pending directory syncs, and copy retirement syncs the surviving file
  and directory. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** finishes partial Undo listings on retry, preserves working
  links in notes kept by a link-carry move, and verifies expanded notes from signed v1 journals.
  Move setup reports the published journal if its first directory sync fails and checks
  resolved containment with exact canonical spelling. Paired cross-volume history requires
  receipt-capable disk hooks. [Library and run writes](features/release-library-run-writes.md).

- `6f5532b2` #387 **mdshared-app** stops moves on a checkpoint sync error, flushes a surviving copy's
  full ancestry before retiring its source, and requires receipt-capable adapters for
  cross-volume group moves and link carry. Undo restores only recorded note link
  occurrences, verifies expanded notes within the signed size, and keeps a referring
  note when its linked target cannot return. **[action: carry forward the kept paths and
  checkpoint errors in the move report]** [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** binds move reservations to the parent paths checked for containment
  and requires copy persistence before retiring a source. Undo keeps digest-only legacy
  copies, reports unproved folders and staging directories, and verifies the original note
  digest after reversing recorded links. **[behaviour change: signed v1 recovery requires
  the approval API]** **[action: migrate v1 review and confirmation together]**
  [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** checks both copies with the Undo gate, rechecks reserved parents at
  transfer and rollback, and reports missing groups and unproved directories.
  **[opt-in: `review_legacy_move_with_approval`, `undo_legacy_with_approval` and
  `Files::create_move_dir_with_receipt`]** **[action: retain the v1 review token and use
  receipt-bearing hooks on the checked move entry points]**
  [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** checks group and target ownership before Undo transfers files. Signed
  version 1 moves can be reviewed, and exact matches can be undone. **[opt-in:
  `moves::review_legacy_move`, `moves::recoverable_move_folders`, `Expected::for_body` and
  the proof-aware `moves::Files` hooks]** **[action: migrate custom move adapters and show
  recovery conflicts]** [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** uses signed version 3 move journals with file ownership evidence and room
  for both directions. A conflict keeps files when the surviving copy or an interrupted edit
  cannot be proved. **[opt-in: `moves::write_with_locking`, `moves::undo_with_revision`,
  staged move gate publication, and `files::replace_coordinated`]**
  [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** keeps the last library reference check and note disposal under the
  same lock, protects listings through aliases, and checks staged rewrites, restores and parts
  receipts before publication. Move and Undo keep durable transfer progress and rewrite digests.
  **[opt-in: coordinated order, note and opened-log writes, exact record revision tokens,
  and checked group snapshots for move preflight]** **[action: adopt the coordinated entry points
  in both applications]** [Library and run writes](features/release-library-run-writes.md).

- **`mdshared-app`** adds one library lock that order, opened-log, and group writers can share.
  Run checkpoints and recovery confirmations can compare the reviewed revision under their
  run lock. Rewrites and parts cuts check the source before publishing, verified unlink checks
  the decoded body, and file moves refuse incomplete listings. **[behaviour change: a busy
  library or stale revision can refuse a write]** **[opt-in: `LibraryLock::try_acquire`,
  `move_listing`, revision-aware recovery and checkpoints, and exact parts parsing]**
  **[action: adopt the new entry points when moving the application pin]**
  [Library and run writes](features/release-library-run-writes.md).
- `mdshared-md-preview` keeps the Visual Edit gap on deferred replies and the last source line on a legacy preview clear. Oversized clipboard replies fall back to plain text within the packet limit. [behaviour change: the old editor keeps the gap and the source scroll position, and remains connected after a large copy] [Picture decoding and drawing limits](features/r2-picture-panics.md)

- `mdshared-md-preview` keeps the legacy version 7 send limit until the reader advertises support for full 8K packets. Selection and clipboard fields that do not fit the frame arrive in follow-up replies with zero answers. `Update::page_line()` excludes empty frames from source scrolling. [opt-in: call `wire::advertise_full_frames` on the pipe before the first request] [mdedit pin-move steps and audit](features/r2-picture-panics.md#mdedit-pin-move)

- `mdshared-md-preview` adds `Update::apply_owned` to move validated whole-frame pixels into the display. A failed frame apply hides the old pixels. An exact repeated `Request::View` gets one replay of an unchanged frame, and both ends of the pipe allow an 8K frame with its fixed metadata. [opt-in: use `Update::apply_owned` and a one-retry client failure path] [behaviour change: borrowed apply blanks on failure, and requests that only match after clamping receive an acknowledgement] [action: update the preview reader with the server for maximum-size packets] [mdedit pin-move steps and audit](features/r2-picture-panics.md#mdedit-pin-move)

- `mdshared-md-preview` answers a repeated `Request::View` with the whole cached frame when the viewport is unchanged. An editor whose display buffer could not accept a frame can recover with its existing retry. [behaviour change: repeating the pane request asks for all pixels] [Picture decoding and drawing limits](features/r2-picture-panics.md)

- `mdshared-md-preview` reserves receiver pixel buffers and clears the displayed preview if a new frame cannot be published. `mdshared-md-render` keeps the decoded still if borrowed animation bytes cannot be copied. `mdshared-text` checks sparse CBDT lookups and retains byte-aligned colour strikes. `mdshared-ui` reuses source rows and counts exact rounding work when choosing the filter order. [behaviour change: allocation failures and incompatible sparse strikes use the empty preview, still frame or glyph fallback] [Picture decoding and drawing limits](features/r2-picture-panics.md)

- `mdshared-ui`, `mdshared-text`, `mdshared-md-render` and `mdshared-md-preview` reduce repeated picture sampling, check the selected colour glyph strike, reuse encoded animation buffers, and stream pixels over the preview pipe. [behaviour change: a failed preview pixel copy is retried as a whole frame, and a failed scroll band allocation repaints the retained viewport] [Picture decoding and drawing limits](features/r2-picture-panics.md)

- `mdshared-text`, `mdshared-md-render`, `mdshared-ui` and `mdshared-app` check picture headers and buffer sizes before allocation, filter pictures in bounded strips, and refuse special files in thumbnail reads. [opt-in: `Bitmap::try_new`, `Image::scaled_with_limits`, `Image::scaled_to_fit_with_limits`, `paths::open_regular`] [behaviour change: malformed or over-budget inputs take the existing failure or placeholder path] [Picture decoding and drawing limits](features/r2-picture-panics.md)

### 2026-12-12

- `fix/theme-stroke-cache` **mdshared-ui**. **[behaviour change: opt-in theme styles]** Settled tick strokes share coverage across colours and nearby fractional offsets, with bounded eviction. Outlined ticks too small for their stroke skip the outline. A fully transparent popup dismisses on a pointer press, and cascade routing follows the visible submenu. Disabled selected chips and pill tabs keep the system highlight colours in high contrast.

- `feat/opt-in-theme-styles` **mdshared-ui**. **[opt-in: `controls::surface`, `Painter::soft_shadow_tinted`, `button::draw_styled`, `chip::draw_choice`, `segments::{draw_tabs_styled, styled_tabs_damage}`, `field::{draw_frame, draw_styled}`, `dropdown::{draw_dropdown_styled, draw_dropdown_menu_styled}`, `check::draw_tick_styled`, `checkbox::draw_styled`, `toggle::draw_toggle_styled`, `Menu::draw_in_theme_motion`]** Choose control radii with matching button outlines, selectable chip and tab shapes, outlined or soft-filled fields, ticks with cached settled strokes, filled switches, press feedback, popup motion with matching pointer hits, and soft depth with damage bounds for pill-tab shadows. [Theme styles and the Sprawl option map](features/opt-in-theme-styles.md).

- **Per-part keep in File its parts** (mdshared-app).
  **[opt-in: `Plan::set_part_kept`, `start_parts_with_kept`]** lets a filed part keep its
  original lines and records the copied source ranges.
- **mdshared-app**, **mdshared-md-render**. Release review: bounded library reads, three
  write races, and a floated picture's link.
  **[opt-in: `library::read_text_bounded(path)`]** reads one library file's text for a writer:
  at most `library::MAX_FILE_BYTES` of it, whatever its length says, as `(text, had a UTF-8
  byte order mark)`; a larger file, a UTF-16 one and one that is not UTF-8 are errors
  (`library::ReadTextError`), never text with letters replaced. Use it in place of an
  application's own unbounded read of a library file. **[opt-in: `files::read_bounded(path,
  max)`]** is the same read for any file, as bytes (`io::ErrorKind::FileTooLarge` past the
  limit). **[opt-in: `Order::write_merged(dir, &read)`]** writes to `library.ini` only what
  the caller changed since `read` (the order it last read or wrote) onto the file as it is
  now, and gives the order written, to keep as the next `read`; `Order::merged` is the rule.
  `Order::write` is unchanged and still writes its value whole over a sort or a group order
  another application wrote since. **[action: an application that shares a library folder
  with another writes `library.ini` with `write_merged`]**.
  **[behaviour change: `library::put::put_note` refuses a library file larger than
  `MAX_FILE_BYTES` and a note that would make the file larger than that
  (`PutError::Io`, the words say which), where it read the file whole and wrote it; a file
  that was not there is made new and never written over one another program made at the last
  instant (`PutError::Changed`)]**. `library.ini` and `opened.ini` are read through the same
  limit before they are rewritten (no change in what is refused).
  **[behaviour change: `DocumentRenderer::hit_test` on a floated picture gives the link around
  that picture; of two floated pictures written one after the other, the second gave the
  first one's link, or none]**.
- **mdshared-app**. Run undo, second round of the review of mdedit #63.
  **[opt-in: `Record::write_parts_source`]** saves a parts run's outcome, cuts the source
  and closes the record under one run lock, so no undo can run between them; it replaces
  `save_parts_outcome` + the application's source write + `close`. That old path still
  compiles and runs but **stays unsafe against a concurrent undo**: nothing holds the lock
  between its calls, and undo's new look at the source afterwards (the run stays "undo
  pending", undoing again puts the source back) narrows the gap without closing it.
  **[action: a parts writer must use `write_parts_source`]**; `save_parts_outcome` is kept
  only for callers that have not moved, and its doc and the CATALOGUE say so (it carries no
  `#[deprecated]`, so nothing warns). **[opt-in: `runs::clear_undo_intent(path)`]** removes a stopped
  undo's intent under the run lock (refused while a writer holds it): the way out of
  `UndoReport::recovery`. **[behaviour change: undo]** A group file the run made is
  removed only when it holds exactly the heading and `home:` line the run wrote (a changed
  heading or folder keeps it, `group_kept`). `undo_with_approved` no longer refuses the
  whole undo when a library file cannot prove the run's lines: those lines stay
  (`links_kept`) with their notes (`held_back`), the rest is undone, the file is named in
  `failures` and the run stays "undo pending". `.ico` pictures a copy took along are
  undone (they blocked the run's undo before). A record is made only with room for its
  undo checkpoints. A file system with no locks answers `runs::LOCK_UNSUPPORTED`; pruning
  removes a record's lock file.
  [Details](features/parts-new-notes.md#the-review-of-mdedit-63-second-round-2026-12-12).
- **mdshared-app**. **[behaviour change: run recovery]** Undo, Finish, pruning and other
  toolkit run writers share a per-run lock. An unresolved undo intent blocks writes
  and pruning. Undo clears it when failure leaves no uncheckpointed changes, and
  refuses before starting if its checkpoints would exceed the record size limit.
  Parts creation and history use the same library base through an alias. Undo keeps
  primary image copies shown by Markdown copies that stay. **[opt-in: undo recovery]**
  Applications can show the intent path from `UndoReport::recovery` or
  `FinishReport::recovery`. [Details](features/parts-new-notes.md#the-review-of-mdedit-63-2026-12-12).
- **mdshared-app**: Approved undo uses the new `Gate::remove_links_verified` hook and the
  `with_removals_verified` helper to check the add receipt against the text the gate
  actually reads. The default gate implementation refuses verified unlinking. Approved
  undo refuses ambiguous duplicate lines. A proven partial unlink updates the expected
  digest. Undo writes a persistent intent before changing files, compares record revisions
  before checkpoint writes, and refuses a retry while an intent remains. Legacy checkpoints
  can only spend claims. Kept Markdown copies protect pictures they show, and unreadable
  move dependencies keep the copies. Preparation and execution use the same library base.
  [Details](features/parts-new-notes.md#the-review-of-mdedit-63-2026-12-12).
- `fix/review-63-undo` **mdshared-app**: Undo ownership from the review of mdedit #63.
  **[opt-in: `runs::undo_with_approved`]** Pass the original record and the plan made
  by `runs::prepare` for confirmation. Undo refuses before writing if the record changed,
  the new plan includes an extra action, or the group file's add receipt cannot prove
  every proposed link removal. **[behaviour change: run undo]** Undo saves the remaining
  claims after each successful step and uses the record on disk for retries, including
  through another spelling of the library root. It retains history rows and checks the
  dependencies of restored notes before removing their copies. A checkpoint write
  failure stops undo and is reported in `UndoReport::mark_error`.
  [Details](features/parts-new-notes.md#the-review-of-mdedit-63-2026-12-12).
- `fix/picture-hits-2` **mdshared-md-render, mdshared-md-preview, mdshared-md-core**. **[behaviour change: picture edges, disclosures and selection]** Inline picture hits follow the drawn pixel bounds and pick the last painted picture at an overlap. A picture uses its own block to identify a disclosure summary. Double and triple clicks in the preview select a word or block within the picture's own text block. **[opt-in: `DocumentRenderer::selection_anchor_at`, `select::click_range`]**. [Picture hit details](features/list-pictures.md#picture-hit-edges-and-selection).

- `fix/preview-followups` **mdshared-md-preview**, **mdshared-md-render**. **[opt-in: `Request::Pictures`, `DocumentRenderer::{set_list_picture_cap_for_layout, measure_view_sized}`]** Cap changes leave off-screen blocks for later measurement and bound decoded picture retention even in a single long list. The preview settles query destinations across batches and resolves a press from one hit after a resize. A cap change cancels a picture press in progress. A text or task click can clear a pending picture, including when a text click spans a cap change. Frame and selection geometry are taken from the same measured page. A reserved float keeps its position and link while it loads. **[opt-in: `DocumentRenderer::{measure_selection, cached_selection_rects}`]** Measure a selection before drawing and read its rectangles without moving the page. [Feature note](features/list-pictures.md#in-an-editors-preview-2026-12-12).

- `fix/picture-hits` **mdshared-md-render, mdshared-text**. **[behaviour change: picture hits and bilinear sampling]** A picture alone in a list item supplies its own document offset when the hit has no text line. Where a text line is available, the hit keeps the nearest text position for selection. A linked inline picture reports its enclosing link alongside `Hit::image`, so the application can follow the link ahead of opening the picture. Bilinear scaling keeps its source indices in bounds when a very long image dimension rounds up. [Picture hit details](features/list-pictures.md#picture-hits).

- `9cbd5c57` #375 **mdshared-app**: `moves::copy_in::name_from_title` keeps the source's extension exactly, replacing dots with hyphens in an extensionless file's generated stem so Move undo can restore it. `plan_named` returns the existing `Refused` with `NameFault::There` when link rewriting discovers an occupied named destination. The shared `library::folder_name` sanitizer makes `COM¹` through `COM³` and `LPT¹` through `LPT³` safe with an underscore, and `plan_named` refuses those device names when supplied directly. **[behaviour change: title-derived names, late named-copy clashes, and portable device-name handling]** [Feature note](features/copy-names-review-62.md)

- `fix/review-371` **mdshared-app**: Filing parts into new notes, undo and `files::create_new`, from the review of toolkit #371 (findings 1 to 8, 10, 13; 9 and 11 and parts of 4, 6, 13 are ROADMAP rows). No new public item; `UndoPlan` keeps its fields. **[behaviour change: run records]** `Record::create` numbers a record after the highest number of its second and kind (never a freed one), and fails when the runs folder cannot be listed in full. **[behaviour change: undo of every run]** a lower number of the same second orders nothing while a number below the undone record's is missing; a later record that reads only by being forgiven (a note row dropped, a missing `created`, a start time that does not read, a signature not this account's) or alike to the undone one to the byte, and an entry of the runs folder that cannot be read, keep everything the run made (`later_unread`); a line of a note that was there before, a group file and a folder the run made stay when a later run counts on them; the library listing is not complete (undo refuses) when an entry or a `.md` name's kind cannot be read. **[behaviour change: runs of parts]** `save_parts_outcome` reads each destination once and refuses one that does not hold what the run wrote; undo takes out a made note's line only once the outcome is saved or the record keeps the gate's add, so a record of an application that adds the lines itself and died before its outcome keeps that line and its note; `link_made_notes` records each line as the add wrote it (`<a b.md>` for a planned `a%20b.md`), adds no line the file holds already (a second call adds nothing), and a later run's line counts against this run's only in the same library file. **[behaviour change: split, Write notes, Finish, `link_made_notes`]** the headings a split or Finish wrote are judged by the text the add started from (the gate's `add_links_read`, or a read just before the gate); without the gate's word, a blank line beside the add makes the text read ambiguous and none is kept (undo takes the lines out of the file as it is). **[behaviour change: `files::create_new`]** its `Unsupported` answer ends with what the system said of the hard link (also its error source); **[platform: Windows]** a path the system cannot make whole is an error, not given as it was. **[action: mdedit]** none required; call `link_made_notes` once per run (a second call now adds nothing), and keep a gate that implements `add_links_read` so the text the add read is kept. Details: [features/parts-new-notes.md](features/parts-new-notes.md).
- `feat/preview-pictures` **mdshared-md-preview**: An editor's preview may ask for pictures in lists capped, and for a clicked picture whole. `Request::Pictures { cap, open }`, off until sent: `cap` calls the renderer's `set_list_picture_cap` (the page is laid out again before same-batch `Align`, `BlockAt` and `BlockOfLine` and sent whole); `open` makes a press and release that did not move, on a picture, answer it in the new `Update::picture` (`Picture { width, height, rgba, capped }`, full size, straight RGBA as `Painter::image` takes it), and makes `Request::Hover` over a picture answer `Pointer::Hand`. A drag from a picture gives none even if its text offset stays the same. A double click or a click on text gives none. The last single click supplies the answer in a batch. New `Text` or turning `open` off discards a pending picture. Over the pipe the request is kind 19 (a server too old to know it reads past it), and an update writes the picture after its last field only when it has one, so every other update keeps its bytes and a reader too old to know it reads past it; a picture whose pixels are not its size, or that the message cannot carry, is not written, and one read so is refused. MAGIC stays `MDVPREVIEW7`. New dev-dependency of the crate: `mdshared-text` (path, for the tests' PNG). From mdedit's pin move to `f8b920b3`, which found the preview could not reach #366's opt-in ([features/list-pictures.md](features/list-pictures.md#in-an-editors-preview-2026-12-12)). **[opt-in: `Request::Pictures`, `Update::picture`, `Picture`]** **[behaviour change: none without the request; `Update` and `Request` gain a field and a variant, so a caller's exhaustive `match` on `Request` or full literal of `Update` must add them (none in mdedit or mdview)]**
- `5f1b1d28` #372 **mdshared-app**: A copy made by "Copy them in" can take a name of its own instead of its file's. `moves::copy_in::plan_named(wanted, names, inside)` is `plan` with `names[i]` the name file `i`'s copy takes in its folder (`None` keeps `plan`'s rules). A named copy takes its name or nothing: a name that is not one file name (`NameFault::NotAName`: empty, over `NAME_MAX_BYTES` (255) bytes, a separator, a character Windows forbids, a leading dot or space, a trailing dot or space, a device name), one an earlier named file of the run takes (`TakenByRun`, compared as the file system compares names), or one a file or folder in the folder has, whatever its bytes (`There`), is refused, and then nothing is planned: `Err(Vec<Refused>)` lists each with its place and path. Named copies are placed first, so a file of the run under its own name steps round them (`-2`). A file that stays (inside the library, not plain, unreadable, a path too long) stays as `plan` says. `name_from_title(words, from)` makes such a name: `parts::new_note_file_name`'s stem, `from`'s own extension, cut to 255 bytes at a character; `None` when the words give no name. The record and undo are unchanged: a copy is recorded by its path. `library::RESERVED_NAMES` is now `pub(crate)`. For mdedit's File them, which names a copy from the model's title. **[opt-in: `copy_in::plan_named`, `name_from_title`, `Refused`, `NameFault`, `NAME_MAX_BYTES`]** **[behaviour change: none]**
- `05d7f456` #370 **mdshared-app**: "Put in…": a review can send one part of a File its parts plan to another note than the answer chose, without asking again. `Plan::put_part(index, Target)` puts it, ticked, at the end of a sent note (`Target::Note`), into a new note of the plan that is ticked and free (`Target::NewNote`), or into a new note named here (`Target::Named(words)`), whose words follow the rules of a new note's title from the answer and a rename (a sent note's name puts it there, a new note's name in that note, a name the folder has refused, at most `MAX_NEW_NOTES`). The answer's placement checks go and the new place's are made; a new heading or new-note row left with no part is retired. A refusal (`PutFault`) changes nothing; `Plan::can_put` and `Plan::can_name` answer without changing anything, to offer only the places a part can go. `Part::by_hand` and `NewNote::by_hand` say what the review placed or named. Composing, the proofs, the receipts and the record read the edited plan as they read the answer's: a receipt from before a move no longer cuts the source ([features/parts-put-in.md](features/parts-put-in.md)). **[opt-in: `Plan::{put_part, can_put, can_name}`, `parts::{Target, PutFault}`, `Part::by_hand`, `NewNote::by_hand`]** **[behaviour change: none]**
- `fix/review-369` **mdshared-app**: Filing parts into new notes and `files::create_new`, from the review of toolkit #369 (findings 1 to 13 and 16). **[opt-in: `runs::Gate::add_links_read`]** returns what the gate's add read and wrote (`runs::LinksAdded { before, after }`); the record then keeps that text for undo, so a change another editor made between the run's read and the add is not undone with the run (default: `add_links`, and `None`). New public fields `UndoPlan::later_unread` (later records that could not be read) and `UndoPlan::restore_later` (a parts run's destinations a later run made again); built with `..Default::default()` they need nothing. **[behaviour change: `files::create_new`]** never replaces: where neither the rename that refuses a taken name nor a hard link exists, nothing is written and the answer is `Unsupported` (in words an app can show), where before a check and a plain rename made the file; a hard link's or the rename's own failure (a refused permission, a full disk, a bad parameter, a long path) is the answer, not "unsupported"; on Windows a short path goes to the system as given (a trailing dot or space is dropped as everywhere else; "note.md." made "note.md." before), a long one is made whole by the system before its `\\?\` form. **[behaviour change: undo of every run that makes notes]** orders runs started in one second by the number in the record's name (`-2` after the plain name), counts one it cannot order as later, and keeps everything a run made while a record named as started in its second or later cannot be read (the question names it). **[behaviour change: runs of parts]** `link_made_notes` writes the record without the lines before the gate, and claims them only after the gate added them; a record that cannot be written is the error (before: dropped). A planned line the library file holds already is not the run's (`start_parts_new` keeps it empty; it is not added again or taken out). `link_made_notes` writes a recorded relative link as recorded. `save_parts_outcome` refuses a destination not passed as failed that holds its original, and once saved `parts_receipts_changed` names one put back to its original. Undo does not put an original over a destination a later run made again with the run's bytes, takes one of its own lines out beside a later run's note, and stays "undo pending" when the library is read in part for the notes. A run of parts is measured with its pending source digest. **[action: mdedit]** implement `add_links_read` in the gate passed to `link_made_notes` (the text the add read and the text it wrote) to keep byte-for-byte undo when the library file ends without a line break; treat an error from `link_made_notes` as "stop the run"; pass every destination it did not write as failed. Details: [features/parts-new-notes.md](features/parts-new-notes.md).
- `fix/review-51-parts` **mdshared-app**: File its parts' new notes, from the review of mdedit #51 (findings 1, 4 to 9, 17). `runs::Record::link_made_notes(path, library, gate)` adds the made notes' link lines through the application's gate and records what the add really did: the library file's text from before is kept, so undo gives it back byte for byte (line ends, last line), and when the gate refuses the record forgets those lines, so undo takes out no owner's line that reads the same. `Record::parts_receipts_changed()` names the made notes that no longer hold their digest and the destinations that hold neither what the run wrote nor their original; call it just before the source write and leave the source whole when it names any. `runs::Bin::removes_for_good_at(path)` (default `removes_for_good()`): a bin that would remove that one file for good (the Recycle Bin on a drive with none) is not handed it, and undo removes it through the handle it checked. Without opting in: `files::create_new` puts the file under its name with a rename that refuses a taken name (`MoveFileExW` without replace, `renameat2(RENAME_NOREPLACE)`, `renamex_np(RENAME_EXCL)`, with the `full` feature), else a hard link, and only where neither exists the check and rename of before, so a file made there at the last instant is `AlreadyExists` and kept; `parts::new_note_file_name` gives at most 255 bytes (cut at a character's edge); `Plan::rename_new_note` merges every row the new words match, so no two live rows share a file name; `Record::save_parts_outcome` refuses with `InvalidData` while a made note or a written destination no longer holds the run's bytes; undo of a parts run leaves a note a later parts run made again (`UndoPlan::later`), and refuses (or keeps the lines and notes and stays pending) while the library can be read only in part; undo of every run kind reads a file again just before handing it to the bin, and keeps one saved over since its check. Run on Windows, headless; Linux and macOS compiled, not run ([features/parts-new-notes.md](features/parts-new-notes.md#the-review-of-mdedit-51-2026-12-12)). **[opt-in: `Record::link_made_notes`, `Record::parts_receipts_changed`, `Bin::removes_for_good_at`]** **[behaviour change: `create_new` never replaces; file names of new notes at most 255 bytes; renames merge every matching row; `save_parts_outcome` refuses on a changed receipt; parts undo leaves a later run's note and needs the whole library read; every undo keeps a file saved over just before the bin]** **[action: mdedit adds the made notes' links with `link_made_notes`, checks `parts_receipts_changed` just before the source write, answers `removes_for_good_at` from the typed `BinRefusal` (true for `NoBin`) instead of deleting by path in its bin, and passes `removes_for_good_at` through any bin that wraps another]**

### 2026-12-11

- `fix/review-53-library` **mdshared-app**: The notes library's writers, from the review of mdedit #53 (F5, F6, F8, F11, F14 to F17). A note moved to another group is written there as it was written, not rebuilt from its title and path (brackets, `%20`, a path with no title, a relative path out of the folder, a backslash were changed): `library::written_note(text, line)` gives the note as written, and `library::add_written_before(text, before, written)` and `library::add_written_in_group(text, section, written)` write it, just above a note or at the end of a section, as `add_note_before` and `add_note_in_group` place one. `job::Job::finished()` polls for a result in one call that cannot miss it (`None` while running, `Some(result)` once stopped): `take()` then `running()` could drop a result that arrived between them. Without opting in: every library writer keeps each untouched line's own line ending and an unended last line unended (a file with both endings came back all CRLF, and every file gained a final line ending; a line added last is still ended); a section is found by the heading written as its path names it first and in any case only then (with `## Money` and `## money`, a note for the second went under the first); `record_open` keeps `opened.ini` within the 256 KiB its reader takes (a thousand long paths made the whole log read as empty), logs a note under the path the library lists with no link followed (a note listed through a link was never found again), and holds a lock of the library folder from its read to its write, keeping the later open of a note (two threads recording at once lost one); `Order::write` and `record_open` write `library.ini` and `opened.ini` only when missing (made new) or recognised as ours by their lines (blank, the section header, or one of their keys: every file they ever wrote), and refuse a foreign, unreadable, non-UTF-8 or oversized one with an `io::Error` whose text an app can show, leaving it as it is. Run on Windows, headless ([features/library-sort-ages-manual.md](features/library-sort-ages-manual.md#the-reviews-fixes-mdedit-53)). **[opt-in: `library::{written_note, add_written_before, add_written_in_group}`, `Job::finished`]** **[behaviour change: library writers keep line endings and an unended last line; a section matched exactly first; `opened.ini` never over 256 KiB, written by the listed path, serialized per library in one process and newest-wins; `Order::write` and `record_open` give an error for a foreign or unreadable `library.ini` or `opened.ini` instead of replacing it]** **[action: mdedit and mdview move a note between groups with `written_note` and `add_written_*`, poll their jobs with `Job::finished`, and show the error of `Order::write` and `record_open`]**
- `472c1d61` #367 **mdshared-app**: A note made by "File its parts makes new notes" keeps a tight list tight. In `Plan::compose_new_note`'s text (the `parse_new` opt-in only), two consecutive ticked parts whose seam is two list items of one kind (the same mark: `-`, `*`, `+`, `.` or `)`) and the same content column, with no blank line inside either part and no blank line directly before the later part's first line, are written with a single line break between them instead of a blank line, so items that were one tight list in the source stay one tight list in the new note. Anything else at the seam — a paragraph, a heading, a fence, a different mark, a nested or shallower item, a blank on either side — keeps the blank line, as before; parts appended to an existing note (`compose_note`) still get a blank line between them. The proof (`prove_new_note`) walks the same rule, so a composed note is still refused on any changed byte ([features/parts-new-notes.md](features/parts-new-notes.md)). **[behaviour change: `parse_new` plans only; `compose_new_note`'s text joins tight source lists instead of giving every part a blank line]**
- `feat/list-pictures` **mdshared-md-render**: Pictures inside list items draw capped, and a click names a picture and gives it whole. `DocumentRenderer::set_list_picture_cap(true)` caps every picture in a list item (any depth, ordered, unordered or task) at the smaller of its item's text width and 400 logical px, aspect kept: a screenshot pasted under a bullet no longer fills the item (674 px wide at the default page width becomes 400, a 1600 x 900 shot 225 tall). Smaller pictures, top-level pictures, diagrams, formulas and floated pictures are unchanged; estimates do not apply the cap, measured blocks do. `Hit` gains `image: Option<ImageHit>` (`id`, `capped`), filled when the point is on a picture drawn inline in its line or floated to a side of its paragraph, and `image_pixels(id)` answers the picture whole (full size, decoded; reloads a local file the store let go; `None` for a remote one that is gone or not arrived). A picture hit resolves the nearest text offset when a text line is available. Layout of 50 pictures in list items measured 1.2-1.3 ms, cap off and on alike (release, best of 5, busy machine) ([features/list-pictures.md](features/list-pictures.md)). **[opt-in: `set_list_picture_cap(true)`, `Hit::image`, `image_pixels`; nothing changes until the cap is turned on, and `Hit::image` names pictures whether capped or not]** **[behaviour change: none without the opt-in]**

- `2fe67cbd` #364 **mdshared-app**: File its parts may make new notes. `parts::parse_new` reads a part's `new`, the words of a new note's title (ask with `SYSTEM_NEW`): the words cleaned as a heading's, the file name made from them (`new_note_file_name`), a title naming a sent note filing the part there, one note per title, a name the source's folder has refused on its row, at most 50; the note composed from the title line and the source's own lines and proved (`Plan::compose_new_note`), its receipt taken by `compose_source`. `runs::start_parts_new` records the notes at `RECORD_VERSION_NEW_NOTES` (2), `Record::mark_note_made` marks each once it exists with its bytes, and undo removes a made note only after the source is back, only with its own bytes and only when no library line lists it. mdedit 1.7.x lists such a record as a newer version's and leaves it alone ([features/parts-new-notes.md](features/parts-new-notes.md)). **[opt-in: `parse_new`, `SYSTEM_NEW`, `start_parts_new`]** **[behaviour change: `Record::from_json` reads a version-2 parts record; `parts_sentence` adds `(n new)` and the parts undo question names made notes, only for such a record]**
- `b32cdc48` #363 **mdshared-app**: The notes library can be sorted, and kept in an order dragged by hand, with the library itself. `library::order`: `Sort` (`Name`, `Changed`, `Opened`, `Created`, `Manual`; `#[non_exhaustive]`) and `Order`, the sort and the groups' order of one library, read from and written to `library.ini` in the library folder (`Order::read`, `write`); `arranged(&library, &order, &times)` is the library in that order, for `tree::rows` or a search (the sorts order each section's notes and the groups; sections keep their written order; stable on the manual order). The notes' manual order is the order of their lines: `library::move_note_before` and `add_note_before` rewrite a group file for a note dropped between two notes, `Order::move_group` moves a group, and `tree::note_drop` and `group_drop` turn a drop between rows (`dnd`'s `Place::Before`) into the place it goes. `library::times`: `Times::read(&library)` takes each note's change, creation and last-open time once (30 ms for 2,000 notes on Windows), `Times::age(note, now)` gives "2 h" or "3 d" with no disk read, and `record_open(dir, note, when)` logs an open in `opened.ini` in the library folder (4 to 5 ms, an fsync: call it on a worker). New `fmt::age(secs)`. A library with no `library.ini` reads as before (manual, groups by file name, notes as written); neither file is a `.md` file, so mdedit 1.7.1 and mdview 1.3.0 read a library written this way without losing anything (tested against a copy of their reader). Run on Windows, headless; no app draws it yet ([features/library-sort-ages-manual.md](features/library-sort-ages-manual.md)). **[opt-in: `library::order`, `library::times`, `library::{move_note_before, add_note_before}`, `tree::{note_drop, group_drop}`, `fmt::age`]** **[behaviour change: none]**
- `ce0a1955` #359 **mdshared-app**: Bug fix: a cargo build run from its own target folder is told again, so it no longer acts as an installed copy. `updater::installed_files` (and so `cleanup` and the update offer behind it) took `target/release/<app>.exe` for an install when the target folder had no `CACHEDIR.TAG`: cargo writes that tag only when it creates the target folder itself, so a `target` made first by a script or a test, common with `build.build-dir` set (the intermediates and their tag then live elsewhere), has none. Such a build cleaned up update leftovers beside itself at launch, looked for updates and could be offered one that replaced it. Cargo's lock file in the profile folder now counts as cargo's mark as well as the tag: `.cargo-lock` (target directory) or `.cargo-build-lock` (a separate build directory), a regular file, which cargo 1.99 and 1.100 open on every build except on an NFS mount. It is looked for only in the profile folder of cargo's layout: the executable's own folder, its parent for `deps` and `examples`, four folders up for `build/<package>/<hash>/out`; and only when that folder is named `release` or `debug` or holds `.fingerprint` or `build`. So a copy of `target/release` renamed to, say, `C:\Tools\mdview` is an install, as is a folder merely named `release` with no mark. The price: a custom profile built with a separate build directory has neither `.fingerprint` nor `build` in its artifact folder and still counts as installed. Both applications' development builds (mdedit and mdview from `target/release` or `target/debug`) stop checking for updates; installed copies are unchanged ([features/updater-cargo-detect-2.md](features/updater-cargo-detect-2.md#the-profile-folders-cargo-lock-2026-12-11)). **[behaviour change: `installed_files` returns `None` for an executable in a `release`, `debug` or cargo-marked custom profile folder holding cargo's lock, with or without a tag above it]** **[platform: Windows]**
- `36b55c03` #358 **mdshared-highlight**: An editor can colour lines over the language's limit (200 characters of Markdown, 1,000 of code), which stay plain by default. `LineHighlighter::new(..).long_lines(LONG_LINE_CHARS)` colours the first 50,000 characters of such a line in pieces of up to 10,000 (`LONG_LINE_PIECE_CHARS`). Each piece is cut outside double quotes after a space before a word where it can be, and carried on from the state the piece before it left. The rest of the line is drawn in `foreground`. The cost is linear in the coloured length: about 2.5 to 4.5 µs a character for Rust and minified JavaScript, 0.1 to 1.6 µs for Markdown, on a release build. It is paid only when `spans` are asked for the line, and once: the spans of long lines are kept until `invalidate_from` reaches them or `set_dark` changes the theme (about 3 MiB at most beyond the last two ranges asked for, so a view and a minimap keep theirs). An edit therefore re-colours every long line below it that is shown again: colours below the caret settle a moment after typing pauses. Under the opt-in, a `spans` call stopped by its deadline is taken up again by the next call for the same lines, so a caller that retries after `None` always gets its answer. The parse state after a long line is the one before it, as without the opt-in, so every other line's spans are unchanged; `advance` passes over long lines as before. `long_line_chars()` reads the setting. Known limits: a `//` comment's colour, or a string longer than half a piece in a language whose strings end with the line, stops at a cut. A stray double quote sends cuts into strings for the rest of its line. In TOML a piece starts as a line does. Tests run on Windows; not yet seen by a person in an application ([features/highlight-long-lines.md](features/highlight-long-lines.md)). **[opt-in: `LineHighlighter::long_lines(max_chars)`, `LONG_LINE_CHARS`; 0, the default, keeps long lines plain and `spans` as before]** **[behaviour change: none]**

### 2026-12-10

- `fde6d96e` #349 **mdshared-ui**: A menu bar can draw its open title joined to its menu, the title a tab of the drop-down (one fill, no seam, the outline and the shadow round both, a curve at the inside corner): `MenuStrip::joined(true)` (or `set_joined`), with `draw_bar` and `draw_menus` called as before. The strip does what `menu::join_under` and `join_over` callers did by hand, in order, and redraws the title's text on the tab with its access-key underline; a menu that cannot hang flush under its title (opened above the bar, pushed off it, or its title cut off) is drawn unjoined; the tab follows the open menu along the bar. `tab_rect(i)` is the tab; `MenuStrip::under_changed()` passes [frosted menus](features/menu-frosted.md) the word that the content under them changed. `draw_bar` and `draw_menus` moved to a file of their own and are re-exported under the same paths. [opt-in: `MenuStrip::joined(true)`; an application that joined by hand removes its own `join_under`/`join_over` calls and the second drawing of the title] [The menu bar's joined mode](features/menu-strip-joined.md)
- `fde6d96e` #349 **mdshared-ui**: Frosted menus: a menu's fill can show the window's own content under it, blurred and tinted with the palette's `popup`, with the menu's corners, line and shadow as before (not the system backdrop of `frost`, which shows the desktop). `Look::glass = Some(Glass::DEFAULT)` (a blur of 16 px as CSS's `backdrop-filter: blur()`, a tint of at least 0.40; `Glass::new(radius, least_tint)`) on the look of a `Menu`, a `Cascade`, a `MenuStrip` or a field's edit menu. The blurred copy is taken once when the menu opens and laid down again on later frames; the menu takes a new one when it moves, the frame or scale changes or the palette does, and **the application calls `under_changed()`** (on the menu, the cascade or the strip) when it drew the content under an open menu anew. A submenu frosts the content and its parents as drawn, and takes a new copy when the pixels its parents drew beside it change. The tint adapts to the blurred content and changes only when the copy is retaken. Labels, shortcuts and secondary text target 4.5:1. Muted icons, arrows and accent marks target 3:1. The targets apply on plain and lit rows and are capped at each ink's contrast on the opaque popup. Danger labels and icons use their error ink for the fit, shortcut pills are fitted against their own fill, and `Glass::held_ink` keeps the contrast goal when it adjusts shortcut or secondary text. A current row uses one highlight during hover fades. When selection barely changes the drawn fill, a mark inside the row identifies it, including on current rows that already draw the highlight. In a folder picker the mark follows the keyboard row. Captures that would measure more than 262,144 blur cells use the any-content tint (`Glass::tint_on`), as does `Glass::any_content()`. `Menu::glass_tint()` reports the tint used. High contrast keeps the opaque menu. `Menu::draw_join_under` / `draw_join_over` are `join_under` / `join_over` for a menu that may be frosted (the tab frosts too). The blur is also a painter call for other surfaces: `Painter::blur_behind(r, radius, tint, strength) -> gfx::Blurred`, `blurred`, `blurred_frame`, `blur_in_place`. Over a composition layer's slot (`Config::layers`) a frosted menu shows the slot's ground blurred and tinted and is opaque there, not the page under it, which is in no pixel the painter can read (pass the page's background as the ground); its curved edges raise the alpha as `rbox`'s do, and a window without layers writes every byte as before. Cost for a 320 x 700 menu, release, one thread: 1.9 ms at scale 1 and 4.0 ms at 1.5 for the copy (the measuring adds 0.0 to 0.3 ms), once when the menu opens and after each `under_changed`; every other frame costs what an opaque menu costs; nothing while no frosted menu is open. `Look` gained the public field `glass` (the struct is `non_exhaustive`, so no application builds it by literal). [opt-in: `Look::glass`, `Menu::under_changed`, `Cascade::under_changed`, `Painter::blur_behind`] [Frosted menus](features/menu-frosted.md)
- `02511584` #356 **mdshared-ui**: For an application whose layers show a web view (mdmail's reader), Windows additions to `host::layers` and the host (follows the macOS and Linux layers' entries below; `layer_at`, `layer_open_at` and `layer_capabilities` came with them, first written here). `Cx::hold_layers(until)` in a draw keeps that frame's composition change uncommitted, and draws no other frame, until `Cx::release_layers()`, `commit_layers`, `remove_layer` or `until`; give a page its larger size in the same draw and release when the page posts that it painted it, and its edge moves with the window's pixels in a live resize (measured, 16 ms steps: 0 mismatched composed pictures in six runs of 77 to 79, where sizing the page after the present gave 13 to 18 of 76 or 77; while the page does not answer the window's own frame waits too). `until` is held to at most `host::layers::MAX_HOLD` (500 ms), and a system timer keeps it inside a border drag's modal loop too. `Cx::layers_held()`, `LayerFrame::held`. `LayerCapabilities` gains `rounded_clip`, `front` and `hold` (true on Windows with `Config::layers`; `front` wherever `embedding` is). `Cx::place_layer_rounded(p, id, slot, ground, radius)` cuts the content to rounded corners (Windows; elsewhere it answers as `place_layer` does). `Cx::set_raw_cursor(hcursor)` (feature `host`, Windows) shows a native cursor handle until the next `set_cursor`. The open bits behind `Cx::layer_open_at` are written a word at a time (a whole 2360 x 1280 slot's from 4.06 to 1.74 ms on Windows; Linux notes its presented rectangles the same way). Example `layers webresize` (with `--drag` and `--silent`) measures a page's edge in a resize. Run on one Windows 11 machine, not seen by a person ([features/j1-layers-core.md](features/j1-layers-core.md)). **[opt-in: `Cx::hold_layers`, `release_layers`, `layers_held`, `place_layer_rounded`, `set_raw_cursor`; `LayerCapabilities::{rounded_clip, front, hold}`; `LayerFrame::held`; `host::layers::MAX_HOLD`]** **[behaviour change: none for a window that calls none of these; `Cx::set_cursor` ends a raw cursor]** **[platform: Windows; the hold answers `Unsupported` or `Disabled` elsewhere]**
- `fedb3f2f` #354 **mdshared-ui**: Composition layers on macOS (`host::layers`, follows the Linux entry below and the two entries of 2026-12-09 and 2026-12-10): the same calls as on Windows and Linux, over AppKit and Core Animation. With `Config::layers(true)`, `Cx::layer_capabilities()` answers `embedding` and `system` true and `pixels` false on macOS (all false before), so the attach path is `LayerTarget::visual`; `Cx::layer_at` and `Cx::layer_open_at` answer there as on the other two (`None` before), the open ground noted from the same keyed blocks that make the front. `Cx::layer_target`'s `visual` is an `NSView*` the application adds its content to (a `WKWebView` with an autoresizing mask follows the slot by itself); `device` is null. The toolkit's pixels over a slot are shown above the content by a front layer, and the outer view of a slot answers AppKit's hit test so a press on a menu drawn over a page reaches the toolkit and one on the open page reaches the page. In a window with `Config::layers` every frame is drawn and presented inside one Core Animation transaction with the layers' moves, sizes and front, so slots move and resize with the window's pixels. `Cx::register_focus_child` takes a layer's target view there, for `Event::ChildFocus`. A press on a layer's open content goes to the content and is told to the application as the new `Event::LayerPress { layer, x, y, button }` (macOS only; `Event` is `#[non_exhaustive]`), so popups beside the slot can close on it; mouse moves over the toolkit's pixels on a slot go to the toolkit, not to the page under them. New example `layers_appkit`. Without `Config::layers` (or without the feature) macOS behaves as before: the calls answer `Disabled` instead of `Unsupported` with the feature on, no transaction is opened, and `register_focus_child` still answers `Unsupported`. Run on one MacBook Air (macOS 27.2.1), not seen by a person; a border drag, typed keys and real clicks not checked ([features/j1-layers-core.md](features/j1-layers-core.md#macos)). **[opt-in: feature `layers` and `Config::layers(true)`; `Event::LayerPress`]** **[behaviour change: with the feature on, a macOS window without `Config::layers` answers `LayerError::Disabled` where it answered `Unsupported`; with it, `layer_capabilities` answers `embedding` and `system` true and `layer_at`/`layer_open_at` answer instead of `None`]** **[platform: macOS]**
- `dd0cd7e4` #355 **mdshared-ui**: Composition layers on Linux (`host::layers`, the pixel route; follows the two entries of 2026-12-10 and 2026-12-09 below). With `Config::layers(true)` a window on X11, XWayland or native Wayland makes layers with the same calls as on Windows; the content is handed over as premultiplied BGRA pixels through `LayerTarget::pixels` (new, Linux only: `LayerPixels::write`, `clear`, `size`, usable from any thread, one wake of the loop for many frames), and the host lays its own frame over them at every present by the same alpha as Windows, so menus, tooltips, shadows and scrims drawn across the slot show above the live content in the same present; a new frame of the content alone is presented without asking the application to draw. `LayerTarget`'s `visual` and `device` are null on Linux. `Event::LayersRebuilt` comes there only after `Cx::rebuild_layers`, and `Event::ChildFocus` is not sent for a layer (the page never has the system's focus: every key reaches the host). New on both systems: `Cx::layer_at` (the top-most layer whose slot holds a point, the slot alone deciding) and `Cx::layer_open_at` (the same answer only where the last frame drew nothing of the toolkit's over the point, its open ground: `None` under a menu, a shadow, a scrim or a dialog; route forwarded pointer input by it; the same call and meaning as the Windows pull request 356) and `Cx::layer_capabilities` (`LayerCapabilities { embedding, pixels, system }`, `#[non_exhaustive]`). New with `host-gtk`: `host::run_gtk_native`, the GTK loop of `run_gtk` with winit and GDK each on what the session offers (native Wayland included; no X11 children). The recipe for a WebKitGTK page drawn off screen is `examples/layers_webkit`. Run by CI on Linux (Xvfb and headless Weston), not on a desktop and not seen by a person ([features/j1-layers-linux.md](features/j1-layers-linux.md)). **[opt-in: feature `layers` and `Config::layers(true)` on Linux; `Cx::layer_at`, `Cx::layer_open_at`, `Cx::layer_capabilities`, `host::run_gtk_native`]** **[behaviour change: on Linux, a window with `Config::layers(true)` now has layers (the calls answered `Unsupported` before, and now `create_layer` succeeds with a target whose `visual` and `device` are null) and its painters are layered, so its shadows and translucent fills take the rule of the entry of 2026-12-10 below]** **[action: an application that sets `Config::layers(true)` on every system picks its attach path by `Cx::layer_capabilities()` in `App::start`, not by `create_layer` succeeding: `system` attach to `LayerTarget::visual` (Windows), `pixels` write to `LayerTarget::pixels` (Linux), neither keep the child-window path]** **[platform: Linux; `layer_at`, `layer_open_at` and `layer_capabilities` on Windows too]**
- `745a0730` #350 **mdshared-ui**, **mdshared-text**: Composition layers keep the true alpha of what is drawn over a slot (`host::layers`, follows the entry of 2026-12-09 below): every painter the host makes for a window with `Config::layers` is layered, so translucent fills, shadows, antialiased edges, pictures and text over a slot show over the layer's content as they would drawn straight over it, and nothing steps where a shadow or a stack of fills crosses a slot's edge or meets a part drawn in another frame. In such a window, and only there, flat blends round to the nearest level instead of down and the ten-box shadow (`Painter::shadow`, `shadow_with`, `shadow_under_frame`) is one blend of its boxes' joint cover on every pixel: about a sixth heavier on a light page, a sixth to a quarter lighter on the dark palette's panes, about two fifths lighter on a near-black one, a faint shadow (a strength near 0.1) is no longer dropped, and the shadow takes about 1.9 times as long to draw (the joint cover is worked out per pixel). `Cx::place_layer` answers the new `LayerError::Backdrop` (the enum is `#[non_exhaustive]`), draws nothing and hides the layer while a backdrop key is in force. New in `mdshared-text`: `TextEngine::draw_layout_clipped_tinted_over_chrome`, the tinted draw of `draw_layout_clipped_over_chrome`. A window without layers writes every byte it wrote before, the fourth included. Run on one Windows 11 machine, not seen by a person ([features/j1-layers-core.md](features/j1-layers-core.md)). **[opt-in: feature `layers` and `Config::layers(true)`; `TextEngine::draw_layout_clipped_tinted_over_chrome`]** **[behaviour change: in a window with `Config::layers` only, the ten-box shadow's weight and the last level of translucent fills, as above]** **[platform: Windows]**

### 2026-12-09

- `0b3b9ba2` #348 **mdshared-ui**: Composition layers beside the host's present (`host::layers`): a window can show content of the system's compositor (a WebView2 in composition mode, a Direct3D swap chain) in slots of its client area, above the frame and under the toolkit's own menus, tooltips, shadows and scrims, so nothing has to be hidden, parked or captured when an overlay crosses it. `Config::layers(true)`, then `Cx::create_layer`, the content attached to `Cx::layer_target` (raw `IDCompositionVisual2` and `ID3D11Device` pointers; `Cx::commit_layers` after attaching), and in every draw `Cx::place_layer(p, id, slot, ground)` before anything that may lie over the slot; `ground` is the flat colour under the slot, which blended overlays are keyed against, and may change in any frame (pass the content's own background). Also `hide_layer`, `remove_layer`, `rebuild_layers`, `last_layer_frame`, `Config::layers_software` (WARP), and `Event::LayersRebuilt` after a lost device, when content is attached again. A device found lost is made again by the host, at most three frames in a row (then it stays down as below); any other failed system call of a frame's layer work or of `remove_layer` leaves the layers down until `rebuild_layers`, with the same event. What is drawn over a slot is shown over the content with its true alpha: the painter the slot was placed with keeps it in each pixel's fourth byte, so shadows, translucent fills, antialiased edges and pictures look over the content as they would drawn straight over it (within two levels for one overlay, two and a half for draws stacked on one another); text straight on a slot's open ground is antialiased in grey there. The softbuffer present is unchanged; with the feature on and `Config::layers` unset the window has no layer state, nothing is made and neither `d3d11.dll` nor `dcomp.dll` is loaded (they are loaded when a window's devices are first made). Run in the background on one Windows 11 machine, not seen by a person; a real lost device or failed system call (tested against a stand-in only), a border drag and focus in the foreground are not checked ([features/j1-layers-core.md](features/j1-layers-core.md)). **[opt-in: feature `layers` and `Config::layers(true)`]** **[platform: Windows; the calls answer `LayerError::Unsupported` elsewhere]**
- `0b3b9ba2` #348 **mdshared-ui**: `Cx::register_focus_child` registers a Win32 child of the host's window for its focus alone: the keyboard going to it is `Event::ChildFocus(Some(id))`, not `Focus(false)` with the modifiers reset and presses dropped, and the host never places, shows, hides, covers or captures it. For the 0 x 0 `Chrome_WidgetWin_0` a composition-mode WebView2 keeps for the keyboard. Needs `Config::native_children` or `Config::layers`; with layers, a press on a layer's content with nothing drawn over it no longer takes the keyboard back from a child. `register_child` and its users are unchanged. **[opt-in: `Cx::register_focus_child`]** **[platform: Windows]**
- `0b3b9ba2` #348 **mdshared-ui**: A size the host's window takes during a frame no longer waits for the next event. winit 0.30 on Windows holds back the `Resized` of a `Window::request_inner_size` (or a maximize) made from `App::draw` or `App::presented` until an event of another kind arrives, so the window stayed at its old layout until the pointer moved or a timer came; the host now turns its loop once after such a frame and the new size is laid out and drawn at once. **[behaviour change: an application that resized its window from `draw` or `presented` gets its `Event::Resize` and the next frame immediately instead of at the next event]** **[platform: Windows]**
- `aa1a9a85` #341 **mdshared-ui**: `live_picture` shows pixels that change every frame (a 3D view read back from the graphics card, a video preview): `LivePicture::new(Format::Opaque).draw(p, Frame::with_stride(bytes, w, h, stride), rect)` copies caller-owned BGRA bytes into the bitmap once, with nothing prepared, allocated or kept, and the things over the picture are drawn after it; `device_size(rect, scale)` is the size to render at. A frame of another size is cut (`Fit::Clip`) or stretched with nearest-neighbour sampling (`Fit::Stretch`); `Format::Premultiplied` blends. Ask the host for the picture's rectangle only (`Cx::request_redraw(rect)`) and nothing else is drawn, nor presented on a steady tick (buffer age 1). Measured at 60 frames a second: about 3.5 ms a frame for copy, overlays and present at 2560 x 1000 and 7 ms at 3840 x 1500, of which the copy is 1.2 and 2.8 ms. [opt-in: `live_picture::{LivePicture, Frame, Format, Fit, device_size}`; example `live_picture`] [features/ca11-live-picture.md](features/ca11-live-picture.md)
- `8e51154c` #342 **mdshared-ui**: Adds a selector row with a sliding accent underline, optional pills that centre the visible ink of their count or text, and a keyboard focus ring. [opt-in: `segments::draw_segments_underline` or `draw_segments_underline_animated`, with `underline_rects` for hit testing] [Underline tabs](features/segments-underline.md)
- `35c2d317` #343 **mdshared-ui**: `menu_strip`, a menu bar inside the window for an application that keeps File, Options and Help under its title row: `MenuStrip` holds the titles (`TopMenu`, each with the nodes of a `submenu::Cascade`) and the open menu; Alt alone and F10 light the bar with the access keys underlined, Alt+letter opens a menu, the arrows move between titles and open menus, Escape closes one level at a time, and an open menu follows the pointer along the bar. The access keys are not underlined on macOS, which has none. Control or AltGr with a letter never chooses an item; `set_alt_keys(false)` turns the Alt key's part off; `draw_menus` draws nothing outside its `area`. The application passes in the pointer, presses, every key and every change of the modifiers and acts on `Outcome::Chosen(id)`; `draw_bar` and `draw_menus` draw it. Nothing existing changes. [opt-in: module `menu_strip`; example `cargo run -p mdshared-ui --features host --example menu_strip`] [features/menu-strip.md](features/menu-strip.md)
- `1276e30b` #344 **mdshared-text, mdshared-ui**: Draw a code point from the installed Segoe Fluent Icons face, with Segoe MDL2 Assets as the family fallback. `Painter::system_icon` centres grayscale ink in a box and `Gfx::has_system_icon` lets the application choose a stock icon for a missing glyph. NUL draws nothing. `TextEngine` also provides the cached device-pixel mask. [opt-in: `Gfx::{system_icon_family, has_system_icon}`, `Painter::system_icon`, `TextEngine::{system_icon_family, has_system_icon, system_icon_mask_dev}`] [platform: Windows] [feature note](features/icon-face.md)
- `8857acb4` #345 **mdshared-ui**: `Form::inline(width).with_two_columns()` fits whole groups in two equal columns that share one scroll offset and keep their reading and Tab order. Allow at least `INLINE_TWO_COLUMNS_MIN_W` (862 logical px) for two columns. `Form::column_rects` gives both columns. [opt-in: `Form::with_two_columns`] [Two-column settings](features/settings-two-columns.md)
- `54d2407e` #346 **mdshared-ui**: A table's columns can be hidden, shown and put in another order by the user (roadmap L4). `Table::with_pinned(&[id])` pins columns that neither hide nor move; `column_menu(reset_label, id)` builds the header menu's rows (a ticked row per column, then the reset row) and `apply_choice` does what a chosen row says; `press_movable`, `drag_to`, `release_at` (a `HeaderRelease`: `Click`, `Resized`, `Moved`, `Unmoved`) and `cancel` add dragging a title to another place beside click-to-sort and edge resize, and `draw_header_move` draws the dragged title and its drop mark. A column is still named by its index in `columns()`; draw the cells of `table.shown()`. `to_setting` adds `;order=..;hidden=..` only for a table whose columns were arranged, and `apply_setting` reads them from any text. A table that calls none of these is laid out, drawn and saved exactly as before. [opt-in: `Table::with_pinned`, `set_shown`, `move_before`, `step_column`, `reset_columns`, `column_menu`, `apply_choice`, `press_movable`, `drag_to`, `release_at`, `cancel`, `moving`, `table::draw_header_move`] [features/l4-table-column-chooser.md](features/l4-table-column-chooser.md)
- `4fa65578` #347 **mdshared-ui**: The window host keeps the dark title-bar mode an application chose through the system's settings changes (roadmap W14). winit puts the system's app mode back on a window at every `WM_SETTINGCHANGE` (sent for any setting at all), so a host window pinned dark on a light system, or light on a dark one, lost its mode at the first of them; the host now sets the mode of `Config::dark(..)` or `Cx::set_dark(..)` again after winit handled the message. `Event::Theme` still comes. A config that never calls `Config::dark` is not kept until the application calls `Cx::set_dark`, as before; the host puts its window procedure in front of every host window when it makes it, before AccessKit's adapter, and that procedure passes everything on unchanged until a mode is pinned. A first `Cx::set_dark` now sets the mode on the window even when it equals the host's last one, since winit may have changed it. [behaviour change: a window whose application called `Config::dark` or `Cx::set_dark` keeps that mode after a settings change instead of taking the system's] [action: an application with its own window subclass for this (mdmail's) can remove it] [platform: Windows] [features/w14-dark-title-kept.md](features/w14-dark-title-kept.md)
- `4fa65578` #347 **mdshared-ui**: One place to let go of every held press (roadmap W13), new module `press`. `press::LetGo` (`let_go(&mut self) -> bool`) is implemented by the 26 models whose lost press needs only "drop it, draw again if something was held" (each one's own `cancel`, `let_go` or `cancel_press`), and by `Option`, slices, `Vec`, `Box` and `&mut` of them; `press::let_go_all(&mut [&mut dyn LetGo]) -> bool` calls a list of them; `press::is_lost(&Event)` (feature `host`) is true for `PressLost`, `Focus(false)` and `Scale`; `press::Armed<K>` is the press of buttons an application hit-tests itself (`press(key)`, `release(over) -> Option<K>`, `cancel`, `is`, `shows_pressed`), in place of a hand-kept `pressed: Option<Target>`. Called by hand beside the list, because their answer must be acted on: `settings::Form::cancel` (`Changed`), the `release` of `Slider`, the knobs, `Splitter` and `Table`. No widget's `cancel` changed. [opt-in: `press::{LetGo, let_go_all, is_lost, Armed}`] [action: an application with its own `cancel_pointers` or `Press<T>` can move to these; check its list against the module doc, nothing changes until it does; the drop-down, menu button, combo box, search box and popover routers do not let go of their own press on `Scale`, so put those widgets in the list too] [features/w13-press-let-go.md](features/w13-press-let-go.md)
- `4fa65578` #347 **mdshared-ui**: The window host tells of the window's moves and the toolkit keeps its place (roadmap W12): `host::Event::Moved { x, y }` (the window's top-left corner on the desktop, logical px; not while minimized, never on Wayland) ends reading `WindowEvent::Moved` in `App::raw`; `window_state::Saver` is told of each move, resize and maximize (`changed(now)` answers the instant to wake at), captures once the window has been still for `SAVE_DELAY` (500 ms) and hands back the settings value only when it differs from the one saved (`capture(now, &window)`, `capture_now(&window)` at close; `settle` and `flush` are the same without a window); `window_state::restore_setting(value, &monitors)` and `place_saved(&window, value)` read a saved value and place the window, `window_state::restore_place(&window, value)` places and maximizes it (under KDE on Wayland the maximize is the last step of KWin's move, which would otherwise undo it), and `Cx::restore_place(value)` does that for a host window. `Event` is `non_exhaustive`, so a `match` with its `_` arm compiles as before, but that arm now also runs on every move of the window (not on Wayland, where none comes), so an application whose `_` arm does work (a redraw, a log line) does it on each move too. [behaviour change: `Event::Moved` reaches every application's `_` arm] [opt-in: handle `Event::Moved`; `window_state::Saver`; `window_state::restore_place`; `Cx::restore_place`] [action: an application that reads `WindowEvent::Moved` in `App::raw` to save its place can move to these; nothing changes until it does] [features/w12-window-moves-and-place.md](features/w12-window-moves-and-place.md)
- `1855f9c9` #339 **mdshared-ui**: `Cx::tiled()` says whether the window manager holds the host window to a size of its own (maximized, tiled to an edge or a quarter, or fullscreen), which winit cannot tell for a tiled window; an application that remembers its window's size keeps only sizes from a window that is not. On Linux with `host-shadow` and `client-margin` while the client-drawn shadow is in force (on Wayland a margin of 0, on X11 `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`); false elsewhere, where the host cannot tell (`shadow::Shadow::tiled` likewise). `desktop_entry::ensure_with(spec, Extra { generic_name, keywords, translations })` writes `GenericName=`, `Keywords=` and localized `Name[ll]=`, `GenericName[ll]=`, `Comment[ll]=`, `Keywords[ll]=` keys; a `;` inside a list item is now escaped. [opt-in: `Cx::tiled`, `desktop_entry::ensure_with`, `Extra`, `Translation`] [behaviour change: the AppImage's entry now carries `TryExec=<path of the AppImage>`, so a launcher hides it once the AppImage is gone; an entry of ours is rewritten whenever its text differs from what this version writes, not only when the AppImage moved, so every existing entry is rewritten once after the move] [platform: Linux]
- `a86f4ff8` #338 **mdshared-ui**: The window host follows a size the window took without a `Resized`. winit on Wayland applies `Window::request_inner_size` at once and sends no event for it, so the host kept the old size: the application laid out and drew in its old rectangle while the window was the new size, and the rest stayed black (Sözlük's Full view, every route, with or without `host-shadow`). At the next redraw the host now reads the window again and gives the application `Event::Resize` before it draws. [behaviour change: an application that calls `request_inner_size` gets `Event::Resize` with the new size on Wayland, as it already did on Windows and X11] [action: on a client-drawn shadow's margin `request_inner_size` takes the surface's size, the content plus the margin on each side (docs/LINUX.md checklist item 8); ask for the content's size plus that margin] [platform: Linux]
- `d0cae37e` #326 **mdshared-app**: Two new modules from mdmix's macOS and Linux port. `autostart` starts the application when the user signs in, one API over the Windows Run value (with Task Manager's Startup apps "off"), a macOS LaunchAgent and a Linux XDG autostart entry: `state(&id, &exe)` for a "Start with the system" switch, `set(&id, Some(&command))` or `set(&id, None)` when the user flips it. `single_local` keeps one instance running on macOS and Linux without opening a port: a lock file elects the first instance, and a second launch hands its arguments over a Unix domain socket (`acquire(app_id)`, `Guard::listen`, `Running::send`). [opt-in: `autostart`, `single_local` (Unix only), feature `full`] [features/w16-autostart.md](features/w16-autostart.md) [features/w17-single-local.md](features/w17-single-local.md)
- `8cd9875a` #337 **mdshared-ui**: `Cx::margin()` gives the client-drawn shadow's margin between the window's surface and its content in logical px (0 without one, on Windows and macOS, and on Wayland while maximized, tiled or fullscreen; on X11's client route it stays in force), and `Cx::content_rect()` the content's rectangle on the desktop in physical screen px (`None` on Wayland), so an application converting `App::raw`, `Cx::window` or `window_state` surface coordinates no longer infers the margin from `inner_size` and `Cx::size`. [opt-in: `Cx::margin`, `Cx::content_rect`] [PORTING.md](PORTING.md)
- `8cd9875a` #337 **mdshared-ui**: With `host-shadow` and `client-margin`, a host window on X11's client route (`client-x11`) opens with its content at `Config::size`, as on Wayland: the host grows the first window by the margin there too (it opened 72 logical px smaller each way). A size restored with `place::set` (what `window_state::capture` measured) is the surface's and is still applied as it is, so saved sizes do not grow. `shadow::Shadow::prepare` and `prepare_corners` are unchanged (they still leave the X11 size alone; their doc now says so). [behaviour change: the first X11 window is 2 * 36 logical px larger each way] [platform: Linux] [LINUX.md](LINUX.md#in-a-window-of-the-host-mdshared_uihost-feature-host-shadow)
- `8cd9875a` #337 **mdshared-ui**: `host::run_gtk` no longer panics ("Failed to unfocus input context") after an X error raised on GTK's own X connection, such as WebKitGTK's GLXBadWindow from `glXDestroyWindow`: it registers, once per process and before `App::start`, a winit Xlib error hook that drops the errors whose display is GDK's X11 display; errors on winit's own display still reach winit. [behaviour change: such errors are dropped instead of ending the host] [action: an application that registered its own hook for this (mdmail) may remove it; keeping it does no harm] [platform: Linux] [LINUX.md](LINUX.md#window-host-backends)
- `aca46821` #336 **mdshared-ui**: Four fixes to the Linux tray's and notifier's bus threads (#334): a notification shown or closed just before the `Notifier` is dropped (an application quitting) is sent again, as before #334; a tagged notification whose replacement the server did not take is replaced by the next one with the tag (it was shown beside it) and is closed by closing the replacement, and its events keep the `Id` it was shown with; dropping a `Tray` takes its icon off at once even while the watcher holds its registration (it took up to five seconds); a waiting `Tray::new` that fails no longer calls `wake`. [behaviour change: dropping a `Notifier` waits for the calls queued before it and not made yet, at most five seconds when the notification server does not answer, and, when it is `Unavailable`, only for queued closes] [platform: Linux] [features/tray-notify-bus-thread.md](features/tray-notify-bus-thread.md)
- `aca46821` #336 **mdshared-app**: Three fixes to the guarded macOS update (`updater::Guarded`, #332): the old retired bundle is removed before the last identity check, not between it and the exchange; a session that found no bundle at launch refuses to install over one that is there now; a bundle that can no longer be written reports why, as before #332. [behaviour change: `Guarded::install` gives `InstallError::InstallationChanged` when a bundle appeared at the path after launch, and `Failed` with the blocker's text (was "the installation cannot be locked: ...") for a bundle made unwritable after launch] [platform: macOS] [features/macos-guarded-identity.md](features/macos-guarded-identity.md)
- `da081a34` #335 **mdshared-ui**: A `host::run_gtk` window with native X11 children gets the client-drawn shadow and rounded corners on X11 and XWayland where the window manager honours `_GTK_FRAME_EXTENTS` and a compositor runs (KWin on XWayland): the host moves its children by the margin, cuts them to the rounded content, makes containers under the ARGB window 24-bit and opens the native context menu at the content's anchor. Before, such a window took KWin's route only (none on X11). `App::raw`, `Cx::window` and any X11 window the application places itself stay in surface coordinates. [opt-in: Cargo features `host-gtk`, `host-shadow` and `client-margin` with the two `[patch]` lines of docs/LINUX.md; `MD_SHADOW=none` or `MDSHARED_NO_SHADOW=1` turn it off] [behaviour change: an application already built with those three features whose `host::run_gtk` window has `Config::native_children(true)` takes this route with no change of its own wherever the window manager and compositor allow it; set `MD_SHADOW=none` to keep the old window] [behaviour change: every `client-x11` window (`MD_SHADOW=client` too) clears its margin to transparent and takes no input on it while maximized, tiled or fullscreen, instead of drawing the shadow there; tiling is now read from `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`, so a tile has square corners] [platform: Linux] [features/w1b-x11-margin-children.md](features/w1b-x11-margin-children.md)
- `530bfb10` #325 **mdshared-ui**: From mdmix, a slider filled from the middle of its track to the thumb, a bare track for a value not yet known, and seven glyphs. `slider::draw` and `draw_animated` draw the same pixels as before. [opt-in: `slider::draw_bipolar`, `draw_bipolar_animated`, `draw_track`; `glyph::MUTED`, `MIC`, `MIXER`, `CHIP`, `WAVE`, `BULB`, `CHAIN`] [features/mdmix-bipolar-slider.md](features/mdmix-bipolar-slider.md) [features/mdmix-glyphs.md](features/mdmix-glyphs.md)
- `79714837` #329 **mdshared-ui**: With `host-shadow` and `client-margin`, a press on the shadow's margin whose release never came no longer eats the release of the next real press of that button: the application gets that press's `Release`. [behaviour change: the click after a lost margin release now completes] [platform: Linux]
- `4d70dabe` #334 **mdshared-ui**: On Linux, `tray` and `notify` make their D-Bus calls on a thread of their own, so a slow or stuck StatusNotifierWatcher or notification server no longer freezes the window. [behaviour change: `Tray::set_icon`, `set_tooltip`, `set_menu` and `Notifier::show`, `close` return at once and the call happens later, in order; queued tray signals of one kind are sent once; the tray registers again when the watcher appears or restarts (backing off up to a minute when it does not answer); a process's second and later trays get bus names that count up] [platform: Linux] [features/tray-notify-bus-thread.md](features/tray-notify-bus-thread.md)
- `ba379498` #332 **mdshared-app**: On macOS, `updater::Guarded` records the bundle's identity and refuses to install over a bundle that something else replaced while it downloaded. [behaviour change: `Guarded::install` gives `InstallError::InstallationChanged` when the bundle at the path is not the one the process started from, and `InstallError::Busy` (was `Failed("another copy of the app is installing an update")`) when another installation holds the lock; `Guarded::new` gives `InstallationChanged` for a bundle without the running executable] [platform: macOS] [features/macos-guarded-identity.md](features/macos-guarded-identity.md)

### 2026-12-08

- `6aef65ec` #327 **mdshared-ui**: The window host can draw the Linux drop shadow and rounded corners itself. [opt-in: Cargo feature `host-shadow`; with `client-margin` too for rounded corners on any Wayland/X11] [platform: Linux] [features/w1b-host-linux-shadow.md](features/w1b-host-linux-shadow.md)

### 2026-12-07

- `c32a2928` #317 **mdshared-ui**: `glyph::SPEAKER`, a loudspeaker icon (moved from Sözlük).
- `ca2b199f` #270 **mdshared-ui**: A child cover that fails cools down instead of retrying in a burst, and `Cx::place_child_final` covers the final slot of a move. [opt-in: only with `set_child_cover`] [platform: Windows] [features/barbican-child-cover.md](features/barbican-child-cover.md)
- `c448df35` #315 **mdshared-ui**: Native context menus shown over a hosted web view, with host input reconciled after the menu's tracking loop (`show_native_context_menu`). [opt-in: call it] [platform: macOS, Linux GTK/X11] [features/k-native-menu.md](features/k-native-menu.md)
- `feabf120` #312 **mdshared-ui**: Settings pages: category pages and footer actions on the settings form (`category_pages`, `set_footer_action`, `footer_action_rect`, `open_reported_menu`, `set_reported_dropdown_label`). [opt-in: those methods]

### 2026-12-06

- `010ac7ed` #311 **mdshared-app**: Linux AppImage self-update swaps old and new image atomically with `renameat2(RENAME_EXCHANGE)`, falling back to two renames where unsupported; macOS can require an atomic bundle swap. [behaviour change: Linux AppImage updates use the exchange by default] [opt-in: macOS `features = ["exchange-required"]`] [platform: Linux, macOS] [features/selfupdate-unix-exchange.md](features/selfupdate-unix-exchange.md)
- `2e5eec9c` #308 **mdshared-ui**: Native child windows (WebKitGTK) embedded in the X11/XWayland host, with keys and focus kept with the native owner, display-mismatch fallback and refusal of non-X11 handles (`create_x11_child_container`, `register_x11_child`, `focus_gtk_window`). [opt-in: feature `host-gtk` + `host::run_gtk`] [platform: Linux X11/XWayland] [features/k3-x11-child-windows.md](features/k3-x11-child-windows.md)
- `d8f73ab5` #310 **mdshared-app**: The Windows updater replaces the running executable in one rename (`FileRenameInfoEx`, hard link to `.old` first), so the installed name is never empty; falls back to two renames where unsupported. [behaviour change: `selfupdate::swap_in` and the updater use the one-step swap] [platform: Windows] [features/cs20-windows-executable-replacement.md](features/cs20-windows-executable-replacement.md)
- `cd8436ef` #309 **mdshared-app**: One per-install lock (`<exe>.lck`) for staging, swap, cleanup and companion recovery, with an identity check of the main executable; new `updater::Guarded` session and `InstallError` (`Busy`, `InstallerRequired`, `InstallationChanged`). [opt-in: at launch `updater::Guarded::new(app, files)?`, with the `files` that `updater::installed_files(&app)` gives (it answers an `Option`), then `session.spawn_at_launch`, `session.spawn_install`, `Updates::finished_guarded`, `install_and_restart_guarded`] [action: adopt `Guarded` for all updater writes; old entry points still work but are not locked] [platform: Windows] [features/cs19-windows-update-lock.md](features/cs19-windows-update-lock.md)
- `a86a6d11` #306 **mdshared-ui**: GTK3 runs alongside the X11 host on one UI thread (`host::run_gtk`). [opt-in: feature `host-gtk`] [platform: Linux] [features/k3-host-gtk.md](features/k3-host-gtk.md)
- `7392007c` #305 **mdshared-ui**: AppKit views (e.g. WKWebView) embedded in host layout slots, parent input kept routed while the child has focus (`register_appkit_child`). [opt-in: `Config::native_children(true)` + `register_appkit_child`] [platform: macOS] [features/k3-appkit-child-windows.md](features/k3-appkit-child-windows.md)
- `dd0d1e24` #303 **mdshared-ui**: Ask the host window which native child kinds it supports before registering one (`child_window_capabilities`, `Capabilities`). [features/child-window-capabilities.md](features/child-window-capabilities.md)
- `a3eb858f` #304 **mdshared-ui**: A secret field regains undo when revealed, an empty shown secret still wipes, and `LongText` stays in place while resizing (no drift). [behaviour change: fixes only] [features/tk26-secret-field-wipe.md](features/tk26-secret-field-wipe.md)
- `63f221a6` #302 **mdshared-ui**: Tab through search result actions follows screen order; a lone action keeps focus on Left. [behaviour change: fix, only for apps using `with_action_column`] [features/purge-tk23d-search-action-column.md](features/purge-tk23d-search-action-column.md)
- `c7598085` #301 **mdshared-ui**: `SmoothScroll::shift_by` corrects a scroll offset during a glide without stopping it; `LongText` height corrections keep the glide. [features/scroll-shift-by.md](features/scroll-shift-by.md)
- `26cd96b5` #299 **mdshared-ui**: Indexed focus declarations and indexed accessibility node lookup, for large forms (`new_indexed`). [opt-in: construct with `new_indexed`] [features/focus-registry-index.md](features/focus-registry-index.md)

### 2026-12-05

- `dae192d1` #298 **mdshared-ui**: Editable combo with named suggestion groups and sticky group headings (`ComboBox::with_groups`, `set_suggestions_with_groups`). [opt-in: those methods] [features/purge-tk29-grouped-combo.md](features/purge-tk29-grouped-combo.md)
- `0fd662ba` #297 **mdshared-ui**: Clip a text area's pointer input to a scrolling pane (`Area::with_hit_clip`, `InputArea`, the `*_in` routes). [opt-in: use the `*_in` routes] [features/purge-tk28-textarea-hit-clip.md](features/purge-tk28-textarea-hit-clip.md)
- `729ff3d4` #295 **mdshared-ui**: Windowed wrapping for very long selectable lines, keeping direction and selection across windows (`SelectableText::with_windowed_wrap`). [opt-in: `with_windowed_wrap`] [features/purge-tk27-windowed-long-text.md](features/purge-tk27-windowed-long-text.md)
- `a7f9d379` #296 **mdshared-ui**: Search result actions aligned in one column across groups, with keys and accessibility in column order (`with_action_column`). [opt-in: `with_action_column`] [features/purge-tk23d-search-action-column.md](features/purge-tk23d-search-action-column.md)
- `adf57cec` #294 **mdshared-ui**: Secret `TextField`s (and settings-form secret rows, field menus, clipboard decode) overwrite released text in memory: edits, IME composition, paste buffers, clear and drop. [behaviour change: automatic for any field with `set_secret(true)`; no API change] [action: turn secret mode on before supplying the credential] [features/tk26-secret-field-wipe.md](features/tk26-secret-field-wipe.md)
- `487c9bf8` #293 **mdshared-ui**: Search reports rows whose text was cut and offers the full text to a tooltip (`Search::cut`, `cut_tooltip`, `update_cut_tooltip`, `CutTooltip`). [opt-in: call them] [features/purge-tk23c-search-cut.md](features/purge-tk23c-search-cut.md)
- `f24bc839` #292 **mdshared-ui**: Folder picker stays anchored and its input active (fix to #290). [features/k-folder-picker.md](features/k-folder-picker.md)
- `3beddd63` #290 **mdshared-ui**: A filtered folder tree as one cascade level with its own field, edit menu and IME (`submenu::FolderPicker`, `FolderPickerInput`). [opt-in: `folder_picker`] [features/k-folder-picker.md](features/k-folder-picker.md)
- `2137d1d4` #291 **mdshared-ui**: Wheel down in an overflowing `FieldInput` edit menu now reveals later rows (was inverted). [behaviour change: owner-approved for every app] [features/textfield-menu-wheel.md](features/textfield-menu-wheel.md)
- `3a6596dd` #289 **mdshared-ui**: Stock `TextArea` edit menu: wheel direction fixed, and key repeats after a key chooses a row are swallowed until a fresh key-down. [behaviour change: every app using the stock menu] [action: apps routing their own events pass the repeat flag via `TextArea::key_with_repeat`] [features/k-stock-menu-textarea-wheel-repeat.md](features/k-stock-menu-textarea-wheel-repeat.md)
- `53e40095` #288 **mdshared-ui**: Status badge info-fill colours clarified with the old drawing pinned; InfoBar action rectangles tested. [features/status-badge-info-fill.md](features/status-badge-info-fill.md), [features/infobar-action-rects.md](features/infobar-action-rects.md)
- `ac885438` #287 **mdshared-ui**: Host event routing and key repeats after a dropdown closes on an invalid focus scope (fix to #277). [features/k-dropdown-focus.md](features/k-dropdown-focus.md)
- `811866d1` #286 **mdshared-ui**: Timeline wheel glides stay smooth and reselections visible. [behaviour change: fix, timeline users only] [features/tk22-timeline-snap.md](features/tk22-timeline-snap.md)
- `28700687` #283 **mdshared-ui**: `InfoBar::action_rect` gives the layout rectangle of any action, including disabled ones. [features/infobar-action-rects.md](features/infobar-action-rects.md)
- `5f639fd9` #285 **mdshared-ui**: Keys and presses are taken when an invalid dropdown scope closes (fix to #277). [features/k-dropdown-focus.md](features/k-dropdown-focus.md)
- `15a45334` #284 **mdshared-ui**: Timeline snapping stays responsive across gestures. [features/tk22-timeline-snap.md](features/tk22-timeline-snap.md)
- `370fcdc2` #282 **mdshared-ui**: A fixed Information fill for status badges of any tone (`StatusBadge::info_fill`). [opt-in: `info_fill`] [features/status-badge-info-fill.md](features/status-badge-info-fill.md)
- `d6fcb6ee` #281 **mdshared-ui**: Dropdown input around focus-scope changes; repeat handling in hosted TextArea menus. [features/k-dropdown-focus.md](features/k-dropdown-focus.md)
- `3e3c27f4` #279 **mdshared-ui**: Timeline selected fill, elided titles and a clip for caller drawing (`draw_timeline_with`, `DrawLook`, `Drawn`, `selected_fill`, `take_scrolled`). [opt-in: `draw_timeline_with`] [features/purge-p2-timeline.md](features/purge-p2-timeline.md)
- `9d88d7b8` #277 **mdshared-ui**: Tab/Shift+Tab leaves an open dropdown to the next stop; Escape returns to its button (`Dropdown::key_with_focus`, `key_with_repeat`, `reset_key_repeat`, `observe_key_event`, `input_event_with_focus`, `FocusAfter`, `FocusKeyOutcome`). [opt-in: route keys through those] [features/k-dropdown-focus.md](features/k-dropdown-focus.md)
- `f1355fb1` #280 **mdshared-ui**: TextArea context-menu choices guarded against stray input (fix to #274). [features/k-appmenu-textarea-context-menu.md](features/k-appmenu-textarea-context-menu.md)
- `34a3da20` #276 **mdshared-ui**: InfoBar action layout stays stable when an action is disabled. [features/purge-p1-controls.md](features/purge-p1-controls.md)
- `97fee57e` #274 **mdshared-ui**: App commands in the text area's context menu (`ContextSection`, `ContextMenu`, `set_context_menu`, `open_context_menu_at`, `report_edit`). [opt-in: `set_context_menu`] [features/k-appmenu-textarea-context-menu.md](features/k-appmenu-textarea-context-menu.md)
- `1248d7bc` #275 **mdshared-ui**: Rail drawing clarified; empty collapsed rows covered (follow-up to #269/#271). [features/tk2d-rail-draw-rows.md](features/tk2d-rail-draw-rows.md)
- `975792b5` #272 **mdshared-ui**: Timeline snaps to columns after a drag or wheel gesture (`snap_to_columns`, `finish_wheel`). [opt-in: `snap_to_columns`] [features/tk22-timeline-snap.md](features/tk22-timeline-snap.md)
- `54c4ea1c` #273 **mdshared-ui**: Disabled InfoBar actions, compact stacked bars and leading glyphs on status chips (`set_action_enabled`, `action_enabled`, `bar_rects_with_look`). [opt-in: those methods] [features/purge-p1-controls.md](features/purge-p1-controls.md)
- `da6ff0cf` #271 **mdshared-ui**: Draw rail rows over a caller-painted background, using that ground for muted ink (`Rail::draw_rows`). [opt-in: `draw_rows`] [features/tk2d-rail-draw-rows.md](features/tk2d-rail-draw-rows.md)
- `1992c25c` #269 **mdshared-ui**: `rail::Background` is now `#[non_exhaustive]` so more backgrounds can be added. [action: an app that matched `rail::Background` exhaustively (only possible on a pin from 618b865e, 2026-12-04, on) needs a `_` arm; apps from the old pin are unaffected]
- `ec0eed2c` #268 **mdshared-ui**: RichView and Feed review fixes: Feed stays attached within the end tolerance, input in step with layout, wheel hand-off. [features/fable-f-rich-feed.md](features/fable-f-rich-feed.md), [features/fable-f-follow-up.md](features/fable-f-follow-up.md), [features/fable-f-end-tolerance.md](features/fable-f-end-tolerance.md)
- `8128004a` #267 **mdshared-ui**: Cover a native child with its old picture until it has drawn at a new size (`Cx::set_child_cover`, `CoverUntilReady`, `child_ready`, `CoverTicket`). [opt-in: `set_child_cover`] [platform: Windows] [features/barbican-child-cover.md](features/barbican-child-cover.md)

### 2026-12-04

- `6e3da302` #264 **mdshared-ui**: Search (shifted actions clickable), treemap (distinct hover/inspection rings, opt-in) and InfoBar review fixes. [opt-in: `treemap::TileLook` rings] [features/tk11-distinct-treemap-rings.md](features/tk11-distinct-treemap-rings.md), [features/purge-tk23-title-row-search.md](features/purge-tk23-title-row-search.md)
- `266a94c8` #263 **mdshared-app, mdshared-ui**: `Cascade::set_children_for`/`set_failed_for` take a `ChildrenWanted` path and id and refuse a stale answer; property-grid lead icons fit narrow columns; `TextMetrics::new`, `RowMetrics::new`; updater recognises Cargo custom-profile build folders; Unix library pinning uses search-only opens on Apple/BSD. [action: lazy cascades should pass the `ChildrenWanted` (path + id) form; path-only form kept] [features/fable-d-review-fixes.md](features/fable-d-review-fixes.md), [features/runs-undo-confine-2.md](features/runs-undo-confine-2.md)
- `c033d31e` #246 **mdshared-ui**: Check boxes, a code text and a status line on settings toggle rows (`Form::show_as_checkbox`, `set_row_code`, `set_status`). [opt-in: those methods] [features/barbican-k-check-form-checkbox-status.md](features/barbican-k-check-form-checkbox-status.md)
- `3f6b7878` #247 **mdshared-ui**: Selection in high contrast the Windows way, opaque Highlight fill with HighlightText (`tokens::highlight_pair`, `TextField::draw_highlighted`, `TextArea::draw_highlighted`, `BlockColors::high_contrast`). [opt-in: the `draw_highlighted` calls; framed controls unchanged] [features/barbican-hc-selection-colours.md](features/barbican-hc-selection-colours.md)
- `8c864dcc` #257 **mdshared-ui**: `seltext::rich::RichView` in a host window, with `on_event` and `on_timer` (K-sel 3/3). [features/barbican-k-sel-rich-selectable-text.md](features/barbican-k-sel-rich-selectable-text.md)
- `f3b801b9` #265 **mdshared-ui**: Popover, combo and undo input fixes; dismissal latches kept with their input. [behaviour change: fixes]
- `732ec70c` #253 **mdshared-ui, mdshared-text**: Text and icons drawn correctly on a fill that fades over frosted chrome (`Painter::over_chrome_ink`, `text_over_chrome`, `icon_over_chrome`). [opt-in: call them] [platform: Windows Mica/Acrylic] [features/barbican-ink-over-chrome.md](features/barbican-ink-over-chrome.md)
- `c936aaf4` #262 **mdshared-ui**: Thin meter gets an opt-in outside ring in high contrast; rail, scroll, sheet and hatch review fixes. [opt-in: the meter's contrast ring] [features/e1-thin-meter-outline.md](features/e1-thin-meter-outline.md)
- `0e1179f9` #245 **mdshared-ui**: `timeline`, a strip of dated points with Earlier and Later paging (TK-22). [features/tk22-timeline-strip.md](features/tk22-timeline-strip.md)
- `38251c94` #266 **mdshared-ui**: Host fixes: child reveals, chrome blends and expose reports. [platform: Windows] [features/barbican-child-present-order.md](features/barbican-child-present-order.md), [features/host-present-result.md](features/host-present-result.md)
- `3fd2fc8e` #255 **mdshared-ui**: RichView draws, with draggable scrollbars and edge scrolling during a drag (K-sel 2/3). [features/barbican-k-sel-rich-selectable-text.md](features/barbican-k-sel-rich-selectable-text.md)
- `c3f2cec3` #261 **mdshared-ui**: `richtext::block` fixes (bidi seams, wrapped inline boxes, movement and cache); `Affinity` and `Step` become `#[non_exhaustive]`. [action: code matching `richtext::block::Affinity`/`Step` exhaustively (pins from 9759382a/dc78d37a, 2026-12-04) needs a `_` arm] [features/k-rich-block-movement.md](features/k-rich-block-movement.md), [features/k-rich-block-layout-geometry.md](features/k-rich-block-layout-geometry.md)
- `fc527667` #260 **mdshared-ui**: Search's looks: 40 px pill field with room for keycaps, shaded footer band, caps headings. [opt-in: the `controls::field`/`search` look options] [features/purge-tk23b-search-looks.md](features/purge-tk23b-search-looks.md)
- `b1e98965` #243 **mdshared-ui**: Show/Hide word inside, and a trailing button after, a settings text row (`Form::show_with_suffix`, `FieldSuffix`). [opt-in] [features/barbican-k-suffix-settings-field-suffix.md](features/barbican-k-suffix-settings-field-suffix.md)
- `31665810` #235 **mdshared-ui**: `richtext::block` input method: preedit shaped in place, candidate area follows the caret, `Composer` (K-rich D/4). [features/k-rich-block-ime.md](features/k-rich-block-ime.md)
- `ab9c7da1` #233 **mdshared-ui**: Avatar look: rounded-square or round tiles, fill, ink, `initial()`, `Painter::text_ink_center` (`draw_avatar_with`, `AvatarLook`, `Radius`). [opt-in: `draw_avatar_with`; `draw_avatar` unchanged] [features/tk19-avatar-tile.md](features/tk19-avatar-tile.md)
- `bd234163` #258 **mdshared-ui**: Treemap tile looks `TileLook::band_line_inside_only` and `inspected`. [opt-in] [features/tk11-treemap.md](features/tk11-treemap.md)
- `510ab34f` #242 **mdshared-ui**: Property grid as a checklist: a lead icon's tone per row, success/warning/error inks (`PropGrid::with_lead_tone`, `set_lead_tone`, `set_high_contrast`, `Tone::{Success, Warning, Error}`). [opt-in] [features/purge-tk16-propgrid-lead-tone.md](features/purge-tk16-propgrid-lead-tone.md)
- `ee05dff3` #254 **mdshared-ui**: The host refreshes the strip a visible child uncovers when it moves or shrinks. [opt-in: per child] [platform: Windows] [features/barbican-child-exposed-strip.md](features/barbican-child-exposed-strip.md)
- `464b57a5` #250 **mdshared-ui**: `search`, the title-row search with a non-modal list of ranked, grouped results and actions (TK-23). [features/purge-tk23-title-row-search.md](features/purge-tk23-title-row-search.md)
- `562bbfb1` #251 **mdshared-ui**: A file drop as one `Event::FilesDropped` with the client point. [opt-in: `host::Config::file_drop_points`] [features/barbican-file-drop-point.md](features/barbican-file-drop-point.md)
- `dcf61ff1` #252 **mdshared-ui**: `seltext::rich::RichView` model (one row of rich selectable text) and `richtext::{lines, draw_decorations, inline_boxes}` (K-sel 1/3). [features/barbican-k-sel-rich-selectable-text.md](features/barbican-k-sel-rich-selectable-text.md)
- `bb29b269` #244 **mdshared-ui**: `controls::stackbar`, a stacked bar and its legend, and `a11y::image`. [features/tk21-stackbar.md](features/tk21-stackbar.md)
- `1d3c5207` #241 **mdshared-ui**: Rail `Look` opt-ins (icon inset, top pad, translucent hover, contrast floor, rule and pill measures) and a tip on labelled rows. [opt-in: `rail::Look`] [features/tk2b-rail-looks.md](features/tk2b-rail-looks.md)
- `26d957a4` #248 **mdshared-ui**: `flyout::popover`, a light-dismiss popover with keyboard focus back to the anchor (`open_scope_returning`, `Flyout::align`). [features/barbican-k-pop-popover.md](features/barbican-k-pop-popover.md)
- `16a1a69f` #240 **mdshared-ui**: A fixed Information fill for InfoBar, an opt-out of the accent tint (`InfoFill`, `InfoBar::info_fill`, `severity_colors_with`). [opt-in: `info_fill`] [features/tk25-info-fill.md](features/tk25-info-fill.md)
- `855d2a16` #239 **mdshared-ui**: A child the app primes itself can opt out of the #215 reveal, per child or per frame (`child_window::PresentOrder`). [opt-in: `PresentOrder::MoveThenPresent`] [platform: Windows] [features/barbican-child-present-order.md](features/barbican-child-present-order.md)
- `94b3943f` #230 **mdshared-ui**: Counts on selector-bar options (`segments::Segment`, `*_with`). [opt-in: the `*_with` calls] [features/tk10-segment-counts.md](features/tk10-segment-counts.md)
- `3a0012a4` #249 **mdshared-ui**: `feed::Feed`, a list of items of different heights that follows its end. [features/barbican-k-feed-feed.md](features/barbican-k-feed-feed.md)
- `d94c7f2f` #237 **mdshared-ui**: `stepper`, a row of steps with done/busy/current/pending/warning/failed/skipped marks, and `a11y::live_text` for polite announcements. [features/tk20-stepper.md](features/tk20-stepper.md)
- `dc78d37a` #231 **mdshared-ui**: `richtext::block` caret movement: bidi-aware left/right, word, line, goal x, grapheme (K-rich C/4). [features/k-rich-block-movement.md](features/k-rich-block-movement.md)
- `3640a337` #236 **mdshared-ui**: `treemap` (squarified or balanced layout, hit test, keys, Rest tile, `draw_tile`) and `a11y::tile_list`. [features/tk11-treemap.md](features/tk11-treemap.md)
- `eec430b5` #238 **mdshared-text**: Italic text leans: a real italic face when present, otherwise parley's synthetic skew applied by the glyph engine (and DirectWrite). [behaviour change: any app drawing italic runs in a face without an italic (e.g. Segoe UI Variable) now sees slanted glyphs; advances and layout unchanged] [features/k-italic-synthetic-slant.md](features/k-italic-synthetic-slant.md)
- `2a880d70` #228 **mdshared-ui**: A status chip with a tone and a leading glyph (`controls::display::StatusBadge`). [features/tk9-status-chip.md](features/tk9-status-chip.md)
- `80f8e921` #232 **mdshared-ui**: Overlay scrim and modal `Sheet` model (`overlay::{draw_scrim, scrim_alpha, sheet_card, Sheet, SheetOutcome}`). [features/tk14-sheet-scrim.md](features/tk14-sheet-scrim.md)
- `e3ecb149` #229 **mdshared-ui**: `richtext::block` drawing in three passes (background, text, caret) so the caller draws images between (K-rich B/4). [features/k-rich-block-drawing.md](features/k-rich-block-drawing.md)
- `9bc986be` #225 **mdshared-ui**: Tri-state tick in a table header, a mixed tick box, sort direction for UI Automation (`check`, `table`, `a11y`). [features/tk7-header-tick.md](features/tk7-header-tick.md)
- `dc4e428a` #227 **mdshared-ui**: Cell meter, a thin proportional bar for a table cell (`slider::draw_progress_with`, `ProgressLook`). [opt-in; `draw_progress` unchanged] [features/purge-tk8-cell-meter.md](features/purge-tk8-cell-meter.md)
- `9759382a` #226 **mdshared-ui**: `richtext::block`, a styled block shaped once and queried for hits, carets, selection rects, line metrics (K-rich A/4). [features/k-rich-block-layout-geometry.md](features/k-rich-block-layout-geometry.md)
- `b7414378` #224 **mdshared-ui**: Hatch fill and fitted dashed frames (`Painter::hatch`, `frame_dashed`, `stroke_path_dashed`, `tokens::hatch_ink`). [features/tk12-hatch-and-dashes.md](features/tk12-hatch-and-dashes.md)
- `cc79afc4` #223 **mdshared-ui**: Editable combo routed in one call, with per-row details, a check, undoable commit and a settings combo row (`ComboBox::on_event`, `with_details`, `Form::show_as_combo`). [opt-in] [features/barbican-k-combo-combo-host.md](features/barbican-k-combo-combo-host.md)
- `56dbab1c` #222 **mdshared-ui**: UI Automation nodes for open menus, cascades, dropdown/combo lists and the palette; requests behind a popup can be refused (`Tree::hide_behind`, `accepts`, `Request::node`, `Cx::accessibility_accepts`). [opt-in: feature `a11y`; refusal only when the app asks] [features/purge-tk5-popup-nodes.md](features/purge-tk5-popup-nodes.md)
- `024cdb81` #221 **mdshared-ui**: Stable undo step ids, heads, open/end step and opt-in undo events on `TextArea`, `TextField`, `FramedField` (`StepId`, `UndoEvent`, `DropReason`). [opt-in: undo events] [features/barbican-k-steps-undo-step-ids.md](features/barbican-k-steps-undo-step-ids.md)
- `ed64ed7f` #220 **mdshared-ui**: `scroll::BarPointer`, scrollbar thumb drag and track paging for any bar pair, used by `ScrollArea`. [features/tk4-scrollbar-pointer.md](features/tk4-scrollbar-pointer.md)
- `97161929` #219 **mdshared-ui**: The host reports each frame's present: number, success, Windows reveal result (`host::Presented`, `App::presented`, `Cx::next_frame`, `Cx::last_present`). [opt-in: implement `App::presented`] [features/host-present-result.md](features/host-present-result.md)
- `618b865e` #218 **mdshared-ui**: `rail`, a navigation rail collapsing from labels to icons; default look follows Purge's rev 4 mockup, the earlier drawing opt-in. [features/purge-tk2-rail.md](features/purge-tk2-rail.md)
- `d9b4e7cf` #217 **mdshared-ui**: Fourteen glyphs: SPARK, PAUSE, CLOCK, TREEMAP, DRIVE, KEY, WINDOW, HALF, DIAMOND, SHIELD, LOCK, FILTER, BOX, GEAR. [features/tk3-glyphs.md](features/tk3-glyphs.md)

### 2026-12-03

- `6ffdd627` #216 **mdshared-ui**: `TextArea::visible_range` and `range_rects_many`, marks over many words with one layout. [features/barbican-textarea-ranges.md](features/barbican-textarea-ranges.md)
- `ee4089cf` #215 **mdshared-ui**: Host present order: a native child leaving or entering its slot no longer shows the window's old pixels for a frame (reveal before move). [behaviour change: default for every app with native children; opt-out added later in #239] [platform: Windows] [features/barbican-child-present-order.md](features/barbican-child-present-order.md)
- `981538d1` #214 **mdshared-ui**: A fill that fades over frosted chrome without a step (`Painter::rbox_a_over_chrome`, `fill_a_over_chrome`). [opt-in] [platform: Windows] [features/barbican-blend-over-mica.md](features/barbican-blend-over-mica.md)
- `3d1bae23` #213 **mdshared-ui**: Property grid typography: size and colour of labels and notes, size and tint of icons. [opt-in: `propgrid` builder options] [features/barbican-propgrid-typography.md](features/barbican-propgrid-typography.md)
- `2f897611` #212 **mdshared-ui**: Dropdown reports a re-pick of the chosen option, and a placeholder with no choice yet (`Dropdown::reselect`, `with_placeholder`). [opt-in] [features/barbican-dropdown-reselect.md](features/barbican-dropdown-reselect.md)
- `6777aaf6` #211 **mdshared-ui**: `glyph::MAIL`, an envelope.
- `f43818df` #210 **mdshared-ui**: Batch: property grid row parts (lead icon, note, trailing button), dropdown colour dots (`Dropdown::with_dot`), cascade placement (least width, right alignment, slide-to-fit, high contrast) and cascade levels (filtered levels, late children). [opt-in: each builder] [features/barbican-q5-propgrid-row-parts.md](features/barbican-q5-propgrid-row-parts.md), [features/barbican-q6-dropdown-dot.md](features/barbican-q6-dropdown-dot.md), [features/barbican-q7a-cascade-placement.md](features/barbican-q7a-cascade-placement.md), [features/barbican-q7b-cascade-levels.md](features/barbican-q7b-cascade-levels.md)
- `c96c09c9` #207 **mdshared-ui**: Text area caret height and anchor, and the line box at the caret (`TextArea::caret_height`, `caret_anchor`, `caret_line_box`). [opt-in] [features/barbican-q4-textarea-caret.md](features/barbican-q4-textarea-caret.md)
- `0ee4adb1` #206 **mdshared-ui**: Undo/Redo in the toolkit's own fields: settings text rows, palette query box, menu filter. [opt-in] [features/barbican-q3-toolkit-field-undo.md](features/barbican-q3-toolkit-field-undo.md)
- `e7b3391c` #203 **mdshared-ui**: Undo and Redo rows in a field's edit menu (`TextField::edit_menu`, `FieldInput::undo_rows`). [opt-in: `undo_rows`] [features/q8-field-undo-rows.md](features/q8-field-undo-rows.md)
- `915d8384` #201 **mdshared-ui**: `Bubble::tip_shortcut_beside`, a shortcut tip to the right or left of its anchor. [features/tip-shortcut-beside.md](features/tip-shortcut-beside.md)
- `1cc03cec` #202 **mdshared-ui**: Date picker time-list cell of the caller's width (72 px minimum). [opt-in] [features/q1-time-cell-width.md](features/q1-time-cell-width.md)
- `0ac71897` #199 **mdshared-ui**: Minor review fixes (InfoBar action with id `u32::MAX`, glow mask size, held keys, small state slips); field undo: a caret move ends the typing step. [behaviour change: fixes; field undo step boundaries] [features/astra-minor-fixes.md](features/astra-minor-fixes.md)
- `9cc85a22` #196 **mdshared-pty**: A Windows batch file runs by its full path through the system's `cmd.exe` with `/v:off`; a `%` in its path is refused; names with an extension are tried with `.exe`/`.com`, never `.cmd`/`.bat`. [behaviour change: some batch launches that worked before are refused] [platform: Windows] [features/pty-batch-guard-2.md](features/pty-batch-guard-2.md)

### 2026-12-02

- `76cd9958` #198 **mdshared-app**: Undo reads and removes a file through one handle and writes an unsigned record through the held library; library pinning by path; bins asked what they can give back. [behaviour change: undo hardening, no signature change] [features/runs-undo-confine-2.md](features/runs-undo-confine-2.md)
- `55e2b213` #197 **mdshared-app**: Cargo-built detection in `updater::installed_files` needs cargo's layout and its exact `CACHEDIR.TAG`, read bounded. [behaviour change: fewer false "cargo build" detections] [platform: Windows] [features/updater-cargo-detect-2.md](features/updater-cargo-detect-2.md)
- `9fec10aa` #195 **mdshared-ui**: `shadow_with` keeps every caller's strength pixel for pixel at scale 1; only the shadow scale acts on it (corrects #187). [features/shadow-scale-exact.md](features/shadow-scale-exact.md)
- `0a9acfe9` #194 **mdshared-ui**: Seven state fixes: drag card panic, open dropdown/menu button now take `MenuKey`, `Text`, `Preedit` while open, stale lists and drags; undo/redo do nothing while a field is secret. [behaviour change: `Dropdown::input_event`/`MenuButton::input_event` return `Taken` for those events while open] [features/astra-d-state-fixes.md](features/astra-d-state-fixes.md)
- `752c30ad` #191 **mdshared-ui**: One call routes a window event through a `Dropdown` or `MenuButton` (`input_event`). [opt-in] [features/dropdown-menubutton-input-event.md](features/dropdown-menubutton-input-event.md)
- `d95af317` #192 **mdshared-ui**: The Menu key: `host::Event::MenuKey`, `keys::is_menu_key`, `keys::opens_context_menu`. [action: apps with context menus may open them on `MenuKey`] [features/menu-key.md](features/menu-key.md)
- `e099826e` #190 **mdshared-ui**: `TextArea::menu`/`menu_mut` hand the caller the open edit menu to place and draw. [features/textarea-menu-accessor.md](features/textarea-menu-accessor.md)
- `1ccac9ef` #189 **mdshared-ui**: Link-coloured, activatable values in a property grid. [opt-in: per row] [features/propgrid-link-values.md](features/propgrid-link-values.md)
- `755a0428` #188 **mdshared-ui**: Settings row overflow button with full menu items, or a press only reported for the app's own menu. [opt-in] [features/row-controls-more-menu.md](features/row-controls-more-menu.md)
- `3059a833` #187 **mdshared-ui**: Shadows at a scale below 1 are that share as dark on light and dark pages (`gfx::set_shadow_scale`). [behaviour change: apps that set a shadow scale below 1 get darker/more even shadows than before] [features/shadow-scale-exact.md](features/shadow-scale-exact.md)
- `065efe88` #186 **mdshared-ui**: Date picker list of times, adding and removing a time. [features/datepicker-time-list.md](features/datepicker-time-list.md)
- `816ef344` #185 **mdshared-ui**: A drag image of the app's own beside the pointer (`dnd::Drag::card_image`). [opt-in] [features/dnd-card-image.md](features/dnd-card-image.md)
- `449ef167` #184 **mdshared-ui**: A tooltip with a greyed keyboard shortcut after its label (`Bubble::tip_shortcut`). [features/tip-shortcut.md](features/tip-shortcut.md)
- `cf841b92` #183 **mdshared-ui**: Rich rows at every level of a cascade, and `Cascade::keeps_open`. [features/cascade-marked-rows.md](features/cascade-marked-rows.md)
- `10f64098` #182 **mdshared-ui**: The text area's caret is as tall as the text, not the line, when the caller sets a line height. [behaviour change: only for apps that set the K-lh line height] [features/k-caret-textarea-caret-height.md](features/k-caret-textarea-caret-height.md)
- `0ef5bbca` #181 **mdshared-ui**: Settings form row marks: a note, a disabled row with its reason, a read-only value, a forced dropdown. [opt-in] [features/form-row-marks.md](features/form-row-marks.md)
- `0948bc70` #180 **mdshared-ui**: Undo and redo in single-line fields (`TextField::set_undo`, `FramedField::with_undo`). [opt-in] [features/k-undo-single-line-fields.md](features/k-undo-single-line-fields.md)
- `6b3433c4` #179 **mdshared-ui**: InfoBar actions in a column beside a multi-line message (`InfoBar::side_actions`). [opt-in] [features/k-ib-infobar-side-actions.md](features/k-ib-infobar-side-actions.md)
- `078d097b` #177 **mdshared-ui**: mdmail batch: inline settings knobs (K-set), mail knobs (rows of own heights, one-line menu rows, split-button corners, 72 px footer, current row, hint pill/chip, columns, colour dots, menu filter field), Files table look, fixed-label property grid, muted icon on subtle buttons, one scale for every shadow (K-files, K-shadow). [opt-in: each knob; `gfx::set_shadow_scale`] [features/kset-inline-settings-knobs.md](features/kset-inline-settings-knobs.md), [features/kmail-mail-knobs.md](features/kmail-mail-knobs.md), [features/kfiles-files-and-shadow.md](features/kfiles-files-and-shadow.md)

### 2026-12-01

- `d3a46f41` #173 **mdshared-app**: An unsigned undo removes nothing for good outside the library (OH2). [behaviour change: undo safety] [features/i14-signed-run-records.md](features/i14-signed-run-records.md)
- `1b6cd823` #170 **mdshared-ui**: InfoBar F: primary action, "..." overflow menu (`overflow_after`, `overflow_menu`, `OVERFLOW_ID`), one-line rule for `inline_actions`; and an Info bar's fill now follows the accent. [opt-in: overflow] [behaviour change: with a non-default accent the Info bar fill is tinted toward the accent; default accent unchanged; `inline_actions(true)` bars that are not one line move actions to a bottom row] [action: do not use `u32::MAX` as an action id] [features/infobar-f-overflow-and-bottom-row.md](features/infobar-f-overflow-and-bottom-row.md)
- `a8d9b294` #169 **mdshared-ui**: The default focus look of text boxes is an accent border plus a 2 px inner glow (no bottom bar) in `FramedField`, `ComboBox`, `NumberField`, `TokenField`, `DatePicker`, the hex field and paged settings text rows. [behaviour change: visible in every app drawing these controls; pixel tests need updating] [features/focus-g-inner-glow.md](features/focus-g-inner-glow.md)
- `488febba` #171 **mdshared-pty**: A batch file named with trailing spaces or dots still runs through `cmd.exe` (quoting guard). [platform: Windows] [features/t2-pty.md](features/t2-pty.md)
- `c0eb97db` #168 **mdshared-app, mdshared-ui**: Builds on Rust 1.99.1 and 1.100; a cargo-built executable is told by its `CACHEDIR.TAG` and Windows self-update skips it. [behaviour change: `installed_files` returns `None` for a cargo build] [platform: Windows]
- `f70174ed` #167 **mdshared-app**: A line of three backticks with a backtick after them opens no fence (CommonMark) in `split`, the answer reader and `parts`. [behaviour change: split/parts results for such lines]
- `1f5e9567` #165 **mdshared-ui**: Layout cache bounded by its text and keeps live entries when it turns over; a text area's menu paste is always an edit.
- `38ed4245` #163 **mdshared-app**: An unknown self is an unknown key owner (run-record signing).
- `c499ab4c` #166 **mdshared-md-render, mdshared-text**: A paragraph with more styled runs than parley holds is drawn, not a panic.
- `a131bae5` #164 **mdshared-ui**: Splitter strip never longer than a fractional area; date picker leaves Mac Control-key chords to the caller.
- `4969c96a` #162 **mdshared-ui**: `termview` keeps one even translucent backdrop and lifts dim ink instead of boxing it. [behaviour change: translucent terminal drawing] [features/cs1-translucent-terminal-background.md](features/cs1-translucent-terminal-background.md)
- `201a3736` #144 **mdshared-ui**: Rich toasts (glyph, action, countdown, close) and a toast stack (`overlay::toast_with`, `toast_stack`). [features/barbican-k-d-rich-toasts.md](features/barbican-k-d-rich-toasts.md)
- `4c70007a` #161 **mdshared-ui**: A menu wider than 420 px when asked, and an InfoBar's own glyph (`Menu::max_width`, `InfoBar::icon`). [opt-in] [features/barbican-k-mw-k-ibi-menu-width-infobar-icon.md](features/barbican-k-mw-k-ibi-menu-width-infobar-icon.md)
- `f38d4028` #157 **mdshared-ui**: Line height for `TextArea`, a face for `FramedField`, a leading icon for `button::draw_with_icon`. [opt-in] [features/k-lh-face-ibtn-composer-options.md](features/k-lh-face-ibtn-composer-options.md)
- `4846d49c` #143 **mdshared-ui**: InfoBar action kinds, actions on the title row, a meta line and a slot. [opt-in] [features/barbican-k-c-infobar-layout.md](features/barbican-k-c-infobar-layout.md)
- `02d07bbd` #154 **mdshared-ui**: Inline settings page row kinds: theme cards, layout previews, swatches, icon buttons, `Style::on_pill`, `card_fill`. [opt-in] [features/ka-settings-pictures-and-row-kinds.md](features/ka-settings-pictures-and-row-kinds.md)
- `1d3793ce` #150 **mdshared-ui**: Reopen/open-documents handlers are called with no lock held (files asked for during the closure kept; `on_open` installs once); the macOS tray checks the main thread first. [behaviour change: fixes re-entrancy deadlocks] [platform: macOS]
- `7b442850` #160 **mdshared-ui**: Host child ids are unique in the process, not restarted per host. [behaviour change: ids from a second host no longer repeat the first's]
- `bd6bda6c` #158 **mdshared-ui**: Background-window keep checks its extended-style write, and the host refuses to open a window it could not keep in the background. [behaviour change: `Config::background` windows may fail to open instead of silently not staying back] [platform: Windows] [features/host-background.md](features/host-background.md)
- `c21e1eb0` #156 **mdshared-text**: DirectWrite texture size overflow checks, a failed loader reset discards the cache, COM guard. [platform: Windows] [features/ts6-directwrite.md](features/ts6-directwrite.md)
- `d8c4e6d6` #155 **mdshared-ui**: Table rows with a marked selection and a check box column. [opt-in] [features/table-rows-and-check-column.md](features/table-rows-and-check-column.md)
- `de5d1b79` #145 **mdshared-ui**: The settings form drawn inline as a page, groups in cards (`settings::Form::inline`). [opt-in] [features/ka-inline-settings-page.md](features/ka-inline-settings-page.md)
- `dd98f550` #151 **mdshared-fetch**: The resolver threads a DNS timeout leaves running are bounded (32).
- `7562e55b` #153 **mdshared-ui**: `tokenfield`, chips that take the keyboard inside a text field. [features/tokenfield.md](features/tokenfield.md)
- `d805ad0c` #152 **mdshared-ui**: `LongText` measures the paragraph before the caret's before taking its top; a press keeps lines where drawn.
- `dc643a3e` #142 **mdshared-app**: `parts` files a tight list item by item, keeping markers that cannot interrupt a paragraph. [behaviour change: parts filing of lists] [features/parts-filing-note-parts.md](features/parts-filing-note-parts.md)
- `a3e40c70` #148 **mdshared-ui**: Windows tray reads old-form callbacks, owns its window class (retried), ignores `WM_CLOSE`, is destroyed before its state on any loop end. [platform: Windows]
- `f29dd1fa` #132 **mdshared-app**: `notify` 8.2.1 → =9.0.0 (both pins). [action: an app that depends on `notify` itself must move to 9.0.0 too, or carry two copies]
- `00806a76` #149 **mdshared-app**: A signing key whose owner cannot be told is left alone; the owner is asked of the handle that read it. [features/i14-signed-run-records.md](features/i14-signed-run-records.md)
- `4956cb82` #146 **mdshared-app**: Undo holds the library folder from before its plan; on Unix it refuses a link under a folder's name. [behaviour change: undo hardening] [features/i14-undo-folder-link-refused.md](features/i14-undo-folder-link-refused.md)
- `da16939a` #147 **mdshared-fetch**: A plainly local URL is refused with `Error::Private` before any proxy is chosen, on every redirect hop. [behaviour change: local URLs fail even through a proxy unless `allow_private`] [platform: Linux, macOS (libcurl)] [features/r3-private-url-behind-proxy.md](features/r3-private-url-behind-proxy.md)
- `577b2ae3` #141 **mdshared-ui**: Menu danger, heading, two-line and multi-check rows. [opt-in] [features/barbican-k-e-menu-rows.md](features/barbican-k-e-menu-rows.md)
- `37d33b50` #140 **mdshared-ui**: A framed field's underline edge (`FramedField::with_underline_edge`). [opt-in] [features/barbican-k-b-field-underline-edge.md](features/barbican-k-b-field-underline-edge.md)
- `59aa4655` #139 **mdshared-ui**: `combo`, an editable combo box (a text field joined to a suggestion list). [features/combo-box.md](features/combo-box.md)
- `79e7fb92` #137 **mdshared-ui**: `datepicker`, a date field with a month calendar popup and an optional time field. [features/datepicker.md](features/datepicker.md)
- `20e7fc83` #136 **mdshared-ui**: `controls::number`, a number field with step buttons. [features/number-field.md](features/number-field.md)
- `7c20a5d6` #135 **mdshared-ui**: `propgrid`, a label and value grid with selectable values. [features/cs9-propgrid.md](features/cs9-propgrid.md)
- `b960f4b3` #134 **mdshared-ui**: `taskbar`, a count badge over the taskbar button, and `mdshared_ui::Image`. [platform: Windows] [features/taskbar-count-badge.md](features/taskbar-count-badge.md)

### 2026-11-30

- `c323535b` #121 **mdshared-ui, mdshared-text**: The host gives back buffers and caches while a window is minimized or hidden (`Gfx::release_caches`, `TextEngine::clear_cache`). [opt-in: `host::Config::release_when_hidden(true)`] [features/host-release-when-hidden.md](features/host-release-when-hidden.md)
- `cbd6dae9` #120 **mdshared-app**: macOS bundle update checked, locked (`flock`) and swapped in one step, refusing translocated or read-only copies (`bundle`); the update manifest may state a size, checked before the hash. [behaviour change: macOS bundle installs follow the new order; apps change no line] [platform: macOS] [features/mu1-macos-update-safety.md](features/mu1-macos-update-safety.md)

### 2026-11-29

- `c5053ef3` #118 **mdshared-ui**: Tray on macOS (NSStatusItem, `set_template_icon`) and `open_documents::on_reopen`. [platform: macOS] [features/w10-macos-tray.md](features/w10-macos-tray.md)
- `b380d61f` #123 **mdshared-ui**: `seltext::LongText`, long read-only text that shapes only what shows (1 MB first frame 2 ms instead of 215). [features/p7-seltext-long-text.md](features/p7-seltext-long-text.md)
- `cf64faac` #124 **mdshared-app**: Run records are signed; undo acts only on a record this account wrote, and undo of unsigned records is link-proof. [behaviour change: undo refuses or limits hand-made/unsigned records; no signature change] [features/i14-signed-run-records.md](features/i14-signed-run-records.md)
- `7613c966` #125 **mdshared-ui**: Popups say whether they took the pointer, so the list below stays unlit (`popup::PointerOutcome`, `route_pointer`). **(The old pin.)** [features/popup-pointer-routing.md](features/popup-pointer-routing.md)
- `02f332eb` #119 **mdshared-text**: Glyphs rasterised by DirectWrite on Windows, on by default (`set_directwrite_default`, `MDSHARED_DIRECTWRITE`); text comparison sheet. [behaviour change: Windows text looks different] [platform: Windows] [features/ts6-directwrite.md](features/ts6-directwrite.md)
- `c63bd4d0` #111 **mdshared-ui**: `textarea`, a multi-line plain text area with undo and find. [features/k9-textarea.md](features/k9-textarea.md)
- `abb554af` #115 **mdshared-app, mdshared-fetch, mdshared-md-render**: Release builds ignore developer env hooks (the update manifest's variable and `MDV_ENGINE`, unless the application calls `mdshared_app::updater::allow_manifest_env()` or `mdshared_md_render::engine::allow_engine_env()`), unique temp files and cleanup of crash leftovers, lossless hand-over paths (ask before sending a document beside a raw path), the private-address rule widened (benchmarking, multicast, broadcast), WinHTTP fails rather than connect unpinned. [behaviour change: security tightening] [features/r3-document-and-release-reach.md](features/r3-document-and-release-reach.md)
- `43edb1f7` #112 **mdshared-ui**: Host windows that stay in the background (`host::Config::background`). [opt-in] [features/host-background.md](features/host-background.md)
- `8f0c57aa` #114 **mdshared-md-engine, mdshared-md-render, mdshared-pty, mdshared-term**: pty close order, REP cap, local links, export images; the engine's stall hook only with `test-hooks`, and the engine limits its own memory. [behaviour change: engine memory limit] [features/r3-review-minors-36-38-45-51-52.md](features/r3-review-minors-36-38-45-51-52.md)
- `57de8c60` #116 **mdshared-ui**: A field typed into before its first draw asks for a frame; caret blink without `Cx` documented. [behaviour change: framed field with no rectangle requests a redraw on change] [features/field-early-keys-and-blink.md](features/field-early-keys-and-blink.md)
- `2b3d610d` #113 **mdshared-ui**: `sections`: append, insert and remove rows and groups without a rebuild. [features/l2-sections-append.md](features/l2-sections-append.md)
- `c4240195` #117 **mdshared-ui**: A tooltip or any bubble beside an anchor (`overlay::beside`, `Bubble::tip_beside`) and a small corner badge (`controls::display::BadgeSize`, `draw_badge_sized`). Re-land after the reverts below. [features/overlay-tip-beside.md](features/overlay-tip-beside.md), [features/controls-small-badge.md](features/controls-small-badge.md)
- `30f3dcda` #107 **mdshared-ui**: `dnd`, drag and drop inside a window, and host events for files dragged in from the system. [features/k8-drag-and-drop.md](features/k8-drag-and-drop.md)
- `43ea2e0b` #105 **mdshared-ui**: `Cx::gfx` lends the window's `Gfx` outside draw; a hosted framed field redraws only itself and its edit menu. [features/l18-cx-gfx-framed-field.md](features/l18-cx-gfx-framed-field.md)
- `18473379` #103 **mdshared-ui**: A real WebView2 as a K3 native child (example `webview_child`; `CaptureSource::Child`). [platform: Windows] [features/k3-webview2-layout-slot.md](features/k3-webview2-layout-slot.md)
- `1939812b` #106 **mdshared-ui**: `rename`, a text field over a row or cell to rename in place; `TextField` selects a chosen range from code. [features/l5-rename.md](features/l5-rename.md)
- `f4ea5ed7` #104 **mdshared-ui**: `outline`, a tree of the caller's own nodes; a splitter pane that folds to a strip (`Splitter::collapses_to`). [features/outline-tree.md](features/outline-tree.md), [features/splitter-collapses-to.md](features/splitter-collapses-to.md)
- `13512b17` #102 **mdshared-ui**: Focus pane groups: F6/Shift+F6 between a window's panes (`focus`). [opt-in: declare groups] [features/focus-pane-groups.md](features/focus-pane-groups.md)
- `6c3f53f8` #96 **mdshared-ui**: Input-method focus and preedit in the host. [opt-in] [platform: Windows] [features/k10-ime.md](features/k10-ime.md)
- `b06c4e91` #101 **mdshared-ui**: The tray is sound when entered again during its menu. [platform: Windows] [features/tray-menu-reentry.md](features/tray-menu-reentry.md)
- `fb8e29e3` #100 **mdshared-ui**: A sturdier tray on Windows. [platform: Windows] [features/tray-sturdier-windows.md](features/tray-sturdier-windows.md)
- `e1083416` #99 **mdshared-ui**: Colour picker tells an explicit Apply from a dismissal; `settings::Form::set_edit_labels`. [opt-in] [features/colour-picker-explicit-apply.md](features/colour-picker-explicit-apply.md), [features/settings-edit-menu-labels.md](features/settings-edit-menu-labels.md)
- `15ee7d75` #91 **mdshared-ui**: Native child windows in host layout slots (K3). [opt-in: `Config::native_children(true)`, `Cx::register_child_with_bounds`] [platform: Windows first] [features/k3-child-windows.md](features/k3-child-windows.md)
- `e7342ff4` #95 **mdshared-app**: `start_parts` refuses a hard link between the source and a note on Windows too. [platform: Windows] [features/windows-file-identity.md](features/windows-file-identity.md)
- `1fe58d68` #88 **mdshared-ui**: `Form::picker_focus`, and an outside press on an untouched colour picker changes nothing. [behaviour change: fix] [features/colour-picker-focus.md](features/colour-picker-focus.md)
- `8ce2789d` #98 **mdshared-ui**: One lock around every macOS pasteboard call. [platform: macOS]
- `e6656372` #97 **mdshared-app**: `parts` guards an open fence inside a list item, and `* * *` opens no list. [behaviour change: parts filing]
- `574a2e6b` #92 **mdshared-ui**: `edit_menu_bounds` on `FieldInput`, `Palette` and `PlanScreen`, for damage. [features/l21-field-edit-menu-damage.md](features/l21-field-edit-menu-damage.md)

### 2026-11-28

- `2a680b67` #89 **mdshared-app, mdshared-md-core**: `parts`, the contract of filing one note's parts into existing notes. [features/parts-filing-note-parts.md](features/parts-filing-note-parts.md)
- `f56b237e` #94 **mdshared-ui**: Radio marks for menu items and context-menu nodes. [opt-in] [features/menu-radio-marks.md](features/menu-radio-marks.md)
- `11088fa2` #93 **mdshared-ui**: Everyday controls (buttons, check boxes, radio groups, chips, badges, cards, dividers, avatars, dashboard tiles) and `FramedField` text through `FieldInput`. [features/k4-everyday-controls.md](features/k4-everyday-controls.md), [features/k4-everyday-controls-second-slice.md](features/k4-everyday-controls-second-slice.md), [features/k4-controls-review-fixes.md](features/k4-controls-review-fixes.md)
- `7abcde0a` #87 **mdshared-app**: A run record of kind parts and its undo. [features/parts-filing-note-parts.md](features/parts-filing-note-parts.md)
- `89b0a13d` #90 **mdshared-ui**: The palette's card shadow skips what the card covers (faster draw).
- `dd16f286` #86 **mdshared-ui**: `Bubble::tip_wrapped`, a tooltip of more than one line that fits the window. [features/overlay-wrapped-tooltips.md](features/overlay-wrapped-tooltips.md)
- `2f1ea5e4` #84 **mdshared-text, mdshared-ui**: `Image::scaled` without a full-size buffer; thumbnails use it. [features/rf3-image-scaled.md](features/rf3-image-scaled.md)
- `b8c95a4e` #85 **mdshared-app**: Single-instance hand-over fixes (S1, S4-S10; `port_file` restored). [features/single-instance-handover-review.md](features/single-instance-handover-review.md)
- `f379d39a` #83 **mdshared-app, mdshared-md-core, mdshared-ui**: AppImage updates survive a hard-linked `.old` and filesystems without flock; paste takes a bounded first line (also from secret fields); task toggles use the decoded-text limit; a click in a field's padding stays a click. [behaviour change: fixes] [features/review-updater-textfields-plan-toggles.md](features/review-updater-textfields-plan-toggles.md)
- `4d25fa4a` #81 **all crates**: Review fixes I16-I18, I26-I27 and minors: D-Bus calls time out, notification signals in order, a late close keeps a replacement, exact dependency pins in fetch. [behaviour change: fixes] [platform: Linux for D-Bus] (described broadly)
- `aff4312c` #80 **mdshared-text, mdshared-ui**: Draw with a fixed list of font files (`fixed_fonts`, `Gfx::with_fonts`). [opt-in] [features/tk1-fixed-font-files.md](features/tk1-fixed-font-files.md)
- `d789e8ec` #71 **mdshared-ui**: The settings colour row's hex field on the pointer route. [features/l15-settings-colour-hex-field.md](features/l15-settings-colour-hex-field.md)
- `84c0fc8f` #69 **mdshared-ui**: `host::Event::PressLost`; palette, settings and plan screen cancel a lost press; palette query box and plan rename field on `FieldInput` via new pointer routes; `colour_picker::hex_field_area`. [deprecated: `Palette::press`/`pointer_move`, `PlanScreen::press`/`pointer`, use `pointer_press`, `pointer_motion`, `pointer_release`, `secondary_press`, `key_with_menu`] [action: handle `PressLost`] [features/l17-press-lost.md](features/l17-press-lost.md)
- `e59b2c2c` #68 **mdshared-ui**: `textfield::FieldInput`, all of one field's input in one model, and the edit menu in the app's words. [deprecated: `TextField::press`, `drag`, `select_word_at`, use `FieldInput`] [features/l14-field-input.md](features/l14-field-input.md)

### 2026-11-27

- `48eedb88` #67 **mdshared-app**: Review fixes I12, I13, I15 (moves). (described broadly)
- `446d9201` #66 **mdshared-ui**: Review fixes I20-I25. (described broadly)
- `7a345365` #64 **mdshared-md-core, mdshared-md-preview, mdshared-md-render**: Review fixes I2-I5, I7 in Markdown parsing and rendering. [behaviour change: rendering fixes]
- `ffffe3e7` #63 **mdshared-app**: Hand-over authentication (registration beside settings with host id, private scratch dirs, machine-scoped Windows registration) and Linux updater identity checks (AppRun binding, squashfs geometry). [behaviour change: hand-over requests are authenticated; not checked here whether a sister app on an older pin still interoperates] [features/single-instance-handover-review.md](features/single-instance-handover-review.md)
- `e951766d` #62 **mdshared-md-core, mdshared-ui**: Task toggles write only the box the page shows; Paste works in secret fields again.
- `b2b36354` #61 **mdshared-fetch, mdshared-md-core, mdshared-md-render**: The three blocking findings of the full review. (described broadly)
- `7da7b22f` #60 **mdshared-ui**: Settings text rows get mouse editing and the edit menu. [behaviour change: automatic for settings forms] [features/settings-text-rows-mouse-editing.md](features/settings-text-rows-mouse-editing.md)
- `c2b981a8` #59 **mdshared-ui**: Apply and Cancel in the colour picker popup. [behaviour change: picker needs Apply] [features/colour-picker-apply-cancel.md](features/colour-picker-apply-cancel.md)
- `3057a650` #58 **mdshared-text**: Hinted outlines fit in skrifa's pedantic mode.

### 2026-11-26

- `7fd559f3` #53 **mdshared-md-***: Renderer review blockers: image input and engine payload caps, clipboard offsets inside UTF-8 rejected, invalid frame dimensions rejected. (described broadly)
- `906d7c7d` #55 **mdshared-ui**: Mouse selection and a context menu for `TextField` (bidi hits, bounded paste, secrets). [features/textfield-mouse-editing.md](features/textfield-mouse-editing.md)
- `54a7e84b` #56 **mdshared-text**: Hinted fits and glyph masks bounded.
- `b841c477` #54 **mdshared-app**: `dirwatch` review fixes: bounded backlogs and rescans, identity check on Unix, teardown off the caller, periodic full reads. [features/f2-dirwatch.md](features/f2-dirwatch.md)
- `fbfc5eeb` #52 **mdshared-text, mdshared-ui**: Translucent terminal fixes: glyphs contained in cells, frost key honoured in page fades, premultiplied ink. [features/cs1-translucent-terminal-background.md](features/cs1-translucent-terminal-background.md)
- `33e94cac` #50 **mdshared-md-core, -md-engine, -md-engine-proto, -md-preview, -md-render, mdshared-app**: The Markdown page renderer moved from mdview into the toolkit (five new crates); `mdshared-app` gains features `full` (default) and `mdshared-md-preview` gains `server`. [opt-in: `default-features = false` on mdshared-app for parse-only users; `server` on md-preview] [features/x13-markdown-page-renderer.md](features/x13-markdown-page-renderer.md)
- `137121c6` #49 **mdshared-text**: Vertical-only hinting for sharper text at whole device sizes. [behaviour change: text pixels] [features/text-vertical-hinting.md](features/text-vertical-hinting.md)
- `5665039d` #47 **mdshared-ui**: Translucent terminal background over the window backdrop (`draw_screen_with_background`, `BackgroundOpacity`). [opt-in] [platform: Windows] [features/cs1-translucent-terminal-background.md](features/cs1-translucent-terminal-background.md)
- `2d40e079` #46 **mdshared-term, mdshared-ui**: A terminal cursor style the app chooses. [opt-in] [features/cs2-terminal-cursor-style.md](features/cs2-terminal-cursor-style.md)
- `c0a41e7d` #45 **mdshared-app**: `dirwatch`, a watcher that says what changed in one folder. [features/f2-dirwatch.md](features/f2-dirwatch.md)
- `d1cca336` #43 **mdshared-app**: `dirlist`, a folder's entries sorted, filtered and kept in step with the disk. [features/f1-dir-listing.md](features/f1-dir-listing.md)
- `05278934` #38 **mdshared-ui**: Rich text and wavy underlines through the painter (`richtext`). [features/k7-rich-text.md](features/k7-rich-text.md)
- `df8d4e1e` #42 **mdshared-ui**: Host named timers, a hidden window and separate damage regions. [features/k1-host-timers-hidden-window-damage.md](features/k1-host-timers-hidden-window-damage.md)
- `6ea12cad` #39 **mdshared-ui**: `picture`, images kept at their drawn size, with a decoder slot. [features/k14-pictures.md](features/k14-pictures.md)
- `017cbd20` #40 **mdshared-ui**: `Cascade::cancel_wait`, so Escape and Left drop a waiting pointer change. [features/submenu-escape-closes-submenu.md](features/submenu-escape-closes-submenu.md)
- `c625655f` #37 **mdshared-ui**: `scrollarea`, a scroll area for dialogs and panes. [features/k11-scroll-area.md](features/k11-scroll-area.md)
- `425f1847` #36 **mdshared-ui**: `system_is_dark` reads the Linux portal off the UI thread (first call as before, 5 s timeout). [platform: Linux] [features/x9-system-is-dark-off-ui-thread.md](features/x9-system-is-dark-off-ui-thread.md)
- `ac4e4e56` #35 **mdshared-pty, mdshared-ui**: `termview` terminal grid drawing (T1) and the new `mdshared-pty` pseudo-terminal crate (T2). [opt-in: feature `term`] [features/t1-terminal-grid.md](features/t1-terminal-grid.md), [features/t2-pty.md](features/t2-pty.md)
- `fe45b5aa` #33 **mdshared-ui**: A page switch that survives a resize (`PageTransition::fits`, `rebase`). [features/x10-page-switch-resize.md](features/x10-page-switch-resize.md)
- `36d945aa` #34 **mdshared-ui**: `layout`, rows and columns of boxes by pure arithmetic. [features/k5-layout.md](features/k5-layout.md)
- `9b7af5db` #32 **mdshared-term**: A selection that follows its text, and words across a soft wrap (`select`). [features/t6-selection-follows-text.md](features/t6-selection-follows-text.md)
- `09b01c1a` #31 **mdshared-ui**: No one-frame hover flash at the start of a title-row fade. [behaviour change: fix] [features/d4-title-row-hover-flash.md](features/d4-title-row-hover-flash.md)
- `53194a5e` #28 **mdshared-app**: The pool cancels by key and drains in the order asked. [opt-in] [features/x5-pool-cancel-and-ordered-results.md](features/x5-pool-cancel-and-ordered-results.md)
- `ff4b484b` #29 **mdshared-ui**: A second launch's hand-over reaches a winit window. [features/p8b-handover-to-winit-window.md](features/p8b-handover-to-winit-window.md)
- `95bbf875` #30 **mdshared-ui**: No drag cursor and no row caret while a colour picker is open. [features/colour-picker-while-open.md](features/colour-picker-while-open.md)
- `f94d1b6b` #27 **mdshared-ui**: A veil strength for the window backdrop (roadmap X11). [opt-in]
- `8d35a074` #24 **mdshared-ui**: Fixes from wiring 535ad4c: no wait for the lift when nothing moves, `pages::Form::menu_rect`, `menu_bounds`, `CARD_RADIUS`, `Tooltip::waiting`.

### 2026-11-25

- `6017fcde` #25 **mdshared-ui**: A colour row with an in-form picker in the settings form. [opt-in] [features/l10-colour-row-picker.md](features/l10-colour-row-picker.md)
- `11fbb933` #23 **mdshared-ui**: Draggable number rows in the settings form (`Form::make_draggable`). [opt-in] [features/l10-drag-number-rows.md](features/l10-drag-number-rows.md)
- `535ad4ce` #20 **mdshared-ui**: `Stack::with_wait_for_lift`, a new toast waits for the others to lift. [opt-in]
- `f45a71ce` #19 **mdshared-ui**: `anim::Stack` replace, remove, bring back, cap; `overlay::TOAST_H`.
- `4b85ffa7` #18 **mdshared-ui**: The paged settings form in motion. [features/l10-paged-settings-motion.md](features/l10-paged-settings-motion.md)
- `2a6b8266` #17 **mdshared-ui**: A tree disclosure turned by the caller's motion (`glyph::draw_disclosure_animated_with`, `disclosure_turn_with`).
- `e6c7d299` #16 **mdshared-ui**: `Tooltip::hover_at`, the delay counted from the pointer coming to rest.
- `6ec1dee7` #15 **mdshared-ui**: `document::MENU` enters in 117 ms. [behaviour change: menu entrance timing for document presets]
- `a3bfca4b` #14 **mdshared-ui**: The settings form in motion, and a number row shown as a slider. [features/l10-settings-form-motion.md](features/l10-settings-form-motion.md)
- `02a52be6` #13 **mdshared-ui**: The tree's disclosure chevron turns as a folder opens (`Painter::icon_rotated`, `glyph::draw_disclosure`). [features/x3-tree-disclosure.md](features/x3-tree-disclosure.md)
- `48eb3cef` #12 **mdshared-ui**: md apps' motion: animation groups, menu hover/palette/notice-bar motion, `anim::Stack` toasts, title-row hover fades, document presets, a shared tooltip model. [features/animation.md](features/animation.md)
- `80fa8b4b` #11 **mdshared-ui**: Menu look (`menu::Look`), soft shadows (`Painter::soft_shadow`), `appearance`, menu entrances, `Painter::round_off`, a form's lighter backdrop. [opt-in] [features/l11-menu-look.md](features/l11-menu-look.md), [features/l12-soft-shadows-and-settings-style.md](features/l12-soft-shadows-and-settings-style.md), [features/l12-look-as-user-setting.md](features/l12-look-as-user-setting.md), [features/l12-menu-text-size-and-lead-column.md](features/l12-menu-text-size-and-lead-column.md)
- `294d330a` #9 **mdshared-ui, mdshared-app, mdshared-fetch, mdshared-text**: Animation (`anim`), the window host (feature `host`), accessibility (feature `a11y`), notifications (feature `notify`), media session (feature `media-session`), `focus`, `seltext`, `single_mutex` (Windows), `infobar`, `flyout`, `expander`, `link`, `segments`, `dropdown`, `toggle`, high-contrast `tokens`, caret blink at the system rate, `tray`, `window_state`, `submenu`. [opt-in: the features] [features/animation.md](features/animation.md), [features/w1-window-host.md](features/w1-window-host.md), [features/w8-accessibility.md](features/w8-accessibility.md), [features/dropdown-and-toggle.md](features/dropdown-and-toggle.md), [features/p7-selectable-text.md](features/p7-selectable-text.md), [features/p8-single-instance-mutex.md](features/p8-single-instance-mutex.md), [features/purge-fast-track-smaller-pieces.md](features/purge-fast-track-smaller-pieces.md), [features/roadmap-foundations-and-music-player-pieces.md](features/roadmap-foundations-and-music-player-pieces.md), [features/pieces-for-the-next-applications.md](features/pieces-for-the-next-applications.md) (described broadly)
- `ac9fde1c` **mdshared-app**: `runs::Kind::Notes` for mdedit's Write notes (older builds list such records as written by a newer version).
- `81010792` **mdshared-app**: Move them in leaves an original the library already lists as it is. [behaviour change: fix]
- `a2a3a108` **mdshared-app**: `UndoReport::led_to` lists copies kept because a kept note still leads to them.
- `83d3e5f9` **mdshared-app**: Undo keeps a copy that a note it kept still leads to.
- `08b59e76` **mdshared-app**: Move them in keeps a staying file's pictures and checks its record's size.
- `60eeb51d` **mdshared-app**: Move them in (`copy_in::move_plan`), its record and its undo.
- `6762fff1` **mdshared-app**: Copy in plans each picture once; undo keeps a copy whose original is gone.
- `068d7f30` **mdshared-app**: `copy_in::take_back` is public.
- `b5ebec66` **mdshared-app**: `moves::copy_in`: copies planned and written, and their undo.
- `50e34011` **mdshared-app**: `runs::Kind::Links`, a run of links with its record and undo.

### 2026-11-24

- `ef888147` **mdshared-app**: Fixes of the audit-4 review (S1-S3, T6, RB3, RB5): `rewrite_fits` measures the longest state; undo leaves files a later run names.
- `00bcf4ca` **mdshared-app**: A section name of only dots is dropped (`Plan::move_to_section`). [behaviour change: fix]
- `dbd4faa0` **mdshared-app**: `paths::comparable` folds a `..` after a missing folder. [behaviour change: fix] [platform: Linux, macOS]
- `f0f81593` **mdshared-app, mdshared-ui**: Audit-4 fixes: `files::replace`, `runs::rewrite_fits`, `RECORD_FULL`, `State::UndoPending`, `paths::comparable`, `put_note` refusals.

### 2026-11-23

- `0984eed0` **mdshared-app**: `runs::Kind::Markdown` and `write_note`, a record kind for a note a model wrote.
- `aebab84f` **mdshared-app**: `library::put`, `dir_for`, `pref_in`, `dir_from_settings`, `put_note`.
- `38fa7b87` **mdshared-app**: `runs::Kind::Rewrite`, a rewrite's record holds each file's original for undo.

### 2026-11-22

- `c51b8622` **mdshared-app**: `html_md` ends a stray table row at the next block. [behaviour change: fix]
- `5c25b31a` **mdshared-ui**: `Menu::chosen` and `Menu::pointer` ignore a row that names no item (no out-of-bounds abort when items shrink while open). [behaviour change: crash fix]
- `f85ee883` **mdshared-app**: `Request::closed` (`?closed`), a sender says it closed its view of a file or document. docs/SISTER.md
- `e7362210` **mdshared-app**: `html_md` output capped (8x input, 64 KiB); past the cap a paste takes the plain text. [behaviour change]
- `eddd4c46` **mdshared-ui**: `platform::clipboard_html` and `cf_html::fragment`, reading HTML from the clipboard. [features/html-md-rich-text-paste.md](features/html-md-rich-text-paste.md)
- `c62c47e8` **mdshared-app**: `html_md::to_markdown`, HTML to Markdown for a rich-text paste. [features/html-md-rich-text-paste.md](features/html-md-rich-text-paste.md)
- `be0192d4` **mdshared-app**: Undo of a move puts a link back to its words even when it would still lead there.
- `df3fb183` **mdshared-app**: `moves::carry`, a moved note carries its pictures and its other links are rewritten.
- `8614deac` **mdshared-ui**: The Recycle Bin (`platform::recycle`, `recycle_refusal`, `open_recycle_bin`) and the plan card's box. [opt-in: Cargo feature `recycle`]
- `9d61d76d` **mdshared-ui**: The plan card can show a plan from the AI (`ai_offer`, `set_ai_plan`, `ai_notice`). [opt-in]
- `c9f587d9` **mdshared-app**: `split::answer`, the AI's split plan read and checked.
- `ecfcdf92` **mdshared-app**: `library::tree`, the library pane's rows (moved from mdedit).
- `842ec3f1` **mdshared-ui**: `plan`, the plan card (moved from mdedit; `Init` takes `Arc<dyn split::Lines>`).
- `7bf45ecc` **mdshared-app**: `split`, the split checker (moved from mdedit).
- `8395f913` **mdshared-ui**: `Item::dropdown()`, a choice that stays a dropdown whatever its option count. [opt-in]
- `9df8bc80` **mdshared-ui**: `settings::pages::Form`, the settings form as pages beside the single-page form.
- `9545607d` **mdshared-app**: `runs` (run record and undo) and `moves` (Move the notes), moved from mdedit-core.
- `a3157074` **mdshared-app**: A closed stderr no longer ends the app when an update check or install fails. [behaviour change: crash fix]
- `b4b21824` **mdshared-app**: `add_note_in_group`/`move_note_in_group` place a section-less note before the first section (`add_note` unchanged).

### 2026-11-21

- `a2a20316` **mdshared-app**: A four-byte non-ASCII name is no longer cut mid-character (device-name check crash). [behaviour change: crash fix]
- `fb7777c5` **mdshared-app**: Paths compared part by part, so separators no longer decide. [behaviour change: fix]
- `ecef6294` **mdshared-app, mdshared-ui**: A library of more than 512 files says what it left out; the disabled button draws as the editor does.
- `c603b239` **mdshared-app**: A worker handle with progress and cancel, and a writer that never replaces a file.
- `b6617c77` **mdshared-ui**: A tick box, a segmented switch, a disabled dialog button, strikethrough, a monospace face and equal-row list arithmetic.
- `074e462d` **mdshared-app**: One name rule for group, section and note (`%` replaced, device marks). [behaviour change: library file names]
- `f75b4c5c` **mdshared-app**: A group may name its folder with a `home:` line; folder names for a heading path.
- `1a35e26d` **mdshared-app**: `library::section_line`; section writers take a line.
- `fada09b3` **mdshared-app**: Library writers a pane needs (remove, rename, set path, sections, group, move).
- `163a4033` **mdshared-ui**: Pane head switches and a second head for panes with faces (`draw_head` as it was).
- `f7a60a0e` **mdshared-app**: `brief`: the last-tab help line fits the settings form.
- `e7f6e61f` **mdshared-app**: `brief`: the switch that counts the last tab like the rest.
- `2a7dfb6c` **mdshared-app**: Library headings nest, so a group is a tree (`Entry.sections`, `Group.sections` as paths). [action: code reading `sections` as flat names must handle paths]
- `bb33a59c` **mdshared-app**: A note's path uses the system separator.
- `f10cf518` **mdshared-app**: A group keeps its headings, so a note can go under an empty one.
- `c559922d` **mdshared-app**: `library`, the notes library.
- `cb0ffd3c` **mdshared-app**: `folder_lock` (one window per settings folder) and `settings::read`/`read_patiently` (an unreadable file is an error).
- `26f9e322` **mdshared-app**: `brief` focus lines carry the path as `settings::encode_path` writes it.
- `38e613ef` **mdshared-app, mdshared-ui**: `brief` moved into mdshared-app; the clock takes any `Clone` id.
- `e9a0a766` **mdshared-ui**: `brief`, the focus clock and the rule for leaving out tabs barely looked at.
- `8b73e01b` **mdshared-app**: Updater syncs staged files to disk before the swap.
- `75ddc1aa` **mdshared-app**: `settings::write_atomic` syncs the temporary before the rename.

### 2026-11-19

- `5a481b93` **mdshared-app**: Updater: more executables beside the app in a format-2 manifest (`App::extras`). [opt-in: `App::extras`; publish `manifest: 2`]
- `1cc5220e` **mdshared-ui**: A settings jump to a missing category is no jump.
- `f36af6fe` **mdshared-ui**: A category jump before layout waits for it (was a panic). [behaviour change: crash fix]
- `19348d30` **mdshared-ui**: Secret text fields drawn as dots, never copied or cut (`Row::Text(..).secret()`, `TextField::set_secret`). [opt-in]

### 2026-11-18

- `49de4ecf` **mdshared-ui**: The single-page settings form may use the window's height less its margin.
- `5b9cf6c0` **mdshared-ui**: `stale`, offering to close tabs not opened for a week of use, and an offer bar.

### 2026-11-17

- `6dcaf7f4` **mdshared-ui**: `pins`, the pinned-tab rules both apps keep.

### 2026-11-16

- `51e76049` **mdshared-app, mdshared-ui**: Crash reports (panic, or a Windows fault) for the next start, a crash bar, `restore_engine` at launch.
- `d7754930` **mdshared-ui**: A pin glyph drawn in place of a pinned tab's close button.
- `9c65431a` **mdshared-app, mdshared-ui**: IME compositions drawn in text boxes; macOS updates replace the `.app` bundle from the release zip and restart. [platform: macOS for updates]
- `b3e04ee8` **mdshared-ui**: macOS open-documents handler installed at will-finish-launching (files from `open -a` reach the app). [platform: macOS]
- `cb0a4808` **mdshared-ui**: macOS quality of life: system double-click/blink timings, `reduces_motion`, `note_recent_document`, title double-click, edited dot, pinch zoom, full screen. [platform: macOS]
- `9ff952ad` **mdshared-ui**: macOS work area keeps off the menu bar and Dock (`place::work_area`, `place::inset`). [platform: macOS]
- `e97fc1fb` **mdshared-ui**: macOS menu bar (app, Edit, Window), Quit reaching the app as `AppCommand::Quit`, files from Finder. [platform: macOS] [action: handle `AppCommand::Quit`]
- `6b0086bc` **mdshared-ui**: macOS keys: `Mods::ctrl` is Command, `Mods::control` the Control key; Mac labels, input methods, native title bar, system fonts. [platform: macOS]

### 2026-11-15

- `d1409912` **mdshared-app**: macOS folder watch trusts the folder's time, not FSEvents' created flag. [platform: macOS]
- `e6394183` **all crates**: Builds and checks on macOS (zbus/portal Linux-only; AppKit winit/rfd, arboard, FSEvents; open/reveal via `open(1)`; dark mode). [platform: macOS]
- `d955a488` **mdshared-ui**: Snap flyout on a restored window; side-by-side keeps a maximized window's normal rectangle. [platform: Windows]
- `065cbdcc` **mdshared-ui, mdshared-app**: Window backdrop on KDE Plasma Wayland (`blur`, `frost::BlurSystem`, `Frost::wants_alpha`). [platform: Linux KDE] [features/blur-kde-plasma-backdrop.md](features/blur-kde-plasma-backdrop.md)
- `6cc1b4bd` **mdshared-ui**: `snap::set_maximize_button_rect`, the Windows 11 snap-layouts flyout over a hand-drawn maximize button. [opt-in] [platform: Windows] [features/snap-layouts-flyout.md](features/snap-layouts-flyout.md)
- `b731c620` **mdshared-ui**: Menu access keys (`Menu::access_keys(true)`, `Menu::access_key`). [opt-in] [features/menu-access-keys.md](features/menu-access-keys.md)
- `5c64301b` **mdshared-highlight**: Vue and Svelte highlighting (`scan::sfc`, fences `vue`, `svelte`). [features/highlight-vue-svelte.md](features/highlight-vue-svelte.md)
- `6249cd1b` **mdshared-app**: The receiver hands over `?unplace`.
- `c8ee8429` **mdshared-app, mdshared-ui**: A window remembers where it was before a side-by-side preview placed it; `?unplace` asks the other app to go back.
- `11563a35` **mdshared-ui**: A single-page settings form may be 720 px tall.
- `95d813b1` **mdshared-app, mdshared-ui**: `frost::Frost` (window backdrop setting state), restart wording in the update bar, sister column is a byte in the line, live preview of unsaved text.
- `54dc388f` **mdshared-ui**: `platform::open_file`, open a local file with its default app for listed extensions.
- `a2a45d54` **mdshared-app, mdshared-ui**: `foldersearch` (walk, matching lines, caps, streaming worker); palette literal lists, heading/note rows, marks, streamed append, custom footer, `label_of`.
- `34541cf8` **mdshared-ui**: `set_clipboard_html`, text and HTML on the clipboard together.
- `a7bc20e8` **mdshared-ui**: `settings::Form::single_page`, headings without the category list. [opt-in]
- `c8b7d972` **mdshared-ui**: Client-drawn shadow edge bands weaken toward the corners (no step). [behaviour change: shadow pixels] [platform: Linux]

### 2026-11-14

- `e3d381b3` **mdshared-ui**: `corners::setting_help`, what the platform does with the Corners setting.
- `673226a7` **mdshared-ui**: Rounded window corners: `Corners` setting, corner mask, client-route cut with shadow, DWM preference, `Frame::preview`.
- `ce1345d2` **mdshared-app, mdshared-text**: `shared_fonts` applies fallbacks on Windows too; `canonical_or_absolute` of a missing file canonicalizes its folder. [behaviour change]
- `7cd6461b` **mdshared-ui**: Icons for the Markdown commands (bold, italic, code, strikethrough, heading, table).
- `9222f966` **mdshared-app**: A request receiver is handed folders too; paths-only receivers still get files only.
- `d44bc14c` **mdshared-ui**: Palette shows no footer count while a message row stands in for results.
- `090d4da2` **mdshared-ui**: Icons for the line commands (sort, reverse, remove duplicates, join).
- `bbb1c7a5` **mdshared-text, mdshared-ui**: `emoji_presentation_runs`/`push_emoji_runs` put colour emoji families first (off Windows); chrome text uses it. [platform: Linux, macOS]
- `99f810c1` **mdshared-app**: `sister::alive(name)`, is a sister window answering.
- `1e39bc19` **mdshared-ui**: Shadow `Auto` uses KWin's protocol where it exists, the client margin elsewhere. [platform: Linux]
- `a3e2ef0f` **mdshared-app**: Sister live text with a request (`?text=`, 2 MiB cap) and `?live=off`.
- `4bd7dc84` **mdshared-ui**: Shadow entry point with a client-drawn route (Wayland margin, X11 extents). [opt-in: Cargo feature `client-margin`] [platform: Linux]
- `4c6549db` **mdshared-ui**: `place`: the KWin script cuts to the screen the rectangle lands on. [platform: Linux KDE]
- `50743453` **mdshared-app, mdshared-ui**: Sister hand-off (`find`, `Request`, `open`, `send`, `?key=value` lines older receivers skip); `place` (halves, `work_area`, `set`; KWin on Wayland).
- `9c1290b1` **mdshared-app, mdshared-ui**: A tooltip is never narrower than its text; the not-installed message names the AppImage off Windows.
- `d6e6cf19` **mdshared-app, mdshared-ui**: Command palette and settings form; fuzzy matching.
- `6ef96240` **mdshared-ui**: `shadow::Shadow`, KWin's shadow protocol for undecorated Wayland windows. [platform: Linux KDE]
- `c71c27bf` **mdshared-ui**: Menu check mark has its own column before the icons. [behaviour change: menu layout]
- `20ac56f6` **mdshared-ui**: A checked menu item keeps its icon, accent on a tinted box. [behaviour change: menu look]
- `8445f114` **mdshared-ui**: 52 more icons; the menu's check mark is one of them.
- `84de734a` **mdshared-ui**: `desktop_entry`: `update-desktop-database`, `make_default`/`is_default` for mimeapps.list, shared MIME lists. [platform: Linux]
- `d5622462` **mdshared-ui**: `system_is_dark` reads the settings portal off Windows (500 ms limit, cached 1 s). [platform: Linux]
- `1c9c8665` **mdshared-text**: Fallback families for emoji, symbols and Han (`add_fallbacks`, `EMOJI_FAMILIES`). [platform: Linux, macOS]
- `37df4eb2` **mdshared-ui, mdshared-text**: Window identity (app id, WM_CLASS, X11 icon), the AppImage desktop entry; `decode_png_rgba`. [platform: Linux]
- `7b2d44f8` **mdshared-app**: Self-update of an AppImage (`$APPIMAGE`). [platform: Linux]
- `2d310e9e` **mdshared-ui**: Non-blocking file dialogs (`pick_files_async`, `pick_folder_async`, `pick_save_async`).
- `87a199b7` **mdshared-fetch**: libcurl transport off Windows (dlopen at run time). [platform: Linux, macOS]

### 2026-11-13

- `f49edd3b` **mdshared-ui**: A menu that fits stays where it was opened, even in the title row. [behaviour change]
- `971f1bef` **mdshared-ui**: `Menu::scroll_to_end`.
- `98e27210` **mdshared-ui**: `Menu::place_in` an area below the title row; a taller menu scrolls.
- `24865c59` **mdshared-ui**: `menu::row_span`, a row's offset and height (plus clippy).
- `1c3710a1` **mdshared-app**: Look for a newer version at every launch, not once a day. [behaviour change]
- `63acf557` **mdshared-highlight**: Scanners for TypeScript, Dart, Zig, SCSS, Less, INI and CMake.
- `870d620a` **mdshared-ui**: Own stroked icons, the same on every system (38 chrome icons). [behaviour change: icon look]
- `1e244ec3` **mdshared-ui**: Linux clipboard (arboard) and a built-in Fluent icon font off Windows. [platform: Linux]
- `b74e8cbb` **mdshared-ui**: `Menu::above`, a menu that stands on its anchor.
- `1edc80fa` **mdshared-app**: `wiki`: wiki-link targets, a light link scan, a note index with backlinks.
- `f9131ed9` **mdshared-app**: `places`, the position left in each file.
- `b8ebb4f7` **mdshared-highlight**: Line-comment markers for the scanned languages.
- `03d6f721` **mdshared-highlight**: `Language::line_comment`.
- `78bb63c1` **mdshared-highlight**: Kotlin, Swift, PowerShell and Dockerfile scanners.
- `a74aca4b` **mdshared-app**: The updater's threads (`spawn_at_launch`, `spawn_check`, `spawn_install`) and `unix_now`.
- `f92f90fc` **mdshared-app, mdshared-fetch, mdshared-ui**: `update`, `selfupdate`, `updater` (in-place updating) and the `mdshared-fetch` download crate.
- `e93719bf` **mdshared-app, mdshared-ui**: The watcher follows folder listings (`set_folders`); the tree's `watched_dirs` is public.

### 2026-11-12

- `09576bc1` **mdshared-highlight**: Incremental line highlighter with checkpoints, language lookup by path, TOML.
- `44cf29f3` **mdshared-highlight**: Incremental module interface (stub).
- `1720df58` **mdshared-app, mdshared-ui, mdshared-text**: `mdshared-app`: paths, files, recents, settings, single instance, file watching; tree takes a boxed filter.
- `b14c377c` **mdshared-ui**: Glyphs, scrollbar, title-row pieces, panes, bubbles, dialog frame, resize bands (moved from mdview).
- `39a8fc88` **mdshared-ui**: gfx, theme, menu, textfield, platform, tree, key parser (moved from mdview).
- `6e75dfe6` **mdshared-text, mdshared-highlight**: Moved from mdview's render crate.

## Skipped (not app-facing)

Docs, roadmap, catalogue and sibling-pin records: 1d016345 #318, 7ea13023 #313, 7804f59a #314,
88114730 #307, 43306a17 #259, dabc805a #256 (doc comments only), 43185c3c #234, f53e9b2e #200,
b09de40c #193, aa57e481 #176, 1a70cd79 #127, d57fe5e9 #126, 9efd2e78 #122, 40da056e #110,
31444ec9 #109 (feature-file split, unsafe allow-list script), 165fab75 #82, 7ebf4a97 #73,
01d2213d #72, 53c37da8 #70, 15f01384 #65, a1ebad60 #51, e06d8db5 #48, 649cd8df #44,
81f22e40 #26, b1182337 #21, 7cd7332d, c0bce5ce (revert of 7cd7332d), 09c67cd4, d1330b0e,
681baf8c, 912dd4fd, ec30bc94, 61514b3e, 2caa9300, 00d4a371, 9e9fcf7d, b5fe4023 (SECURITY.md).

CI, tests, examples and dependency-lock-only: c7c302a3 #300, d589cff0 #278, fe45c34a #108,
fcd22d2a #138, 6b759880 #133, a554abfd #159 (webview example), 1588e0f7 #41, 081d413e #57,
25df1874 #128 (regex-syntax, ratex-parser lock bump), 131110ca #2, c8aa7ffc, e263d89b,
935ccbc2, 7a6f0132, 2fc4c6be, 7db7a105, 8e75bffb, 42a2260f, bbd34060, 0ee4713b, 2f409f49,
fce8c8e7, 67c86db0, aacba515 (one reason sentence reworded).

Reverted and re-landed (net effect in c4240195 #117): a5d987a5, c3f6b568, 822763c3, a4e1c036.
