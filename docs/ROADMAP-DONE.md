# Roadmap record: what was built, and the rows as they stood

**This is not the plan.** The open work is in [ROADMAP.md](ROADMAP.md). This is the roadmap as it
stood on 2026-12-22, kept whole so that an id named in the code, a feature note or an application's
docs can still be looked up. Do not claim, add or update rows here.

The gaps between the toolkit as it is ([CATALOGUE.md](CATALOGUE.md)) and what the applications
need: mdmix now, then a music player, a file manager and a terminal emulator. Written
2026-11-24 from a survey of the crates, after the first batch of that survey was built (`fmt`,
`select`, `table`, `grid`, `splitter`, the painter's shapes, `slider`, `commands`, `pool`,
`mdshared-term`); updated the same day with the owner's decisions and the order of work.

This file is the one place the plan lives. Notes kept elsewhere (an agent's scratch folder, a
chat) are not the plan: copy anything that matters here.

## Where it stands (2026-12-22)

The statuses below were compared with the merged pull requests on this day.

- **Finished:** nearly everything the music player, Purge and mdmail (once Barbican) asked for,
  the animation module, the Markdown packages, composition layers (J1) and the picture checks
  (PV1, PV3 to PV5).
- **Left for the file manager:** F3 (file operations with undo), F5 (shell icons), F8 to F10,
  L8 (dragging files out).
- **Left for the terminal and Claude Switch:** T3, T5, T7, the rest of T8, X7, and the open
  CS rows.
- **Left in the window host, menus and text:** W1b, W9, W11, W15, L9, L19, K-j, TK5b, the rest of
  W8 (Linux and macOS), W10 part 2, and TS2 to TS5 on Linux and macOS.
- **Left on macOS:** M1 (the media session).
- **Known faults and debts:** PV2, I6, H1, GC1, TF1, TG1, R4 to R7, SZ1, X12, FG2,
  K-range-fixture, and the "Wanted" lines of the sections near the end (undo of filed notes,
  frosted menus, the updater, high contrast on Linux).
- **Needs a person or a real machine:** X1, X2, AI1, MU2, IB2, the last of K3, and what each feature note says
  nobody has seen in a window.
- **Optional, deferred or only a maybe:** K2, K6, K12, K13, X6; F7, F11 and M6 (deferred by the
  owner); the CA rows not marked done.

Looked up in the code on this day and still open: PV2, W9, W15, L8, L9, L19, F3, F5, T3 to T5,
CS3, CS6, CS7, CS10 to CS18, CS21 to CS26, K-j and K-range-fixture. The other open rows keep the
status they had.

## How to claim an item
1. Change its **Status** from `open` to `claimed: <who>, <date>` in a commit of its own on
   your branch, so two agents do not build the same thing. If it is already claimed, pick
   another or ask the owner.
2. Read the modules under **Builds on** and the rules in [../AGENTS.md](../AGENTS.md) and
   [NEW-MODULE.md](NEW-MODULE.md).
3. Items marked **owner decides** in the Deps column need an answer before any code: a new
   dependency, or a choice that changes what the applications look like.
4. When done: Status `done: <commit>`, and anything left over becomes a new row.
5. A piece goes to `main` once one application really uses it and it has been reviewed; it is
   marked provisional in the catalogue until a second application uses it.

Sizes are for the model, its drawing, tests and docs together: **S** up to about 300 lines,
**M** about 300 to 1,000, **L** 1,000 to 3,000, **XL** more, or several systems' glue.
Risk is how likely the piece is to need rework once a person uses it: **low** (pure
arithmetic), **medium** (feel, or one system's API), **high** (three systems' APIs, or
something that cannot be tested headless).

## Decided by the owner (2026-11-24)

| Question | Answer |
|---|---|
| Reject partial vertical hinting (TS1) | 2026-11-26: use `skrifa = "=0.44.0"` directly in `mdshared-text` for pedantic glyph draws. Match the version already resolved for swash; do not add a second version. |
| Markdown viewing (X13) | 2026-11-26: “markdown viewing is useful for many apps. shared it is.” Move the page renderer into this toolkit. |
| JPEG and other decoders (F6, M5, F5) | `zune-jpeg =0.5.15`, pure Rust, behind the image module's decoder slot |
| Accessibility (W8) | AccessKit: `accesskit` + `accesskit_winit`, behind an opt-in feature `a11y` |
| WinRT for the media session (M1) and notifications (W7) | The `windows` crate at `=0.62.2` (already in `Cargo.lock` through fontique) with the WinRT features, behind opt-in features (`media-session`, `notify`); on macOS `objc2-media-player` and `objc2-user-notifications` 0.3 (the objc2 0.6 family); on Linux MPRIS and `org.freedesktop.Notifications` over zbus, which is there |
| Files and images on the clipboard (L9) | Hand-written formats, no new crate |
| The tray icon (W6) | Hand-written per system, no new crate: `Shell_NotifyIcon`, StatusNotifierItem over zbus, `NSStatusItem` through objc2-app-kit (the agent's choice; no dependency involved) |
| Unicode widths for the terminal (T4) | 2026-12-22 (the owner agreed): the `unicode-width` crate, `=0.2.3`. Before that: a table generated into the source |
| The shell's context menu for files, audio decoding | Deferred (rows F7 and M6) until the owner says otherwise |
| The order of work | The music player's pieces first (the owner, 2026-11-24: mdmix is made usable from what exists by its own session), then the file manager and the terminal, one application's batch at a time (below) |
| How the work is run | Since 2026-11-25 (the owner): the coordinating agent, three Claude Opus jobs, one Claude reviewer (high effort, read-only) and two DeepSeek Flash jobs on safe items, all run through opencode; risky items stay with the coordinating agent. Before that (2026-11-24): at most three agents |

F2 dirwatch: notify can silently miss events on Windows; the toolkit re-reads periodically and restarts the watch rather than wait for an upstream fix (owner, 2026-11-26).

`feat/hosted` (unfinished, a local branch on the owner's PC, never merged) is a Win32 "hosted mode" for a
component that draws into a window whose loop belongs to another program. It is not the base of
the window host W1, which is for the applications' own winit loops; its placement rules (screen
coordinates, the nearest monitor, `WM_DPICHANGED`, never restore minimised) are the ones W3 keeps.

## The order of work

| Phase | What | Items |
|---|---|---|
| B | **Barbican first** (the owner, 2026-11-26: "put barbican top, we'll resume that later"): ahead of every other phase once work on it resumes, which the owner will say; fast-tracked since 2026-11-25; milestone by milestone, BT1 first (below) | K5, K11, K7, K14, K1, K4, K3, K8, K9, K10 |
| P | **Purge fast track** (the owner, 2026-11-25), ahead of the rest: merge `feat/anim` to `main` (done, #9, `294d330a`), then W8 (Windows UIA at Purge's scope), W1 (one window), W5b, X8, P1-P7, P8 last and optional; the consumer is `examples/purge_shape.rs`; the checks C1-C3 below | W8, W1, W5b, X8, P1-P8 |
| 0 | The animation module's review fixes | done, merged in #9 (`294d330a`); the breaking changes for mdmix are listed in [features/animation.md](features/animation.md#the-reviews-fixes-2026-11-24-6027946bc8fa9f), "The review's fixes" |
| 1 | **Music player**, one item at a time, in this order: the seek bar, cover art and its colours, meters with the waveform and spectrum, the knob and fader, JPEG and the thumbnail cache, the media session; then sectioned lists, cursors, the horizontal scrollbar and theme tokens; then the menu's look, which mdplay's mockup asked for (the owner, 2026-11-24), and the look as a user setting | M3, M5, M2, M4, F6, M1, L2, W4, L3, W5, L11, L12 |
| 2 | **mdmix's further pieces**, when mdmix asks for them (it is made usable from what exists first, by its own session): submenus, window state, tray and notifications, focus | L1, W3, W6, W7, W2 |
| 3 | **File manager** | F1, F2, F3, F4, F5, L5, L6, L7, L8, L9, L4 |
| 4 | **Terminal** | T2, T1, T3, T4, T6, T7, T5 |
| CS | **Claude Switch** (the owner, 2026-11-26): the gaps its authors worked around and the font settings it asked for, when convenient; CS1 and CS2 first (below) | CS1-CS18 |
| any | When an application asks for it | W1 (once a second application would share it), W8 (after W2), W9 (before a first release), the X items |

## Shell and window

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| W1 | **A shared window host.** The loop every application rewrites: winit events reduced to the toolkit's own (pointer, key, wheel, text, focus, scale), the softbuffer present, damage rectangles, timers (caret blink, tooltip delay, the animator's deadline in one `WaitUntil`), the hidden first frame. `docs/PLAN.md` step 4. The applications plug regions into it | XL | high | none (winit, softbuffer are there; softbuffer becomes a real dependency behind a feature) | `anim::Animator::end_frame`/`wake_at`/`blink`, `window`, `chrome`, `corners`, `shadow`; two real loops to read: mdview's and mdedit's `app.rs` | done at Purge's scope (one window): `host`, feature `host`, written by Claude Opus 5.5; the rest is W1b |
| W1b | **The rest of the window host.** Tabs and several windows; on Linux a backdrop, which needs a present with alpha (stock softbuffer presents Xrgb8888, so frosted chrome is black); on macOS the native frame's specifics, the menu bar and the open-documents event; key releases | L | high | none | `host`, `shadow`, `menu_bar`, `open_documents`; mdview's and mdedit's loops | open. Regions with their own damage, once part of this item, are done: K1, merged in #42 (`df8d4e1`). The Linux shadow and rounded corners are done: feature `host-shadow` (with `client-margin` for the margin and corners), [features/w1b-host-linux-shadow.md](features/w1b-host-linux-shadow.md) |
| W2 | **Focus model.** Which widget has the keyboard, Tab order, focus rings on keyboard use only, focus scopes for a dialog or a menu, return of focus when one closes | M | medium | none | `settings::Form` (has its own focus), `textfield`, `slider::Look::focused`, `check::Tick::focused` | done: `focus` (86efedd), written by DeepSeek Flash, reviewed |
| W2-index | **Index focus declarations for large lists.** Preserve the original ID bounds and duplicate behavior; index accessibility lookups too | S | low | W2, W8 | `focus`, `a11y` | done in #299 (`26cd96b5`): opt-in `Focus::new_indexed` and indexed `a11y::Tree::get_mut`; [feature note](features/focus-registry-index.md) |
| W3 | **Window-state persistence.** Position, size, maximized and the monitor they belong to, as settings lines; restored on screen, on a monitor that still exists, at the right scale | S | medium | none | `mdshared_app::settings`, `place::work_area` | done: `window_state` (9dcb256), written by DeepSeek Flash, reviewed (the fallback made the nearest monitor) |
| W4 | **Cursors.** One enum of the cursors the widgets ask for (resize east-west for `table` and `splitter` edges, text, hand, grab, not-allowed) and the hit that picks one, so the loop sets it in one place | S | low | none | `table::HeaderHit`, `splitter::Splitter::hit`, `window::edge_at` | done: `cursor` (fcee44c), written by DeepSeek Flash, reviewed |
| W5 | **Theme tokens.** The palette as named tokens with an accent taken from the system (optional), high-contrast variants, and sizes (radius, row height, text sizes) that the widgets read from one place. Opt-in; its defaults reproduce `LIGHT` and `DARK` exactly | M | medium | none (the look changes only for an application that opts in) | `theme::Palette`, every `draw_*` | done: `tokens` (ae06eee); the system's accent and high contrast in `platform`; Linux portal reads unverified |
| W6 | **Tray icon and its menu.** For a player or a control panel that keeps running with its window closed | M | high | decided: hand-written per system | `menu::Item` for the items' data, L1 | done: `tray` (bc1295e); Linux unverified; macOS and what is left are W10 |
| W7 | **Notifications.** A system toast (output switched, track changed, copy finished), with actions where the system has them | M | high | decided: `windows` WinRT feature, objc2-user-notifications 0.3, zbus | `platform`, zbus | done: `notify`, feature `notify` (c3f3f8d); Linux unverified, macOS open |
| W8 | **Accessibility.** A tree of roles, names and values for screen readers (UI Automation, AT-SPI, NSAccessibility), fed from the same models that draw | XL | high | decided: AccessKit behind `a11y` | every model; W2 first | Purge scope (Windows UIA) done in #9 (`294d330a`): module `a11y`, `examples/purge_shape.rs`, `tests/uia/purge_shape.ps1` (50 checks pass on the host, 2026-11-25, after the audit's fixes); several rows cannot be selected through UIA (AccessKit 0.25.2 makes Select, AddToSelection and RemoveFromSelection one click; a rig uses Ctrl+click or keys), see [features/w8-accessibility.md](features/w8-accessibility.md); the tree builds on Linux and macOS, nothing serves it there; not tried with Narrator; AT-SPI and macOS adapters open |
| W9 | **Translations.** Every text the toolkit itself draws goes through a table an application can replace; plural forms; `fmt` taking a locale's separators | L | medium | none | `fmt`, `overlay`, `notice`, `settings`, `stale` | open |
| W10 | **The tray where W6 stops short.** Sözlük closes and minimises to the tray (2026-11-28), and two gaps of `tray` keep it from doing so everywhere. (1) macOS: `Tray::new` answers `Unsupported` (`NSStatusItem` through objc2-app-kit, as decided for W6), so Sözlük greys its tray switches there. (2) Linux: the StatusNotifierItem registers with the `StatusNotifierWatcher` once, in `Tray::new` (`tray/sni.rs`), and not again when the watcher restarts (a panel restart, a shell reload, a watcher that comes up after the application at login). The icon is then gone while the application thinks it is there, and a window hidden to the tray has no way back. Windows does the same job with `TaskbarCreated` (`tray/win.rs`). Wanted: watch the watcher's name on the bus (`NameOwnerChanged`) and register again when it comes back, and tell the application when the icon is gone or back (an `Event` beside `Clicked`, so it can show its window). Also still open from W6: the Linux backend has not been tried against a real tray | M | medium | none (zbus is there; objc2-app-kit decided) | `tray`, W6, `host` (`Cx::show_window`) | (1) done in #118 (`c5053ef3`) (`tray` on macOS, with `Tray::set_template_icon` for the menu bar's one-colour style, and `open_documents::on_reopen`; run on CI's macOS 15 runner, not by a person on a Mac: [features/w10-macos-tray.md](features/w10-macos-tray.md)); (2) and the Linux try open |
| W11 | **A truthful `Presented::ok` on Windows (mdmail, 2026-12-04).** softbuffer 0.4.8's win32 `present_with_damage` calls `BitBlt` on its own DCs and discards the result, so `ok` can be true with the old pixels still shown; `GdiFlush`, `GetLastError` and a pixel read-back cannot stand in (see [the feature](features/host-present-result.md#what-ok-cannot-see-on-windows)). Wanted, opt-in (a `Host` builder method that defaults to off): the host owns the Windows `BitBlt`: it copies the bitmap to the window's DC itself, one `BitBlt` per damage rect built as `platform/child_window/win32.rs::blit` does (masks, alpha byte, `SRCCOPY`), checks each result, and feeds a pure function from the per-rect results to `Sent` (unit-tested). Cost: new `unsafe` in a file already on the unsafe list; either a second per-frame copy, or skipping softbuffer's present on Windows (then the host owns `ValidateRect` too, and frost key-out and alpha must match softbuffer exactly); needs a real-window look by a person. Alternative or companion: an upstream softbuffer fix (return the `BitBlt` result from the win32 present), which would also need the pin to move; a `[patch]` of softbuffer is not wanted, since every pinning app would carry it | M | medium | none | `host` (`host/frame.rs::present`, `host/presents.rs`), `platform/child_window/win32.rs` | open; build only if mdmail traces a real flash or mis-confirm to it (mdmail, 2026-12-04: docs only for now); low priority (documented limit: `ok` on Windows does not include the `BitBlt`) |
| W12 | **The window's moves and place, from the host (survey of the applications, 2026-12-08).** The host reduces no move event, so mdmail, Sözlük and Claude Switch read `WindowEvent::Moved` in `App::raw` to save the window's place, and Purge and mdhub wrote placement code of their own: five copies around `window_state`. An `Event::Moved` (logical px) and a helper that captures on move, resize and maximize with a delay, and restores at start, would end them | S | low | none | `host`, `window_state` (W3) | done in #347 (`4fa65578`): `host::Event::Moved`, `window_state::Saver` (capture after a delay, a value handed out only when it changed), `window_state::restore_setting` and `place_saved`, `host::Cx::restore_place`; [feature note](features/w12-window-moves-and-place.md). The applications adopt it |
| W13 | **Letting go of every held press in one place (same survey).** Every application wrote one function that calls each press-holding widget's `cancel` on `PressLost`, `Focus(false)` and `Scale` (Sözlük `cancel_pointers`, mdmail `Press<T>`, Claude Switch `pointer_lost`, which still has no `PressLost` arm); seven fixed the lost press separately first. A small registry or an "armed button" model for hand-hit-tested buttons, and a lint-like note in each widget's doc, would make it one call | S | low | none | `host::Event::PressLost`, the widgets' `cancel` | done in #347 (`4fa65578`): `press` (`LetGo` implemented by 26 press-holding models, `let_go_all`, `is_lost`, and `Armed<K>` for hand-hit-tested buttons), a note in each widget's `cancel`; [feature note](features/w13-press-let-go.md). Left over: `propgrid::PropGrid` has no `cancel` (its `release` can make a click) |
| W14 | **The dark title bar after a settings change on Windows (mdmail b2ad6e18).** winit does not remember a pinned theme: every `WM_SETTINGCHANGE` puts the system's app mode back on the DWM dark flag, and mdmail re-asserts it from a window subclass. The host could keep `Config::dark` / `Cx::set_dark` on that message | S | low | none | `host` | done in #347 (`4fa65578`): the host sets the mode of `Config::dark` / `Cx::set_dark` again after winit handled each `WM_SETTINGCHANGE` (`platform/title_theme.rs`, a chained window procedure); a config that never chose a mode is not kept; [feature note](features/w14-dark-title-kept.md) |
| W15 | **The tray's window for a hand-over (mdmix).** `tray::Tray` keeps its hidden window private, so `single_mutex`'s hand-over cannot be addressed to it in an application that runs from the tray with its window closed | S | low | none | `tray`, `single_mutex`, `handover` | open |
| W16 | **Start at sign-in (mdmix's macOS and Linux port, 2026-12-07).** One API over the Windows Run value (with Task Manager's Startup apps "off"), a macOS LaunchAgent plist (with Login Items' "off" through `launchctl print-disabled`; refused outside a `.app` bundle or from a translocated or read-only copy) and an XDG autostart entry (`Hidden`, `X-GNOME-Autostart-enabled`); ours, another copy's, or turned off; pure plans checked byte for byte | M | medium | none (`windows-sys`, `libc` are there) | mdmail's and mdmix's own Run value and LaunchAgent code, `bundle`, `appimage` | done in #326 (`d0cae37e`): `autostart` ([feature](features/w16-autostart.md)); run on macOS by tests only, Linux and Windows compiled, not run; no sign-in tried on any system |
| W17 | **One instance with hand-over on macOS and Linux, with no port (mdmix's port, 2026-12-07).** The Unix counterpart of `single_mutex` + `handover`: an advisory lock file elects the first instance in a private per-user folder (`$XDG_RUNTIME_DIR`, `~/Library/Caches`, checked fallbacks), a Unix domain socket beside it takes a later launch's arguments (length-prefixed, app id, 1 MiB, an answer, time limits), and the first instance gets them through a channel and a wake; showing and focusing the window is the application's, through winit | M | medium | none (std's `File::try_lock`, `UnixListener`) | `single_mutex`, `handover`, `job`, mdmail's `unix_instance.rs` | done in #326 (`d0cae37e`): `single_local` ([feature](features/w17-single-local.md)); run on macOS by tests in one process, Linux compiled, not run; two processes and a real window not tried |

## Lists, menus and input

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| L1 | **Submenus, and menus anchored to a rectangle.** A menu item that opens another menu to its side with the usual hover delay and keyboard (Right opens, Left closes); a context menu that stays on screen at any corner | M | medium | none | `menu::Menu` (has `above`, `place_in`), `anim::Transient` | done: `submenu` and `menu::Menu::around` (e1d2f37), written by a Claude Opus 5.5 helper, reviewed |
| L2 | **Sectioned and variable-height lists.** Rows of differing heights (prefix sums, estimated heights corrected when measured); group headings that stick to the top while their group scrolls, collapsible groups, with the same questions `rows::Rows` answers (visible, rect, row at, nav, reveal) | M | low | none | `rows`, `select` | done: `sections` (ba2e935); rows added and removed without a rebuild (`append_rows`, `insert_rows`, `remove_rows`, `remove_group`) |
| L3 | **Horizontal scrollbar and two-axis scrolling.** `scroll::scrollbar` turned on its side; a viewport model with both offsets (`f64`), for a table wider than its view and for a terminal | S | low | none | `scroll`, `table` (already takes a shifted `row.x`), `scroll::SmoothScroll` | done: `viewport` and `scroll::hscrollbar`/`scrollbars` (a95a6d4) |
| L4 | **Table: hidden and reordered columns.** A header context menu to show and hide columns, dragging a title to another place, both saved in the settings line | M | medium | none | `table`, L1 | done: `54d2407e` #346: [features/l4-table-column-chooser.md](features/l4-table-column-chooser.md). Left over: a keyboard way to pick a title up and carry it (the step is there, `Table::step_column`); "Reset columns" does not put widths back; no sideways auto-scroll while a title is held at the view's edge |
| L5 | **Rename in place.** A text field laid over a row or a grid cell: begins with the stem selected, commits on Enter, cancels on Escape or a click away, refuses names the system refuses | S | medium | none | `textfield`, `rows`/`grid` `rect`, `select::Selection::single` | done, merged in #106 (`1939812`): `rename` (`Rename`, `check_name`, `stem`), `TextField::select_range`, `examples/rename.rs`; not used by an application yet |
| L6 | **Breadcrumb bar.** A path as clickable segments with a chevron menu per segment, collapsing in the middle when too long, turning into a text field on click | M | medium | none | `textfield`, `menu`, `segments` (for the look), `mdshared_app::paths` | done: `53d40202` #395: `breadcrumb::PathBar`, `glyph::{STAR, ARROW_UP}` ([feature note](features/l6-breadcrumb-pathbar.md)); not seen by a person |
| L7 | **Drag and drop inside a window.** A drag that starts after a threshold, a drag image, drop targets that light up, drop position between rows, auto-scroll at the edges, files dropped from the system (winit's hover and drop of paths) | M | medium | none | `rows`, `grid`, `select`, `anim` | done as K8, merged in #107 (`30f3dcd`): `dnd` |
| L8 | **Dragging files out to other applications**, which winit does not do and needs OLE, XDND/Wayland data devices and NSDraggingSource | L | high | none (three systems' glue, `unsafe`) | L7, `platform` | open |
| L9 | **Files and images on the clipboard.** Copy and cut of file lists (with the "cut" flag file managers honour), paste of them; an image as pixels, both ways | M | high | decided: hand-written formats | `platform` clipboard, `cf_html` as the pattern for a pure format | open |
| L13 | **Mouse editing in a single-line field.** Click, drag, Shift+click, double/triple click, edge scrolling and an edit menu | S | low | additive API | `textfield`, `menu`, `platform` | implemented in #55 (`906d7c7d`); see `textfield::Pointer`, `clicks::ClickCounter` and `examples/textfield.rs`; app wiring and visual review still required |
| L14 | **All of one field's input in one model.** Six applications wired `TextField`, `Pointer` and the edit menu by hand and each left out a different part (the drag, the triple click, edge scrolling, the menu, a press in the padding, the menu's language, ending a drag on a lost window focus); one wrote a 474-line wrapper. One model for all of it, two calls in a `host` window | M | low | additive API | `textfield::Pointer`, `TextField::context_menu`, `submenu::Cascade`, `host` | done in #68 (`e59b2c2c`): `textfield::FieldInput`, `FieldArea`, `FieldOutcome`, `EditLabels`, `TextField::context_menu_labelled`, `examples/field_input.rs`; not seen by a person. The owner approved correcting the overflowing edit menu's wheel direction for all apps on 2026-12-05 ([feature](features/textfield-menu-wheel.md)) |
| L15 | **The toolkit's own fields on `FieldInput`.** The command palette's field takes the old route (`TextField::press`, `drag`, `select_word_at`: a click, a drag and a double click; a triple click is a word again, no edge scrolling, no menu, nothing for a press in the padding); the plan screen's field places the caret on a click and no more (`plan/draw.rs`); a press on the colour picker's hex field only gives it the focus, the caret stays where it was; and the settings forms' text rows (`settings::Form`, `settings::frozen`, `settings::pages::Form`) and the settings colour row's hex field take it whenever an application calls the old `press` and `pointer_move` instead of the opt-in `pointer_press`. Each call site carries `#[allow(deprecated)]` (L20) until it moves. Moving them changes what mdview and mdedit do, so each needs an opt-in (as `settings::Form::pointer_press` was) or the owner's word | M | low | owner decides (behaviour of existing widgets) | L14, `palette`, `colour_picker`, `plan` | done: the palette's query box and the plan screen's rename field on new pointer routes (`pointer_press` and the rest), their old `press` and `pointer_move` / `pointer` deprecated (#69); `colour_picker::hex_field_area` for a caller's `FieldInput` (#69); the settings colour row's hex field on the forms' `pointer_press` route through hooks in the shared text-edit macro, with `Picker::hex_context_menu` / `apply_hex_action` (#71, `d789e8ec`); not seen by a person |
| L16 | **The framed field (K4) routes its text hits to `FieldInput`.** | S | low | none | L14, K4 | implemented in #93 (`11088fa2`): `FramedField::input_area` and the opt-in host route `input_event`; clear remains press-and-release |
| L17 | **A drag the window lost.** winit 0.30 on Windows sends no button release when the window loses the mouse (`WM_CAPTURECHANGED` only resets a count), and the host forwards what winit sends; every widget that holds a press (`slider`, `knob`, `splitter`, `table`, `seltext`, `colour_picker`, `dropdown`, `toggle`, `settings`, `palette`, `textfield::Pointer`) depends on the application cancelling it on `Event::Focus(false)`, and `palette::Palette`, `settings::Form`, `settings::pages::Form` (beyond its text rows) and `plan` have no `cancel` to call: their only way out is `release(x, y)`, which can act on what is under the pointer (purge lets go of its palette with a release at minus infinity, mdview and mdedit could not let go of theirs). Each needs a `cancel` that acts on nothing (additive); then either the host tells the application (a new `Event` variant; the enum is `non_exhaustive`) or every widget's doc says so; owner decides, as it changes what host applications receive | S | medium | owner decides | `host`, the widgets listed | done in #69 (`84c0fc8f`): `cancel` on `palette::Palette`, `settings::Form`, `settings::pages::Form` and `plan::PlanScreen`, `colour_picker::Picker::let_go`, and `host::Event::PressLost { button }` after each `Focus(false)` for each button held (the enum is `non_exhaustive`: an application that ignores it behaves as before); not seen by a person (nobody has Alt+Tabbed mid-drag) |
| L18 | **`Cx` lends the window's `Gfx` outside `draw`.** Hit-testing shaped text in an event (`Pointer`, `FieldInput`, `settings::Form::pointer_press`) needs a `Gfx`; host applications keep a second one (sozluk) or a thread-local one (claude-switch) | S | medium | none | `host::Cx`, `host/run.rs` | done, merged in #105 (`43ea2e0`): `Cx::gfx`, `FieldInput::on_event`/`on_timer`, `FramedField::on_event`/`on_timer` (local damage); not used by an application yet |
| L19 | **The other edit menus in the application's words.** `seltext::SelectableText::context_menu_items` and the settings forms' `context_menu` are English only; `EditLabels` is there to reuse (W9 is the whole job) | S | low | none | L14, W9 | open |
| L20 | **Deprecate the click-only field routes** (`TextField::press`, `drag`, `select_word_at`) in favour of `FieldInput`. Decided by the owner (2026-11-27: "yes. seems necessary."): an application that moves its pin past this and builds with `-D warnings` must move its fields to `FieldInput` (or `Pointer`) or allow the warning | S | low | decided | L14, L15 | done in #68 (`e59b2c2c`): `#[deprecated]` on the three; the toolkit's own callers (L15) carry `#[allow(deprecated)]` and behave as before |
| L21 | **Where an open edit menu draws.** `FieldInput` draws a field's edit menu over its owner (`Palette::draw_presence`, the plan screen's `draw`), and the menu can reach past the owner's card (a palette with few rows); `Palette::presence_bounds` covers the card only, and neither the palette, the plan screen nor `FieldInput` says where the menu is, so an application that redraws only what changed cannot know what the menu covers. mdedit 1.6.2 and mdview 1.2.2 count the whole window as under the palette while its menu is open (`edit_menu_open`). An additive `edit_menu_bounds() -> Option<Rect>` (or the menu in `presence_bounds`) on `FieldInput`, `Palette` and `PlanScreen` would let them redraw only that | S | low | additive API | `textfield::FieldInput`, `palette`, `plan` | done, merged in #92 (`574a2e6`): `edit_menu_bounds()` on `textfield::FieldInput`, `palette::Palette` and `plan::PlanScreen`. The placed menu and its shadow have their own damage rectangle; the palette card's bounds are unchanged ([features/l21-field-edit-menu-damage.md](features/l21-field-edit-menu-damage.md)) |
| L11 | **A menu's look.** The corners, the shadow, the row height, the padding, the hover's shape, the separator's gap and the submenu's gap of `menu::Menu` and `submenu::Cascade` as an opt-in `menu::Look`, for an application whose own chrome is square and flat (mdplay: its toolbar has no shadows, and the rounded, shadowed drop-down clashed with it). The default is today's look, pixel for pixel; a flat preset beside it | S | low | none (the look changes only for an application that opts in) | `menu`, `submenu`, `tokens::Sizes::radius_popup` | done, on main (PR #11): `menu::Look`, `Menu::with_look`/`set_look`, `Cascade::with_look`; seen in mdplay's mockup, not yet by the owner |
| L10 | **Settings form with motion and the new widgets.** `settings::Form` draws its own switches, ticks and scrollbar; give it an animator and a slider row | M | medium | none | `settings`, `slider`, `anim`; must stay pixel-identical when not opted in | done, on main: `Form::draw_animated` (switches slide, the chosen segment slides, the row, category and dropdown-menu hover fills fade, the scrollbar widens, a slider's thumb glides; highlights at once after `Form::set_high_contrast`); a number row drawn and moved as a slider after `Form::show_as_slider(id)` (no new `Row` variant; the value stays `Value::Number`), with `Form::pointer` and `slider_rect`; the paged form draws such a row as its stepper. Pixel-tested: `draw` at rest and under `Policy::Never`, different in motion; the existing freezes pass. The form has no check box, so there is no tick to animate. Not seen by a person in a running app |
| L12 | **The look as a user setting.** A scheme (dark, light, warm, cool), where the accent comes from (the theme, the system, the cover, a colour), the corners, the shadows' strength, the menu's rows, menus joined to the control that opens them, the speed of motion and the submenu's delay, as plain data an application saves in one setting and applies (mdplay makes its whole look a setting, D-024); the menu's shadow strength and the joined tab with its fillets drawn by `menu` | M | low | none (the look changes only for an application that opts in) | `tokens::accented`, `theme`, `menu::Look`, `anim::fluent`, `mdshared_app::settings` | done, on main (PR #11); for mdplay's look, D-024: `appearance` (86afe1b), `menu::joins`/`join_under`/`join_over` (09ea256), `Painter::shadow_with` and `Look::shadow_strength` (e8a9df8); the prototype's soft shadows `Painter::soft_shadow` (9bebfcd), `Look::soft_shadow` (b4eb980) and the form's `settings::Style` (b1211de); not yet seen by the owner nor used by an application |
| K-dropdown-focus | **Leave an open dropdown with Tab or return to its button with Escape.** Keep the committed option and move focus once per fresh dismissal key | M | low | additive API | `dropdown`, `focus`, `flyout`, `host` | done; merged in #277 (`9d88d7b`) ([feature notes](features/k-dropdown-focus.md)) |
| L22 | **Rubber-band selection and column sizing** for mdfile and Inbound: drag from empty space, reset an edge by double click, resize with Shift+Left/Right | S | low | none | `rows`, `select`, `dnd`, `table` | done: `cc35fe68` #399: [feature note](features/l22-marquee.md); mdfile uses it |

## Files

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| F1 | **Directory listing model.** The entries of a folder read on a worker (name, kind, size, times, hidden), sorted by any column with folders first, filtered, kept in step with the disk without re-reading it all, with the selection remapped across a re-sort | L | medium | none | `job` or `pool`, `fmt::natural_cmp`, `select::Selection::remap`, `table::Sort`, `tree` (reads folders lazily already) | done: `mdshared_app::dirlist` (#43, `d1cca336`), written by DeepSeek Flash, reviewed, and fixed for the review (links never followed, exact paths, folder-scoped changes, `read_checked`, incremental rows with a lazy remap); not seen by a person and not used by an application yet; F2 (`dirwatch`) now reports those changes |
| F1b | **Compact streamed folder listings.** Prepare, sort and retire large lists on workers for mdfile and Inbound | L | medium | none | `dirlist::FolderRead`, `StreamHooks`, `job` | done: [streaming](features/f1b-dirlist-stream-batches.md) `9e0e0f52` #392, [compact snapshots](features/f1b-dirlist-compact.md) `cd17c64e` #400; mdfile uses it |
| F2 | **A watcher that says what changed.** `watch::FileWatcher` says "something in this folder"; a file manager needs created, removed, renamed-from-to and modified per entry, debounced and coalesced | M | medium | none (notify is there) | `watch` | implemented by `mdshared_app::dirwatch`. Inotify pairs by cookie; ambiguous renames and queue overflows can request a rescan. Windows periodically reads the folder and restarts the watch to recover from silent notification failures. See [the feature notes](features/f2-dirwatch.md) for limits and verification. |
| F3 | **File operations with undo.** Copy, move, delete to the bin and rename as jobs with progress, conflict questions (replace, skip, keep both), cancel that leaves no half file, and a record that undoes each. Data-loss risk: built on a fake file system that can fail at every step, as `moves` and `runs` are | XL | high | none | `runs` (records and undo for notes: the pattern), `files::replace`, `platform::recycle`, `job` | open |
| F4 | **Volumes.** The drives and mounts, their names, kinds, free space, and arrivals and removals; a dead network drive never blocks | M | high | none (`windows-sys`, `libc`, `/proc/self/mountinfo`) | `platform` | done: `mdshared_app::volumes` (#396, `75cf508e`), [feature note](features/f4-volumes.md); Linux and macOS backends not yet run on those hosts, macOS watcher uses polling (DiskArbitration TODO) |
| F5 | **Shell icons and thumbnails.** The system's icon for a file type as pixels; a thumbnail for an image file | L | high | none beyond F6 | `Painter::image`, `pool`, `platform`, F6 | open |
| F6 | **Image decoding beyond PNG, and a thumbnail cache.** JPEG at least (album art, photos); a cache of scaled pictures in memory with a byte cap, and on disk keyed by path and change stamp | L | medium | decided: `zune-jpeg =0.5.15` | `mdshared_text::decode_png_rgba`, `Painter::image` (scales well but keeps nothing), `pool`, `mdshared_fetch::cache` (the pattern for a disk cache) | done: `mdshared_text::image` (6abd491, 2b30165), `thumbs` (65520ca) |
| F7 | **The shell's context menu for a file** (the system's own menu, with the entries other programs add) | L | high | none decided | `platform`, F5 | deferred by the owner |
| F8 | **Keep filing destinations inside their intended folder through redirected parents.** Check the full parent chain for symlinks and Windows junctions, and keep the destination contained through the write. Exercise a redirect above an existing destination directory. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M | high | none decided | `moves::in_the_way`, `moves::copy_in` | open |
| F9 | **Compare canonically equivalent file names on macOS.** Match the destination file system's Unicode normalization rules when comparing names claimed by a run. Test a composed name and its decomposed equivalent. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M | medium | none decided | `paths::same_path`, `moves::copy_in` | open |
| F10 | **Avoid quadratic name comparisons when filing 2,000 rows.** Measure a run of that size and index destination claims while preserving collision order and the existing comparison rules. [`mdedit` #62 review](https://github.com/Kaan88/markdown-editor-rs/pull/62) | M | medium | none decided | `moves::copy_in` | open |
| F11 | **Known limits in library move recovery.** The seven findings from the review of `3422d35a` are recorded under [Known limits](features/release-library-run-writes.md#known-limits). | — | — | — | `mdshared-app` `moves`, `runs` | deferred by the owner, 2026-12-13 |
| mdfile M1/12 | **File manager glyphs.** Home, New folder, USB, grid view, tree view and terminal | S | low | none | `mdshared-ui` `glyph` | done in #398 (`77610a8a`) ([feature note](features/mdfile-glyphs.md)); not seen by a person |

## Media

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| M1 | **Media session.** The system's now-playing surface and media keys: SMTC on Windows, MPRIS on Linux, MPNowPlayingInfoCenter on macOS; title, artist, art, position, play/pause/next from the system | L | high | decided: `windows` WinRT feature `media-session`, objc2-media-player 0.3, zbus | `platform`, zbus | Windows and Linux done: `media_session` (d268848; Linux type-checked only); macOS open |
| M2 | **Meters, waveform and spectrum.** Level meters with ballistics and peak hold that sleep when at rest (mdmix, the player); peaks of a track reduced to one (min, max) a pixel on a worker, cached at several resolutions; spectrum bars on a log axis from the caller's bins | M | low | none (decoding audio is the player's) | `Painter::columns`, `pool`, `slider` | done: `meter` (64ff263), `waveform` (bb685b7), `spectrum` (ba0ab7c, written by DeepSeek Flash, reviewed) |
| M3 | **A seek bar with a hover time and chapter marks.** | S | low | none | `slider` (`Look::buffered`), `overlay::Bubble::tip`, `fmt::duration` | done: `seek` (35822a6) |
| M4 | **Knob and fader.** A rotary knob (drag, Shift for fine, double click to reset, wheel, bipolar for pan) and a fader with a dB scale of ticks, both on `slider::Slider`'s value model | M | medium | none | `slider`, `Painter::arc`/`ring` | done: `knob` (321ac27) |
| M5 | **Cover art and its colours.** The dominant, text and accent colours of a picture (text at 4.5:1 contrast), and the cover drawn with a placeholder when there is none | S | low | none (JPEG covers need F6) | `Painter::image`, `glyph` | done: `cover` (4984e45) |
| M6 | **Decoding audio** (MP3, FLAC, AAC) | XL | high | none decided | the player | deferred by the owner |

## Terminal

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| T1 | **Drawing a grid of cells.** Monospace glyphs placed on a fixed cell grid from the text engine's glyph cache, wide cells, colours and attributes from `mdshared_term::Cell`, box-drawing characters drawn as lines so they join, the cursor, the selection, and only the damaged rows redrawn | L | medium | none | `mdshared_text::TextEngine`, `gfx::Face::Mono`, `mdshared_term::Screen::take_dirty`, `anim::Animator::blink` for the cursor | done: `termview` in `mdshared-ui`, feature `term` (#35, `ac4e4e56`; write-up in [features/t1-terminal-grid.md](features/t1-terminal-grid.md)). Seen as a specimen sheet only; first used by an application outside this repository (claude-switch) |
| T2 | **A pseudo-terminal.** ConPTY on Windows, `openpty`/`forkpty` on Unix: start a shell, read and write on threads, resize, exit status | L | high | none (`windows-sys`, `libc`, both there) but `unsafe`, so its own crate `mdshared-pty` | `job` (thread and wake), `mdshared_term::Screen::feed`/`take_reply` | done: crate `mdshared-pty` (#35, `ac4e4e56`; write-up in [features/t2-pty.md](features/t2-pty.md)). Windows runs in the tests; the Unix side is type-checked only (T8) |
| T3 | **Reflow on resize.** Re-wrap lines when the width changes, using the `wrapped` flag lines already carry | M | medium | none | `mdshared_term::screen` | open |
| T4 | **Combining marks, grapheme clusters, Unicode widths.** Cells that hold a cluster, not a `char`; widths from the Unicode data | M | medium | `unicode-width` =0.2.3 | `mdshared_term::width`, `screen::Line::marks` | done, [feature note](features/t4-terminal-clusters.md) |
| T5 | **The rest of xterm that people meet.** OSC 8 hyperlinks, OSC 52 clipboard, colour queries (OSC 4/10/11), synchronized output (2026), underline styles and colours, the kitty keyboard protocol | M each | low | none | `mdshared_term::parse`, `screen`, `input` | open |
| T6 | **A selection that follows rewrites, and words across wrapped rows.** | S | low | none | `mdshared_term::select` | done: `select` keeps its text (`follow`, `is_intact`) and words and lines cross a soft wrap (write-up in [features/t6-selection-follows-text.md](features/t6-selection-follows-text.md)) |
| T7 | **Colour schemes and IME at the cursor.** The 16 colours and the default pair as a scheme (with the palette's light and dark), and the IME composition window placed at the terminal's cursor with the preedit drawn in the cells | M | medium | none | T1, `textfield::Preedit`, winit `set_ime_cursor_area` | open |
| T8 | **Run the Unix pseudo-terminal.** `mdshared-pty` on Linux and macOS was compiled and linted from Windows and never run: start a shell, type, resize (`SIGWINCH`), exit status and signal, a background child holding the terminal open, `SIGHUP` on drop | S | medium | none | `mdshared-pty` | partly: since the CI runs of `mdshared-pty`'s tests, Linux and macOS start a shell, read its output and exit, end by a signal, outlive a background child and hang up on drop. Open: typing and a resize (`SIGWINCH`) on those systems |

## Text sharpness

These are candidates for later review, not part of vertical-only hinting. On Windows, TS6 (done)
replaced the toolkit's rasteriser with DirectWrite's, so TS2 to TS5 stay open for Linux and
macOS only (the owner's decision, 2026-11-29).

| Id | What | Size | Risk | Deps | Builds on | Status |
|---|---|---|---|---|---|---|
| TS2 | **Round the final device font size at fractional scales.** For example, 13 px at 125% is 16.25 device px; compare using 16 px instead. | S | medium | owner decides | `gfx`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |
| TS3 | **Whole-pixel glyph positions.** Try them for small UI text (under about 14 px at 100%) and use them throughout the terminal grid. Keep quarter-pixel positioning for body text. | M | medium | owner decides | `gfx`, `termview`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |
| TS4 | **Small light text on dark backgrounds.** Compare stem darkening with a separate gamma for this case. | M | medium | owner decides | `mdshared_text::text` masks and blend tables | open for Linux and macOS only; Windows: covered by TS6 |
| TS5 | **Follow system ClearType settings.** Respect on/off, contrast and stripe order rather than assuming RGB. The Windows UI already reads on/off and stripe order when `Gfx` is created; review contrast and coverage across text entry points. | M | medium | owner decides | `platform::subpixel_order`, `mdshared_text::text` | open for Linux and macOS only; Windows: covered by TS6 |
| TS6 | **DirectWrite rasterization on Windows.** Match the native Windows look. This is the largest change, and the rendered look would differ by platform. | XL | high | owner decides | `mdshared_text::text`, `platform` | done: DirectWrite rasterises glyphs on Windows by default, at the toolkit's own positions, with an opt-out (write-up in [features/ts6-directwrite.md](features/ts6-directwrite.md)) |

## Purge (fast track, 2026-11-25)

Purge (`Kaan88/purge`), an uninstaller, ports its WinUI 3 UI to `mdshared-ui` once this toolkit meets
the checklist in section 0 of Purge's `docs/UI_RUST_ASSESSMENT.md`. Its sections 2, 3 and 6 say why
each piece is needed. "Ready" means:
- every item below and W8, W1, W5b and X8 is on `main`;
- `feat/anim` is merged (done, #9, `294d330a`);
- Windows CI is green;
- C1-C3 are measured.

The rule "a piece reaches `main` once one application really uses it" cannot be met by Purge, because
Purge starts only after the merge. The proposed consumer instead is **`examples/purge_shape.rs`**. It
grows with each item, and C1-C3 measure it. It is:
- one window;
- a 2,000-row multi-select virtualized list with a column header;
- a search field (Ctrl+F);
- a grouped collapsible list;
- a modal dialog;
- a progress bar.

Purge's scope narrows two existing rows:
- **W8:** Windows UI Automation only. AT-SPI and macOS stay open as a row of their own. Author ids
  become UIA AutomationIds. A virtualized list reports its full row count and ScrollItem works.
- **W1:** one window only. No tabs and no several windows.

| Id | What | Size | Risk | Deps | Builds on | Done when | Status |
|---|---|---|---|---|---|---|---|
| W5b | **The system's high-contrast colours.** Extends W5 | S | medium | none | `tokens`, `platform::system_high_contrast` | Under Windows HC the tokens use the active scheme's `GetSysColor` colours (window, text, highlight, hotlight, gray text, button face and text); Mica, Acrylic and frost are off; switching HC while running repaints | done |
| P1 | **Selector bar with N options** (tabs) | S | low | none | `segments` | `segments` with any count; arrow keys; each option one UIA tab or radio item | done: `segments` selector bar (bar_width, draw_selector, selector_rects, selector_at, selector_key), this commit |
| P2 | **InfoBar.** Extends `notice` | S | low | none | `notice`, `overlay` | Info, success, warning and error colours and glyphs; a title, a message and up to two action buttons; a close button; several stacked; in a page, not only at the top | done: `infobar` (not seen by a person) |
| P3 | **Expander** | S | low | none | `anim::Transient`, `tree`'s disclosure | A header with a chevron; an animated body that respects reduced motion; the UIA ExpandCollapse state | done: `expander`, written by DeepSeek Flash (opencode), 2026-11-25 |
| P4 | **Dropdown (combo box) and toggle switch, standalone** | S | low | none | `settings::Form`'s choice and toggle, `menu::Menu::around`, `anim` switch | Usable outside `settings::Form`; the dropdown opens a `menu` under itself; keyboard operable | done |
| P5 | **Hyperlink button** | S | low | none | `cursor`, `text` | Underlined on hover; the hand cursor; Invoke in UIA | done |
| P6 | **Anchored flyout card** | S | medium | none | `menu::Menu::around`, `overlay`, `focus` scopes | Any content (text, a check box, a button) in a card placed like `Menu::around`; Esc and a click outside close it; it is its own focus scope | done |
| P7 | **Read-only selectable text** | M | medium | none | `text`, `textfield`'s selection | Selection by drag, double click and Shift in a paragraph that cannot be edited (wrapped, and monospace); Ctrl+C; Copy in a context menu; the UIA Text pattern is optional | done: `seltext`, 6da5b98; paths wrap inside the area (`Wrap::Anywhere`) since the audit's fixes. Sized for a details pane; a long text (a mail body) is `seltext::LongText`, added in #123 (`b380d61f`), which shapes only the paragraphs near the view; not seen by a person in a window |
| P8 | **Single instance through a named mutex,** in `mdshared-app` (optional, last) | S | medium | none | `mdshared_app::single` (loopback TCP, which Purge must not use) | A second launch brings the first window forward through a named mutex and `FindWindow`, with no TCP listener | done: `mdshared_app::single_mutex` (Windows only), the window found through a record in a named file mapping rather than `FindWindow`, and the command line handed over in `WM_COPYDATA`; written by Claude Opus 5.5, 2026-11-25. No application uses it yet; until P8b a winit window does not take the hand-over, so `send` gives false there, and the module doc says what a launch does then. Brought forward a real window: not seen by a person |
| P8b | **The hand-over reaching a winit window.** winit's `with_msg_hook` sees posted messages only, and `WM_COPYDATA` is sent, so a winit application needs its window procedure replaced to call `single_mutex::received` | S | low | none | P8, `snap`'s replaced procedure | A function in `mdshared-ui` that replaces the procedure once and queues each hand-over for the loop, with a wake, tested with `SendMessage` as `snap` is | done: `mdshared_ui::handover` (`listen`, `take`; feat/handover), tested with `single_mutex::send` to a window of the test's own; not seen in an application. Purge does not need it; Barbican wants it |

Purge's report (2026-11-25): Purge moved its pin to f45a71c with no code change, and all its
gates pass (fmt, clippy, tests, check-deps, a scripted walk of 111 steps). It found nothing
wrong in the toolkit. Narrator is still to be tried by a person (W8). Purge needs no touch input
for v1 (pointer mapping later would be welcome) and no single instance (P8b). Its two wishes,
neither blocking, are X11 and X12.

Checks for the ready toolkit (Purge's gates):

| Id | Check | Pass |
|---|---|---|
| C1 | Launch time of `purge_shape`, first frame and names visible; a bare winit+softbuffer window as the reference | Names visible within 400 ms on Purge's laptop with the real engine (Purge measures that one); here: the numbers on this machine, against the bare window. Measured 2026-11-25 with `tests/uia/first_frame.ps1` (10 runs each, alternately, this Windows 11 laptop): first frame, median, 63.9 ms against the bare window's 41.7 ms; names visible to UIA after 395 ms in one run of `purge_shape.ps1` ([features/w8-accessibility.md](features/w8-accessibility.md)). Measured by Purge with the real engine, 2026-11-25 (pin f45a71c; i7-6700HQ, Windows 11, 8 warm runs and one cold): first frame 97.9 ms median (cold 123.6), names visible 241.4 ms median, 256.8 max (cold 283.7); by the UIA method 253.4 ms (cold 334.4). **Passes on a quiet machine**; under full CPU load from other builds, names took 816-1863 ms |
| C2 | The UIA script from W8 (`tests/uia/purge_shape.ps1`), run on the host | Every action W8 lists works. Run 2026-11-25: 50 of 50 checks pass |
| C3 | Size of the `purge_shape` release exe | Under 10 MB; `purge_shape.ps1` fails at 10 MB or more. 2026-11-25: 3,631,616 bytes (3.46 MB) |

## Fast-tracked for the md apps (2026-11-25)

mdedit and mdview take up the toolkit's motion and the pieces below. The work in the apps starts
once `feat/anim` is merged into `main` (done, #9, `294d330a`). Asked for by the
mdedit session on the owner's word; the new items come from a Claude Fable review of
`feat/anim` against both apps.

Already on the roadmap, fast-tracked (the rows stay where they are, with their ids):

| Id | For the md apps | Toolkit status |
|---|---|---|
| X3, L10 | Motion for the palette, the tab strip, a menu's hover row, notice bars and the Settings form | X3 done, on main (see X3); L10 done, on main (see L10); the apps adopt them |
| X4 | A stack of toasts, so that messages stop replacing each other | done, on main: `anim::Stack` (push with a time to leave, `hide`, `keep`, `tick`, `deadline`, at most three shown by default, `frame` gives each its presence and an animated lift); the caller draws each `Bubble` moved up by its lift |
| L1 | `submenu::Cascade` in place of both apps' hand-made submenus and their dwell timer (mdedit `ui.rs:582-588`, `commands.rs:2544`) | done in the toolkit; the apps adopt it |
| L3 | A scrollbar for mdedit's plain preview and side-by-side | done in the toolkit; mdedit adopts it |
| W2 | `focus`: a keyboard for mdedit's Files and Functions panes | done in the toolkit; mdedit adopts it |
| W3 | `window_state`: restore onto a monitor that still exists | done in the toolkit; the apps adopt it |

New, fast-tracked:

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| D1 | **Animation damage groups.** A tag set while a region draws, and `end_frame` saying which tags still move. Without it an app that redraws only damaged regions must guess what to redraw or `keep`, and a toast at rest whose track was dropped on a caret-blink frame fades in again | M | medium | `anim::Animator` | done, on main: `Animator::group`, `ungroup`, `keep_group`, `group_deadlines`, `group_due`, `ungrouped_deadline` (tracks and cycles carry their group; `end_frame` notes each group's next need). Tested on a manual clock, the toast re-entering without `keep_group` included |
| D2 | **`presence_bounds()`** on `Menu`, `Cascade`, `Bubble` and the dialog card. `draw_in_presence` touches the rectangle grown by 18 px, plus the 6 px drop, plus a device pixel; both apps redraw only `menu.rect().inset(-20.0)` (mdedit `app.rs:1435`, mdview `app.rs:853`) | S | low | `anim::presence`, `menu`, `submenu`, `overlay`, `dialog` | done, on main: `pop_bounds`, `presence_bounds` on Menu, Cascade and Bubble, `overlay::dialog_presence_bounds`. Measured: today\'s menu shadow reaches 14 px, 11 above and 17 below, so the apps\' `inset(-20.0)` held; the call follows the look if it changes |
| D3 | **A fade that keeps frost's alpha mark**, with a test. `Snapshot::crossfade` assumes alpha 255 on both sides (`anim/region.rs:134`); frost marks chrome with 254 (`frost.rs:31`), so a popup over frosted chrome turns opaque halfway through its fade | S | medium | `anim::region`, `frost` | done, on main: `Snapshot::crossfade_keyed` mixes a pixel whose one side is frosted chrome as the compositor shows it (premultiplied, its own alpha); `Painter::set_frost_key`, set by the host, makes `fade` and `pop` use it. mdedit and mdview, with their own loops, call `set_frost_key(frost.key().copied())` after making the `Painter`. Tested on bytes and through `key_out`; not seen on a frosted window |
| D4 | **`chrome::*_animated`**: hover fades for the caption, bar and tab buttons | S | low | `chrome`, `anim` | done, on main: `chrome::button_fill_animated`, `draw_win_button_animated`, `draw_tab_animated`, `draw_new_tab_button_animated`; at rest each calls its plain function, so the pixels are the same (tested); not seen in a window |
| D5 | **One preset set for document apps** (menu, tip, toast, dialog), so both apps tune their durations in one place | S | low | `anim` presets | done, on main: `anim::document` (`MENU`, `TIP`, `TOAST`, `DIALOG`, `HOVER`, `TIP_DELAY`); the toolkit's own animated draws still use `fluent::ENTER`/`EXIT` directly, which are `MENU`'s |
| D6 | **A shared tooltip model**: the delay, blocked after a press, the anchor; both apps carry the same `Tip` struct and timer | S | low | `overlay::Bubble` | done, on main: module `tooltip`, `Tooltip<K>` from mdedit's `Tip` and `tip_blocked` (delay, warm neighbour, blocked after a press, `deadline`); mdview's not read (not on this machine) |
| D7 | **Wake on a change of Windows' animation setting**, through the hidden window `platform::watch_contrast` already has | S | low | `platform` | done, on main: `platform::watch_motion_reduced` now wakes on Windows too, from the contrast watch's hidden window (`WM_SETTINGCHANGE`, the setting read again and compared); the host takes it (`Wake::Motion`). Tested by messages sent to the window; the setting itself was not switched |

## Barbican (fast track, 2026-11-25)

Barbican is now **mdmail** (repository `Kaan88/mdmail`); the rows below keep the name they were written under, and the K ids are unchanged.

Barbican (`Kaan88/barbican`), the mail, calendar and contacts client, drops Slint and moves its UI
onto this toolkit. The analysis is Barbican's `docs/UI-TOOLKIT-EVAL.md` (on its main, e9f9bd6):
section 4 has the K items with their reasons and sources, section 5.7 the milestones. The mockups
the owner approved, in this toolkit's look, are in its `docs/mockups/`; each screen lists the
widgets it uses and marks the missing ones NEW. Both of Barbican's feature cuts are applied, so
the list below is as short as it gets. Asked for by the Barbican session on the owner's word:
put it here and fast-track it after the md and Purge items, or whenever it is convenient.
Barbican pins a toolkit commit and builds on whatever has landed; it prepares its own side
(U0-U3) meanwhile. When a milestone lands on `main`, send the Barbican session a short note.

Barbican calls its toolkit milestones T1-T5; here they are **BT1-BT5**, as T1-T7 are the
terminal's. The K ids are Barbican's and clash with nothing here.

| Milestone | Items | Needs | Done when |
|---|---|---|---|
| BT1 | K5, K11, K7, K14 | none | CI; a specimen sheet |
| BT3 | K1 (shrunk) | none | damage tests; the host example blinks a caret while a list scrolls, in two damage regions |
| BT2 | K4 | BT1 | pixel tests and a sheet; seen by the owner |
| BT4 | K3 | BT3 | two child windows placed by the layout in an example; a capture under a scrim; DPI across two monitors |
| then | K8, K9 (the owner chose the full form; done, [features/k9-textarea.md](features/k9-textarea.md)), K10 | | |
| BT5, after Barbican's switch-over, no rush | K2; also K12, K6 | BT3 | a menu over a child window in the example; DPI across two monitors; no focus taken from the owner |

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| K5 | **A layout helper.** Pure arithmetic: rows and columns with fixed, flexible, minimum and maximum sizes, padding, gaps, alignment and wrapping, returning rectangles; no tree is kept. Every Barbican screen waits on it | M | low | `gfx::Rect` | done: `layout` (c9692e5), written by Claude Opus 5.5, reviewed by cc-reviewer; left: `layout_into` still allocates small working vectors, a box's `right()` and the next `x` can differ by a float ulp with a fractional snap step |
| K11 | **A scroll area**: one helper tying `viewport`, both scrollbars, the clip, wheel and keys, and revealing the focused control; a dialog whose body scrolls | S | low | `viewport`, `scroll`, `focus`, `overlay`, `layout` (K5: lay the body out with `Flex::column()`, size the content with `natural` or `cross_extent`, and lay it out in a rectangle of that length offset by the scroll, not in the view, or flexible items will squeeze to fit the view) | done: `scrollarea`, merged in #37 (`c625655`), written by DeepSeek Flash; thumb dragging and track paging since TK4 (`scroll::BarPointer`); left: no momentum, no accessibility, not driven by an application yet |
| K14 | **Pictures kept at their drawn size**: an image prepared once at device size and blitted after (`Painter::image` scales on every draw), plus a decoder slot an application fills (Barbican's GIF, WebP, ICO, SVG). Avatars and badges are on most screens | S | low | `mdshared_text::image`, `thumbs` | done: `picture`, merged in #39 (`6ea12ca`): `Picture::new`/`load`, `size`, `draw` keep the last device size, scale and radius; `Decoder` is the slot. One `Picture` per drawn size (clone it; TK19). The scaler moved to `gfx::painted` unchanged for `Painter::image`; pixel-tested, not seen in a real window |
| K4 | **Everyday controls.** Push buttons (primary, secondary, subtle, destructive), an icon button with a tooltip, a button that opens a menu, a split button, a framed text field (leading icon, clear button, error state), a check box with a label and a mixed state, a radio group, a chip with remove, a badge and a count, a card (dashboard tiles), a divider, an avatar (initials or picture, round) | L | low | `overlay::draw_dialog_button`, `check`, `textfield`, `menu::Menu::around`, `link`, `tooltip`, K14 | done: `controls`, the first slice (`0b64318`) and the second, merged in #93 (`11088fa`); BT2 owner review of the specimen still pending. Per-sender avatar colours are now possible through `AvatarLook::fill` (TK19). Open, not built: badge tones, clickable cards |
| K1 | **Host additions for one window** (shrunk): several named timers folded into one wake-up; the main window hidden but alive (close to tray); regions with their own damage, so a caret blink and a list scroll do not repaint one union rectangle. Not wanted: run-time top-level windows, tabs, per-window animators or a11y adapters | M | medium | `host`, the damage part of W1 | done: #42 (`df8d4e1e`), written by DeepSeek Flash — `Cx::{timer_at, cancel_timer, hide_window, show_window, hidden}`, `App::{timer_fired, damage_regions}`, `host/timers.rs`, `examples/host_regions.rs`; pieces only when opted in (capped at 16), named timers taken one at a time, show draws before it shows, Wayland keeps drawing; left: the tray icon (the application's), no real-window run by a person, Linux and macOS only compiled |
| K7 | **Rich text through the painter.** A public way to draw a caller's parley layout with per-run brushes, a wavy underline as one path (spelling squiggles), mixed families per run | S | low | `Painter`'s layout drawing (`gfx.rs`) | done: `richtext` (`runs`, `RunBox`, `parley` re-exported), `Painter::rich_text`, `Painter::wavy_underline` (this branch), written by DeepSeek Flash (opencode), reviewed twice (the aligned-line skip, the ligature ranges and the right-to-left grouping among the fixes); a specimen sheet looked at by the agent, not seen in a window |
| K3 | **Native child windows in the layout** (WebView2 through wry): rectangles laid out each frame given to child windows, bounds set before the present; shown and hidden by rule; keyboard focus handed back on a press elsewhere; scale changes; a capture of a child (PrintWindow) for frames when something covers it (a scrim, a page transition). More than one child, or one moved between places | M | medium-high | `host`; Barbican's `src/mailview.rs` and `src/capture.rs` as the source | Win32 merged in #91 and #103. AppKit merged in #305. X11/XWayland merged in #308. Still open: BT4's run across two monitors of different scales, and a real WebView2 used by a person (a click, Tab and typing, shortcuts while the page has focus, a covered or minimised window) |
| K8 | **Drag and drop** (= L7): a threshold, a drag image, drop targets that light up, the insert position between rows, auto-scroll; files hovered and dropped from the system reduced to host events | M | medium | `rows`, `sections`, `select`, `anim`, `host` | done, merged in #107 (`30f3dcd`): `dnd` (`Drag`, `place`, `AutoScroll`, `FileHover`), `host::Event::{FileHovered, FileHoverCancelled, FileDropped}` (no drop position), `examples/dnd.rs`; not used by an application yet |
| K9 | **A multi-line plain text area**: wrapping, scrolling, selection, undo, IME, find. Owner or Barbican decides its form first: this, a smaller M without find, or Barbican's own rich text editor in a plain mode and no K9 | M-L | medium | `textfield`, `viewport`, `seltext`; mdedit's editor as a source | done in #111 (`c63bd4d0`): `textarea`, the full form the owner chose (wrapping, selection, undo, IME, find and replace), [features/k9-textarea.md](features/k9-textarea.md); not seen by a person in a window yet. Left: the UIA Text pattern (K12), bidi-aware visual caret movement, a find across line breaks |
| K10 | **IME on Windows**: allowed while a text surface has focus, the candidate window at the caret (`set_ime_cursor_area`), preedit drawn in fields and in a caller's rich text; the emoji panel (Win+.) and dead keys must type | S | medium | `textfield::Preedit`, `host` | done, merged in #96 (`6c3f53f`): host-managed IME focus and preedit ([features/k10-ime.md](features/k10-ime.md)). Still to be checked in a real Windows session: Japanese, Chinese and Korean composition, Win+., dead keys, blur and editor switches during composition, and candidate placement across monitors |
| K13 | **A time-grid model** (optional; Barbican may keep it): day and week columns, 15-minute snapping, overlapping events packed into lanes, move and resize by drag, an all-day strip, month cells | M | low | `grid`, K8 | open (optional) |
| K2 | **Popups in owned surfaces** (after Barbican's switch-over): one kind of extra window, borderless, owned, never activated, no taskbar entry, its own bitmap and present; menus, cascades, flyouts, drop-down lists, tooltips and toasts drawn into it in screen coordinates, kept on the work area, with the DWM corners and shadow; closed when the owner moves, deactivates or minimises. Puts a menu above a WebView2 child | L | high | `host`, `menu`, `submenu`, `flyout`, `dropdown`, `overlay`, `anim::presence` | open (after the switch) |
| K12 | **Accessibility past Purge's scope** (after the switch): text ranges for editors and fields, tree items, a grid, menus in their own surfaces (with K2; the popups drawn inside the window have nodes since TK5), live regions for toasts; tried with Narrator | L | high | `a11y`, K2 | open (after the switch) |
| K6 | **A whole skin as data** (optional, later, with themes): faces and families as run-time values, widgets reading sizes from `tokens::Sizes`, a `Look` for every widget, a replaceable icon table, one `Skin` passed to `_with(skin)` draws, opt-in | M-L | medium | `tokens`, `appearance`, every `draw_*` | open (optional) |

### Barbican's later K pieces (2026-11-29 onwards)

Every one is opt-in: what it did not touch draws as before, and the pull request says so with a pixel
test. Each piece that draws has a specimen sheet that the agent looked at; **no person has seen any
of them in a window yet**.

| Id | What | Status |
|---|---|---|
| K-a | **The settings form drawn inline as a page**: `settings::Form::inline` and its layout (part 1); theme cards, layout previews and swatches, an inline slider value, `button_icon` (part 2). With it K-seg (`Style::on_pill`) and `Style::card_fill` | done; part 1 merged in #145 (`de5d1b7`), part 2 in #154 (`02d07bb`) |
| K-b | **A framed field's underline edge**: `FramedField::with_underline_edge`, off by default | done; merged in #140 (`37d33b5`) |
| K-c | **InfoBar action kinds, title-row actions, a meta line and a slot** (`action_with`, `inline_actions`, `meta`, `slot`) | done; merged in #143 (`4846d49`); the inline rule was then changed in #170, see below |
| K-d | **Rich toasts and a toast stack** (`Bubble::toast_with`, `toast_stack`) | done; merged in #144 (`201a373`) |
| K-e | **Menu rows**: danger, heading, two-line with a lead, multi-check (`MarkedItem`, `Menu::new_marked`); in a cascade through `MarkedNode` and `Cascade::new_marked` | done; merged in #141 (`577b2ae`) |
| K-h | **A token field**: chips that take the keyboard inside a text field (`tokenfield`). Left: no suggestion list, because `combo::ComboBox` owns its own text and cannot wrap this field | done; merged in #153 (`7562e55`) |
| K-i | **Table rows with a marked selection, and a check box column** (`table::draw_row_fill`, `check_column`) | done; merged in #155 (`d8c4e6d`) |
| K-lh, K-face, K-ibtn | **The composer's options**: `TextArea::line_height`, `FramedField::with_face`, `button::draw_with_icon` (and `glyph::SEND`) | done; merged in #157 (`f38d402`) |
| K-mw, K-ibi | **`Menu::max_width` and `InfoBar::icon`** | done; merged in #161 (`4c70007`) |
| K-set, K-mail, K-files, K-shadow | Four further batches of mdmail's pieces | done; merged to `main` in #177 (`078d097`), with the ultrareview fixes of #178 |
| K-ib | **InfoBar actions beside a message of several lines** (`InfoBar::side_actions`, `actions_beside`), opt in beside the bottom-row rule of #170 | done; merged in #179 (`6b3433c`) |
| K-undo | **Undo and redo in single-line fields**, opt in (`TextField::set_undo`, `FramedField::with_undo`). Left: no Undo item in the field's right-click menu (`ContextAction` is exhaustive) | done; merged in #180 (`0948bc7`) |
| K-rows | **Settings row marks**: a note, a read-only value, a forced drop-down and a disabled row with its reason (`Form::show_as_note`, `show_as_value`, `show_as_dropdown`, `set_disabled`) | done; merged in #181 (`0ef5bbc`) |
| K-caret | **The text area's caret as tall as the text** when a line height is set; the default is unchanged | done; merged in #182 (`10f6409`) |
| K-casc | **Multi-check rows that flip inside a cascade**, and `Cascade::keeps_open` | done; merged in #183 (`cf841b9`) |
| K-tip | **A tip with a shortcut** (`Bubble::tip_shortcut`, `overlay::ShortcutTip`) | done; merged in #184 (`449ef16`) |
| K-drag | **The drag card placed by the pointer** (`Drag::card_image`, `CARD_OFFSET`) | done; merged in #185 (`816ef34`) |
| K-time | **A time list for the date picker**: steps, a 12 h clock, an "Add a time" link and a "No time" row (`DatePicker::with_time_list`, `TimeList`). Left: the highlighted row sits at the foot of the list, not centred | done; merged in #186 (`065efe8`) |
| K-shadow2 | **`set_shadow_scale` proportional to the scale-1 shadow** in both themes; strength 1 is pixel for pixel as before | done; merged in #187 (`3059a83`) |
| K-more | **Full menu items in a settings row's "…" menu, or the press reported** (`RowControls::more_items_full`, `more_reported`) | done; merged in #188 (`755a042`) |
| K-link | **Link values in a property grid** (`PropGrid::link_row`, `set_link`, `link_at`, `take_link_click`) | done; merged in #189 (`1ccac9e`) |
| K-tamenu | **The text area's open edit menu for the caller** (`TextArea::menu`, `menu_mut`) | done; merged in #190 (`e099826`) |
| K-appmenu | **App items in the text area's context menu** (mdmail ask 1): sections around the six edit commands, with an option for the app to handle individual edit commands | done; merged in #274 (`97fee57`) |
| K-stock-menu | **Stock TextArea edit menu wheel and repeat fixes**. Wheel down reaches later rows in a short window, and repeats of the key that chose a row are consumed after dismissal (owner approved 2026-12-05). | done, merged in #289 (`3a6596dd`) ([feature](features/k-stock-menu-textarea-wheel-repeat.md)) |
| K-range-fixture | **Fix a debug-only underflow in the TextArea range test fixture** when `many_ranges_give_what_each_single_range_gives` passes empty text to `many_ranges`. See the [verification notes](features/k-appmenu-textarea-context-menu.md#verification). | open |
| K-route | **Dropdown and menu button routed in one call** (`Dropdown::input_event`, `MenuButton::input_event`, `dropdown::InputOutcome`; `host`) | done; merged in #191 (`752c30a`) |
| K-menukey | **The Menu/Apps key** (`host::Event::MenuKey`, `keys::is_menu_key`, `keys::opens_context_menu`); text fields and the text area open their edit menu on it as on Shift+F10 | done; merged in #192 (`d95af31`) |
| K-steps | **Stable undo step ids** on `TextArea`, `TextField` and `FramedField` (`StepId`, `undo_head`, `redo_head`, `open_undo_step`, `end_undo_step`, opt-in `take_undo_events`); mdmail ask 4 of 2026-12-04. Left: the settings form's, the palette's and the menu filter's fields do not report | done, merged in #221 (`024cdb81`); draws nothing, so no specimen |
| K-suffix | **A Show/Hide word and a trailing button on settings text rows** (`Form::show_with_suffix`, `FieldSuffix`, `is_secret_shown`, `set_secret_shown`, `focused_text_id`, `Slot::Field`, `Slot::ShowSecret`); a shown key stays secret; mdmail ask 3b of 2026-12-04. Left: `settings::pages`, `FramedField`, several buttons | done, merged in #243 (`b1e98965`) |
| K-check | **Check boxes, row codes and status lines on settings rows** (`Form::show_as_checkbox`, `show_as_switch`, `set_row_code`, `set_status`, reusing `menu::ChipTone`); the box is `controls::checkbox::draw`, a press anywhere on the row flips it; mdmail ask M3c of 2026-12-04. Left: `settings::pages`, a reserved status line, a standalone tone line | done, merged in #246 (`c033d31e`); specimens looked at by the agent, not by a person |
| K-combo | **The editable combo box**, routed in one call (`ComboBox::on_event`, `on_timer`, `combo::InputOutcome`; `host`), suggestions with a muted detail (`with_details`; a choice puts the detail in the field), a check on the current row, `choose`, `with_undo`, and a settings combo row (`Form::show_as_combo`); mdmail ask M3a of 2026-12-04. Left: the screen reader's node (`a11y::editable_combo_box`), a combo row in the paged form | done, merged in #223 (`cc79afc4`); specimens looked at by the agent, not seen by a person |
| K-f | **Rich text in the text area** | closed 2026-12-04, superseded by K-rich: the styled block is `richtext::block`, not a mode of `TextArea`; K-rich part D (the input method) completes the replacement |
| K-feed | **A feed**: a bottom-anchored list of items whose heights change after they are added (`feed::Feed`, a private `Sections` inside), following the end within a slop, holding the top item otherwise, `is_stuck()` for a jump-to-latest button; mdmail ask M2a of 2026-12-04. Left: its drawing, keys and the wheel (the app's), the screen reader (K12) | done, merged in #249 (`3a0012a4`); draws nothing, so no specimen |
| K-hcsel | **Selection in high contrast, the Windows way**: an opaque Highlight fill with HighlightText for the text field, text area and rich block (`tokens::highlight_pair`, `TextField::draw_highlighted`, `TextArea::draw_highlighted`, `BlockColors::high_contrast`, `draw_text_selected`); the old calls draw as before. Still the 0.35 look under high contrast, to be wired later: `controls::field`, `controls::number` and `combo` (they need an opt-in, since their `Look::high_contrast` already means something to apps), the palette's query box, the rename field, the plan screen's field, the colour picker's hex field, the property grid's ellipsized value and the date and time pickers' marks | done, merged in #247 (`3f6b7878`); not seen in a window, not run on Linux or macOS ([feature](features/barbican-hc-selection-colours.md)) |
| K-pop | **A light-dismiss popover** (mdmail ask 3(d) of 2026-12-04): `flyout::popover::Popover` (outside press consumed by default, `pass_through_outside`, Escape and focus loss, `on_event`), `flyout::open_scope_returning` (the keyboard back to the anchor), `Flyout::align`, and `Cx::forget_click` (a dismiss click and a quick second click are not a double click). Left: a `Flyout::fit(RootFit::Slide)`, the screen reader's `set_controls` link (TK-5) | done, merged in #248 (`26d957a4`); specimens looked at by the agent, not seen by a person |
| K-italic | **Italic text leans**: parley's synthetic skew is applied in the glyph engine (toolkit rasteriser and DirectWrite), advances unchanged; faces with a real italic use it. Left: synthetic embolden (a faux bold needs wider advances, which moves layout) | done, merged in #238 (`eec430b5`) |
| K-folder-picker | **A filtered folder picker in a cascade** (mdmail ask 2): one level for Move to folder, with a search field and a foldable folder tree | merged in #290 (`3beddd6`); the follow-up in #292 (`f24bc839`) keeps the field in place and preserves hosted input after a keep-open choice ([feature](features/k-folder-picker.md)) |
| K-drop | **A file drop with the client point** (`Config::file_drop_points`, `Event::FilesDropped(FileDrop)`); mdmail ask 9. Windows reads the point; macOS and Linux give `None` | done; merged (ce147b78); see [barbican-file-drop-point](features/barbican-file-drop-point.md) |
| K-reveal | **An opt-out of the #215 reveal for a child the app primes itself** (mdmail, option b): `child_window::PresentOrder::{Reveal, MoveThenPresent}` (`#[non_exhaustive]`), `Cx::set_child_present_order` per child and `Cx::keep_child_order_this_frame` for one frame; an opted-out child is moved and presented as before #215, other children and the default keep the reveal ([features/barbican-child-present-order.md](features/barbican-child-present-order.md)) | done, merged in #239 (`855d2a16`). Not seen with a real WebView2 or a flicker recorder |
| K-rich | **A styled-text editing surface for mdmail's composer**, in four PRs: A layout and geometry (`richtext::block`: `BlockText`, `RichLayouts`, `RichBlock` with hit test, caret and range rectangles, line metrics), B drawing, C movement, D input method. Not the M2b brief's selectable text, which used this id first and needs a new one | done, all four merged. A, #226 (`9759382a`): geometry and cache, draws nothing; B, #229 (`e3ecb149`): drawing in three passes (`draw_back`, `draw_text`, `draw_caret`); C, #231 (`dc78d37a`): movement (`left`, `right`, `word_before`/`word_after`, `line_start`/`line_end`, `line_up`/`line_down`, `caret_on_line`, `word_at`, grapheme steps, `Step`); D, #235 (`31665810`): the input method (`RichLayouts::compose` with `Composition`, `RichBlock::ime_area`, `draw_composition`, `richtext::ime::{Composer, ImeOutcome, candidate_area}`, `examples/rich_block.rs`), the acceptance specimen and the feature docs. What only a person with a Japanese or Chinese IME can check is listed in [features/k-rich-block-ime.md](features/k-rich-block-ime.md) |
| K-sel | **One row of rich, selectable text** for mdmail's AI panel (mdmail ask M2b of 2026-12-04; the brief's id K-rich was taken by the composer surface above, so this one has its own): `seltext::rich::RichView` over the caller's own parley pieces, links, controls and scrollers across or down, with `richtext::{lines, draw_decorations, inline_boxes}`. In stacked PRs: 1 helpers and the model (slices A and B: selection, copy, links, controls, keys, targets, wheel), 2 drawing, bars and edge scroll (C and E), 3 the host's routing (D). **Open: slice F, the screen reader's nodes (`rich::a11y`, feature `a11y`), which mdmail said it does not need now; the UI Automation text pattern; caret arrow keys; a tint while a link is pressed** | PR [#252](https://github.com/Kaan88/markdown-shared-rs/pull/252) (A and B) and PR [#255](https://github.com/Kaan88/markdown-shared-rs/pull/255) (C and E) and PR [#257](https://github.com/Kaan88/markdown-shared-rs/pull/257) (D, host), all merged; specimens looked at by the agent, not seen by a person |
| J1 | **Composition layers, the core** (from the spike `spike/composition-layers`): the softbuffer present unchanged, and beside it opt-in DirectComposition layers for content of the application's (a WebView2 composition controller, a swap chain) under a front surface with the toolkit's pixels that overlap a slot; a focus-only child registration; the resize asked for during a frame ([features/j1-layers-core.md](features/j1-layers-core.md)) | done in #348 (`0b3b9ba2`); Linux in #355 (`dd0cd7e4`) (the pixel route, [features/j1-layers-linux.md](features/j1-layers-linux.md)); macOS in #354 (`fedb3f2f`). Left over: on macOS a border drag, typed keys and real clicks by a person; Sprawl's map as a layer; the hand checks in the feature note (foreground focus, a border drag, a 4K monitor, a DPI change, a second monitor); a lost device was only simulated |
| K-strip | **The strip a visible child exposes by moving or shrinking is refreshed first** (mdmail ask 7): `host` fills old rectangle minus new minus other visible children from this frame's bitmap before the move; a native child moved after it uses `SWP_NOCOPYBITS`; the opt-out is #239's `MoveThenPresent` ([features/barbican-child-exposed-strip.md](features/barbican-child-exposed-strip.md)) | done, merged in #254 (`ee05dff3`). Not seen with a real WebView2 or a flicker recorder |
| K-cover | **Freeze a reader's visible pixels while its next size settles.** Per-child Windows host opt-in for mdmail, with readiness and a timed release | implemented in #267 (`8128004a`) ([feature notes](features/barbican-child-cover.md)); mdmail's composed-frame measurement remains open |
| K-native-menu | **Show a context menu above a native child** (mdmail). AppKit and the GTK X11 host accept the toolkit's submenu nodes. | Implemented in #315 (`c448df35`). [Feature notes](features/k-native-menu.md) |
| K-j | **Skin shape tokens** | open |
| K-ink | **Text and icons on an over-chrome fill** (mdmail's ask 6): `Painter::over_chrome_ink`, `text_over_chrome`, `icon_over_chrome`; existing text and icon drawing unchanged | done in the pull request that adds [features/barbican-ink-over-chrome.md](features/barbican-ink-over-chrome.md) |

Also wanted by Barbican, already rows here: L5 (rename in place), P8b (the hand-over reaching a
winit window); L9 (images on the clipboard) after its switch. No longer wanted by Barbican: W9,
X6, L4, and W1 beyond its damage regions.

## Claude Switch (2026-11-26)

Claude Switch (`Kaan88/claude-switch`, public) is a terminal application built on this toolkit,
whose pin is in [CATALOGUE.md](CATALOGUE.md#other-sibling-libraries). Its `docs/TODO.md`, "For the toolkit", lists 18 things its authors
had to work around; the owner asked for them to go on this roadmap (2026-11-26). Its numbers are
given in brackets. Already covered here: plain and icon buttons outside dialogs [2], a search box
[3] and a badge [4] are K4; dropping files is K8; pictures on the clipboard are L9. When an item
lands on `main`, tell the Claude Switch session the commit, so the app can raise its pin.

Claude Switch also asked for CS16–CS18, the font settings below; the owner approved them on
2026-11-26.

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| CS1 | **A translucent terminal background** [15]. `termview` draws the default background (and, if asked, the padding round the grid) at a chosen opacity over the window backdrop (Mica, Acrylic, frost), while glyphs, the selection and the cursor stay opaque; one even alpha for the screen, with ink lifted rather than its background, keeps text readable on any desktop colour | M | high | `termview`, `Painter::set_frost_key`, X11 | done in #47 (`5665039d`): per-pixel alpha independent of the chrome veil; opaque fallback; Windows smoke and pixel tests, not visually inspected in a live window. Boxed grey runs under 100% opacity fixed in #162 (`4969c96`): one even alpha for the screen, dim ink lifted (`lift_ink`) instead of its background boxed, explicit backgrounds share the alpha unless their ink cannot stay readable, block elements stay opaque; sheet `terminal_dim_backdrop_sheet`, not seen in a live window |
| CS2 | **A cursor shape the application chooses** [16]. A renderer-side override on `termview::View` (block, bar, underline; blink on or off), used while the program has not set a shape with DECSCUSR and giving way when it has; visibility and wide-character coverage stay right. No escape sequences fed into the grid | S | low | `termview`, `mdshared_term::Screen` | done (PR #46, 2d40e07) |
| CS3 | **Insert and F13-F24 in `keys::KeyName`** [10]; `mdshared_term::input::Key` has them already. Added keys only (the enum's rules in AGENTS.md apply) | S | low | `keys`, `host` | open |
| CS4 | **The wheel in lines** [13]. `Event::Wheel` gives pixels only, and Shift+wheel arrives as `dx`: say whether the system sent lines or pixels, and the lines | S | medium | `host`, W1 | open |
| CS5 | **`chrome::draw_tab` that can be placed and styled** [8]: a y not fixed to the title row, a chosen icon, a tab with no close button, and a fill other than `pal.bar` (the app passes a whole palette per tab today) | S | low | `chrome` | done in #394 (`5025d6f8`): `chrome::Metrics`, `chrome::TabStyle`, `pane::Metrics` and `*_with` layout, hit-test and drawing helpers ([features/cs5-chrome-pane-metrics.md](features/cs5-chrome-pane-metrics.md)) |
| CS6 | **The selection's colours in `termview`** [14]. `draw::look` replaces a selected cell's background after `Scheme::cell_colors`; with `selection_text: None`, explicit backgrounds and inverse glyphs can lose contrast against the fill, and a full-block glyph can cover it | S | medium | `termview` | open |
| CS7 | **A local line in `mdshared_term::Screen`** [12]: text the application adds (an end-of-program notice) without feeding escape sequences | S | low | `mdshared_term::screen` | open |
| CS8 | **A colour swatch on drop-down and menu items** [1] | S | low | `menu`, `dropdown` | done: `menu_rows` `Lead::Dot`, `dropdown` opt-in dot (07b492dc) |
| CS9 | **A label and value grid** [4] (the badge is K4) | S | low | `layout`, `table` | done: `propgrid` ([features/cs9-propgrid.md](features/cs9-propgrid.md)) |
| CS10 | **Relative time and the local offset in `fmt`** [5]: "3 h ago", and the local time-zone offset | S | medium | `fmt` | open |
| CS11 | **Models for a confirm dialog and a text prompt** [6] | S | low | `overlay`, `textfield`, K4 | open |
| CS12 | **`InfoBar::hit` and `parts` without a `Painter`** [7] | S | low | `infobar` | open |
| CS13 | **Getters on `mdshared_pty::Command`** [9] besides `program()`: the arguments, the folder, the environment | S | low | `mdshared-pty` | open |
| CS14 | **`host::App::raw` without a winit type the toolkit does not re-export** [11]: re-export it, or give `raw` a type of the toolkit's | S | medium | `host` | open |
| CS15 | **The settings forms** [17, 18]: colour rows and a card style on `settings::pages::Form`; the grouped form's style reaching its own dropdown menus and colour-picker flyouts | M | medium | `settings`, `settings::pages`, `menu::Look` | open |
| CS16 | **List the installed font families.** Give each family once, sorted by name, with a monospace flag. Use the fontique collection `mdshared_text::fonts::shared_fonts` already loads; read `post.isFixedPitch` and PANOSE, and cross-check against equal glyph advances. Done when a test finds at least one monospace and one proportional family on each OS, and the API is in the catalogue | S | medium | `mdshared_text::fonts`, fontique | open |
| CS17 | **Let the app choose the painter's fonts.** An additive setter in `gfx` for the interface family, the monospace family and a size scale. Changing any of them triggers a relayout and repaint; the private `UI_FAMILY` and `MONO_FAMILY` stay the defaults. Done when a pixel test shows the chosen family in buttons, menus and fields and the defaults are byte-identical | S-M | medium | `gfx`, `mdshared_text::fonts` | open |
| CS18 | **A font-picker row for settings.** Closed, it shows the family in its own face and the size. The popup has a search field above the CS16 list, names drawn in their own faces, a preview line and a monospace-only filter. Apply, Cancel and a click outside work as they do in the colour picker. Depends on CS16 and the colour picker confirm fix | S | medium | `settings`, `colour_picker`, `textfield`, CS16 | open |
| CS19 | **A lock around the self-update** [24]: `selfupdate` writes `<exe>.new` with no lock, so two users updating at once can race. Take an exclusive lock around stage and swap, and create `.new` with `create_new` and no write sharing, as `appimage/lock.rs` does | S | medium | `mdshared-app::selfupdate` | merged in #309 |
| CS20 | **Keep the installed executable path present during a Windows self-update** [25]: keep a hard-linked backup and replace the installed name in one operation when supported. See [the probe and fallback](features/cs20-windows-executable-replacement.md) | S | medium | `mdshared-app::selfupdate` | merged in #310 |
| CS21 | **A public caret point on `TextField`**: `FieldInput`'s `caret_point` is private, so an app that routes a bare field itself opens the keyboard's edit menu (Menu key, Shift+F10) at the field's left edge instead of at the caret | S | low | `textfield` | open |
| CS22 | **`Dropdown::input_event` and `MenuButton::input_event` without a host `Cx`**: a public route like the one the toolkit's own tests use, so an app can test its wiring of the control | S | medium | `dropdown`, `menu`, `host` | open |
| CS23 | **A "still the same executable" query on `updater::Guarded`**: let an app say before an update check that the running file was replaced, not only at install time | S | low | `mdshared-app::updater` | open |
| CS24 | **Shadow strength above 1 in `gfx::set_shadow_scale`**: the scale is held to 0..1, so an app whose "soft shadows" setting goes to 2 cannot drive every shadow (the toolkit's own cards and menus) from it | S | low | `gfx` | open |
| CS25 | **HTML beside plain text on the clipboard**: `platform::set_clipboard_text` takes plain text only; a call that sets both formats, so a copied Markdown answer pastes as rich text | S | medium | `platform` | open |
| CS26 | **A uniform default background under `BackgroundOpacity`** (with CS1): draw every default-background cell at the `normal` opacity and use 255 only for the selection, a block cursor, inverse video and explicit backgrounds, so a translucent terminal has no patchwork of opaque cells | S | low | `termview` | open |
| CS27 | **Text input beyond `KeyName`** (with CS3): IME composition, and Ctrl+Alt+letter on AltGr layouts reaching the app as the typed character rather than a chord | M | medium | `host`, `keys`, `textfield` | open |

## Left over from what exists

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| X13 | **Share the Markdown page renderer.** From [mdview `01f67b2`](https://github.com/Kaan88/markdown-viewer-rs/tree/01f67b2aba1a89e0e1ccfba5f423b1b8085a6b99): `mdshared-md-core` (parser, document model, find, selection and task marks), `mdshared-md-render` (headless layout and paint), `mdshared-md-preview` (wire format and render loop), `mdshared-md-engine` (SVG, TeX and Mermaid; binary still `mdview-engine`), and `mdshared-md-engine-proto` (helper wire format). Keep mdview's window, commands, tabs, session and presentation mode in the app; use existing `mdshared-app` plumbing for files, watching, single instance and updates. | M | medium | `mdshared-text`, `mdshared-highlight`, `mdshared-app` | Done in #50 (`33e94cac`); switching mdview and mdedit to the toolkit copy and moving their pins is mdapps' step. |
| X1 | **See the animations in a window.** mdmix runs the motion (the owner has seen it and likes it); still unseen: the spinner and bar on `cycle`, a caret on `blink`, a page switch cut short by a resize | S | medium | `docs/ANIMATION.md` | open |
| X2 | **Check the Linux reduced-motion reading on a real desktop.** KDE Plasma and GNOME: the three portal keys, the `SettingChanged` signal, the wake | S | low | `platform`, LINUX.md | open |
| X3 | **Motion for the rest.** `notice` bars, the command palette, the tree's disclosure, the tab strip, a menu's hover row | M | medium | `anim`, each widget | done, on main, and the tree's disclosure on main (`Painter::icon_rotated`, `glyph::draw_disclosure`, `disclosure_turn`, `draw_disclosure_animated`, and the opt-in `expander::draw_expander_turning`; each the plain `RIGHT` or `DOWN` icon at rest; not seen by a person in an application): `Menu::draw_in_animated` (the hover row fades; at once under high contrast), `Palette::draw_presence` and `presence_bounds`, `notice::draw_sliding` and `bar_height`; the tab strip's hover is D4. Pixel-tested: each is its plain draw at rest |
| X4 | **A stack of toasts.** `anim::Transient` is one slot; several toasts each leaving on its own | S | low | `anim::Transient`, `overlay::Bubble` | done, on main: `anim::Stack` (push with a time to leave, `hide`, `keep`, `tick`, `deadline`, at most three shown by default, `frame` gives each its presence and an animated lift); the caller draws each `Bubble` moved up by its lift |
| X5 | **`pool`: cancel by key, and results in a chosen order.** | S | low | `mdshared_app::pool` | done: `Pool::cancel`, `Pool::drain_ordered` (feat/pool-cancel) |
| X6 | **`commands`: chord sequences (`Ctrl+K Ctrl+S`) and keymaps per context.** | M | medium | `commands`, `keys` | open |
| X7 | **Compare `mdshared-term` with a real terminal.** Run a known test suite (vttest, esctest) through `Screen` and note the differences; nothing was compared with xterm | M | low | `mdshared-term` | open |
| X8 | **The text field's caret on `Animator::blink`.** `textfield` has no blink of its own; give it an animator and `platform::caret_blink_time()` | S | medium | `anim::cycle`, `textfield` | done |
| X9 | **`system_is_dark` off the UI thread on Linux.** It blocks up to 500 ms and caches false on a timeout, as `motion_reduced` did; `platform::LastGood` and the listener are there to reuse. Owner decides: mdview and mdedit call it, and the first answer would come later | S | medium | `platform` | done (feat/x9-dark-off-thread, two commits): `system_is_dark` keeps the portal's last answer in `platform::LastGood` and reads through the same worker and `SettingChanged` listener as `motion_reduced` (one shared `start_reading`/`ask_in_background` and `read_and_watch`). The first call in the process still waits up to 500 ms for the first answer (so mdview and mdedit behave as before) and stores no false on a timeout; every later call never blocks. `platform::watch_system_dark(wake)` wakes on a change. Not run on a real Linux desktop (type-checked only) |
| X10 | **A page switch that survives a resize.** Redraw the old page at the new size and `begin_with` it | S | low | W1, `anim::PageTransition` | done: `PageTransition::fits` and `rebase` (feat/x10-page-resize); not seen in a real window (no application or example drives `PageTransition`), pixel-tested |
| X11 | **A veil strength for the backdrop.** The veil over Mica and Acrylic is fixed (Mica 0, Acrylic 150); Purge, whose Mica and Acrylic strength is a setting, re-keys the frost itself. A setter on the host or a veil on `frost::Key`, opt-in. Asked for by Purge, 2026-11-25, not blocking | S | low | `frost`, `host` | done: `Frost::set_veil` and `Cx::set_backdrop_veil(Option<u8>)`, f94d1b6 (PR #27); not seen on a frosted window |
| X12 | **Faster region blends.** `anim::region::Snapshot::crossfade` and `moved` work one pixel at a time on one core: 3.5-6 ms for an 860k-pixel region on Purge's machine. Whole words at once and bands of rows across cores would bring it to about 1-1.5 ms, and Purge could go back to `PageTransition` from its own transitions; `PageEffect` could also gain Scale and Depth. Pixel-identical to today's blends. Asked for by Purge, 2026-11-25, not blocking | M | medium | `anim::region`, `anim::PageTransition`, `pool` | open |
| I6 | **Bound the image store's decoded memory.** From the full review. One paragraph naming many distinct huge images decodes them all, and on Windows one file under many spellings is decoded once per spelling. Fixes only. Three approaches were tried and rejected in review: a per-frame budget; retained thumbnails with disk spill; canonical file identity (it hit hard links, ReFS ids, NTFS streams and inode reuse) | M | medium | the image store | open |
| H1 | **Hand-over fixes, pre-existing on `main`.** A stalled file-system lookup blocks later requests; serial uploads can time out a concurrent sender; text is read before the destination is checked; a paths-only listener reports Taken for a document with no file (pinned by a test); the updater prints the install path on success. Fixes only | S | medium | `mdshared_app` single instance, the updater | open |
| TF1 | **Text field: Unicode line and paragraph separators on Ctrl+V.** Since `8da9b3d`, non-secret keyboard Ctrl+V converts them to spaces, where it used to keep them (pinned by a test). The owner decides whether to restore the old behaviour | S | low | `textfield` | open, owner decides |
| TG1 | **Task-toggle guard and a literal `$$`.** The guard refuses every write in a document that shows a literal `$$`. By design and conservative; narrow it only if it gets in the way | S | low | the task-toggle guard | open |
| AI1 | **Before release: run the real mdview and mdedit AppImages through the updater checks**, mounted and extract-and-run (the 2026-11-27 run in [LINUX.md](LINUX.md) used a stand-in image) | S | medium | LINUX.md, the apps' AppImages | open |
| I14 | **Authenticate the "Move them in" undo record.** From the full review. A forged run record makes undo create a file at any path the record names. Stricter consistency checks were tried and rejected in review (each round broke undo of genuine older runs); a real fix needs a record the shared library can't forge, e.g. signed with a secret kept outside it | M | medium | `runs`, `moves` | done: `b7eb768`, signed records ([features/i14-signed-run-records.md](features/i14-signed-run-records.md)); the owner decided to sign |
| SZ1 | **Split files that were already over 1,000 lines on main**: `mdshared-app/src/runs.rs` (about 7,500 lines), and in `mdshared-ui` `settings.rs`, `menu.rs` and `palette.rs`. A pure move with no behaviour change, in its own PR | M | low | those files | open |
| R1 | **Review fixes not done when toolkit work stopped on 2026-11-27**: important findings I16-I18 (pty, highlight) and I26-I27 (D-Bus calls, notification clicks), and the 64 minor findings, all in the full review of 7da7b22 | L | medium | several crates | done in #81 (`4d25fa4a`) for the important ones and part of the minor ones; the rest are R2-R5. Fixed: I16 and I17 (pty Unix reader on `poll` with a wake pipe: the forced end only once the master is quiet, the master closed on drop, slave close-on-exec; tests for CI's Linux and macOS runners: compiled, not run), I18 (`invalidate_from` at the frontier), I26 (5 s method timeout on the notification and tray connections), I27 (one listener thread on one match rule; a close is ordered against the `Notify` reply by the server's serials, so a late close of a replaced notification keeps its replacement); minor 4, 7, 8 (pty and fetch pins), 9, 14, 16, 17 (also the recycle bin's and the macOS Applications search's `HOME`), 27, 28, 29, 30, 33, 35, 37, 40 (docs and the dead alias arms), 48, 53 (scroll bars, `elide`, `table` minimum, tooltip and meter `Duration::MAX`, waveform cache, `underline_range`), 56, 57, 58, 60, 63 (notification ids forgotten on every close, body escaped for markup servers) and the code-doc defects of 64; docs for 5, 11, 12, 15, 19. I19 no longer applies (Paste works in a secret field on main). Per-finding list in the worker's report |
| R2 | **Review minors in `mdshared-text`**, left while that crate was being reworked: `Bitmap::rrect` with a NaN size (53), debug-build overflow in `text.rs` and `bitmap.rs` (54), `Image::scaled(u32::MAX, 1)` (55), `expect("font")` in the draw path (62). Fixes only | S | low | `mdshared-text` | implemented in #385 (`5011bfb2`) ([picture limits](features/r2-picture-panics.md)) |
| R3 | **Review minors that change what an application sees; the owner decides each**: `manifest_env` and `MDV_ENGINE` honoured in release builds (10); paths sent through `display()` over the line-framed hand-over (13); `settings::write_atomic`'s one shared `<name>.tmp` (18; the doc names it and a runs test depends on it); ConPTY closed before the program is terminated (36); REP not capped by the grid (38; a cap moves the cursor and the scrollback); a drive-letter link skips its fragment and percent-decoding, `file:notes.md` resolves against the working folder (45); HTML export embeds any local image (51); the engine's `MDV_ENGINE_STALL` hook and no memory limit (52); no private-address rule for image downloads (5, documented only) | M | medium | `mdshared-app`, `mdshared-pty`, `mdshared-term`, `mdshared-md-core`, `mdshared-md-render`, `mdshared-md-engine`, `mdshared-fetch` | all nine fixed (owner's decision: a document or a release build does not reach outside its folder or the machine, or honour a developer hook, without saying so): 36, 38, 45, 51 and 52 in #114 (`8f0c57aa`) ([features/r3-review-minors-36-38-45-51-52.md](features/r3-review-minors-36-38-45-51-52.md)); 5, 10, 13 and 18 in #115 (`abb554af`) ([features/r3-document-and-release-reach.md](features/r3-document-and-release-reach.md)) |
| R4 | **Review minors left open, fixes only**: fetch 1 (WinHTTP watchdog across a closure of calls), 2 (`ready` unbounded), 3 (failure entries), 6 (cache file permissions); app 20 (`ReadDir` error loop), 21 (pool burst), 22-26, 31, 32, 34 (library, notes and runs); highlight 39 (`Instant::now` in the model); md 41, 42 (the fix breaks I1's guard test, which builds its decoy on this bug: change both together), 43, 44, 47, 49, 50 (46 is covered by I5's fix and the existing NaN guards); ui 53 (`shadow/client`, `corners`), 54, 55, 59, 61, 62 (`thumbs`, `plan`) and the rest of 63 (tray, media session, KWin script, portal threads, `open_url`, `blur/wl`, `desktop_entry`, `shadow` doc, `a11y` scale) | L | medium | several crates | open |
| R5 | **Rules and docs from the review (64)**: AGENTS.md's `unsafe` list (add `mdshared-pty`, `tray/win`, `notify/toast`, `media_session/smtc`, `window_state`; `desktop_entry` has none) and its crate table (the five `mdshared-md-*` crates); missing `SAFETY` lines (`platform.rs:790`, `place.rs:49, 327`, `window_state.rs:392`, `snap.rs:597`, `shadow/wl.rs:130`; `platform.rs:226-230` above the wrong line); \"Deliberately not here\" sections; closures other than a wake (`single::deliver`, `updater` `post`, `foldersearch`, `tree`); ranges not pinned exactly; CI actions named by tag. Files over 1,000 lines are SZ1 | M | low | AGENTS.md, several crates, `ci.yml` | partly: the files with `unsafe` are listed in `.github/unsafe-allowed.txt` and checked by CI, the CI actions are pinned to commits (#357, `2ce2ec58`), and AGENTS.md's crate table has the `mdshared-md-*` crates (2026-12-22). The rest was not checked again |
| R6 | **A rounded box or outline with an absurd radius allocates without bound.** Found while building TK-8 (PR #227): `Painter::rbox` / `outline` with a radius like `1e9` loops and allocates about 34 GB instead of clamping the radius to half the short side first, as `gradient` and TK-12's `hatch` already do. Pre-existing. Clamp once where the path is built, with a test at `1e9`, infinity and NaN | S | medium | `mdshared-ui` `gfx` | partly: read in the code on 2026-12-22, `rbox_dev` and `outline` hold the radius to half the short side. Open: try the reported call again, and a test at `1e9`, infinity and NaN |
| R7 | **A flaky single-instance discovery test in `mdshared-app`.** `single::overlap_tests::fixture::discovery_opens_the_gate_and_lifetime_lock_read_only` (`fixture.rs:146`) failed once on Linux CI for PR #247, which does not touch `mdshared-app`; a rerun is the workaround. It depends on port and file timing. Find the race (what the fixture waits on before it asserts) and make it wait on the event itself, with no longer sleeps. | S | medium | `mdshared-app` `single` | open |
| TK1 | **Draw with a fixed list of font files.** Purge's TK-1 (`docs/TOOLKIT_REQUESTS.md` in Purge; review B1 of its consent dialog): the broker's elevated consent dialog must draw every glyph from three named files in the system's font folder, never from the system's collection, where a per-user font can take a family name. A text engine with a fixed list, a test of which characters it can draw, a `Gfx` and a host window that use it | M | medium | `mdshared-text` fonts, `gfx`, `host` | done in #80 (`aff4312c`): `mdshared_text::{fixed_fonts, FixedFonts, FixedFontsError}`, `FixedFonts::undrawn` and `has_glyph`, `MAX_FONT_FILE`, `Gfx::with_fonts`, `Face::weight`, `host::Config::fonts`, `examples/fixed_fonts.rs` ([features/tk1-fixed-font-files.md](features/tk1-fixed-font-files.md)); written by Claude Opus 5.5, 2026-11-28. Tested with generated test fonts; not run with Windows' own Segoe files; not run on Linux or macOS here; not seen by a person |
| TK11b | **Two opt-in tile looks for Purge's treemap** (follow-up to TK11): `TileLook::band_line_inside_only(bool)` draws the band's top line only where the band starts below the tile's top, and `TileLook::inspected(bool)` draws the mockup's 2 px accent ring; both default off, so `draw_tile` is unchanged unless called | S | low | `mdshared-ui` `treemap` | done in #258 (`bd234163`) ([features/tk11-treemap.md](features/tk11-treemap.md), TK-11b); written by Claude Sonnet 5.5, 2026-12-04. Not seen by a person |
| TK2b | **The rail's `Look` opt-ins and a tip on labelled rows** (Purge's TK-2 follow-ups, `docs/TOOLKIT_REQUESTS.md` in Purge, "Follow-ups at `56dbab1`"): `rail::Look::{icon_inset, pad_top, translucent_hover, muted_floor, rule_inset, pill_h, count_text, fold_icon, tips_expanded}` (each off by default, with `with_*` builders) so Purge can call `Rail::draw` instead of painting its rows, and `Rail::tip` answering for a labelled row while expanded (the mockup's "Programs (Ctrl+1)") | M | low | `mdshared-ui` `rail` | done in #241 (`1d3c5207`): [features/tk2b-rail-looks.md](features/tk2b-rail-looks.md); `Look::default()` draws, lays out and tips as before, pixel-tested against a copy of the old code; written by Claude Sonnet 5.5. Not seen by a person; Windows only (headless); Linux and macOS only compiled by CI |
| TK3 | **Fourteen glyphs for Purge's TK-3** (`docs/TOOLKIT_REQUESTS.md` in Purge): SPARK, PAUSE, CLOCK, TREEMAP, DRIVE, KEY, WINDOW, HALF, DIAMOND, and Purge's own SHIELD, LOCK, FILTER, BOX, GEAR | S | low | `mdshared-ui` `glyph` | done in #217 (`d9b4e7cf`): the constants and `glyph::ALL` entries, `tk3_sheet` specimen ([features/tk3-glyphs.md](features/tk3-glyphs.md)); written by Claude Opus 5.5, 2026-12-03. Not seen by a person; Linux and macOS run only in CI |
| TK4 | **A scrollbar's thumb drag and track paging** (Purge's TK-4, `docs/TOOLKIT_REQUESTS.md` in Purge): the geometry and drawing existed; nothing public drove a bar, so each page wired `scrollbar` and `offset_for_thumb` by hand. A clock-free pointer model on any bar pair (`Rows::thumb`, `Sections::thumb`, a bare `scrollbar`, `ScrollArea::bars`), wrapped by `ScrollArea` | L | medium | `scroll`, `viewport`, `scrollarea`, `host` | done in #220 (`ed64ed7f`): `scroll::{BarPointer, BarOutcome, Bar, BarHit, bar_at, scrollbars_inset, corner_ends, draw_pair, draw_pair_animated}`, `Viewport::bars_inset`, `ScrollArea`'s pointer methods, `bar_ends`, `input_event`, `on_timer`, `draw_bars_live[_animated]`, `scroll_bar_pointer_sheet` specimen ([features/tk4-scrollbar-pointer.md](features/tk4-scrollbar-pointer.md)); written by Claude Opus 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not seen by a person |
| TK5 | **UI Automation nodes for open menus, drop-down lists and result lists** (Purge's TK-5, `docs/TOOLKIT_REQUESTS.md` in Purge): `a11y::{menu, cascade, dropdown_list, combo_list, palette, editable_combo_box, set_active_descendant, set_controls, cascade_row, palette_entry}`, `Request::node`, `Tree::{hide_behind, accepts}`, `Cx::accessibility_accepts`, `Cascade::highlight`, `Palette::select` | L | high | `mdshared-ui` `a11y`, `menu`, `submenu`, `palette`, `host` | done in #222 (`56dbab1c`): [features/purge-tk5-popup-nodes.md](features/purge-tk5-popup-nodes.md); `tests/uia/popup_access.ps1` 46 checks pass on the host with `examples/popup_access.rs` (2026-12-04), `purge_shape.ps1` and `host.ps1` still pass; written by Claude Opus 5.5. Not tried with Narrator; not seen by a person; Linux and macOS only compiled. AccessKit 0.25 does not give UIA the shortcut or the access key, so the shortcut is also in the description; upgrading AccessKit is the owner's call |
| TK10 | **A count on each option of a selector bar** (Purge's TK-10, `docs/TOOLKIT_REQUESTS.md` in Purge): `segments` took only labels, so a count pasted into a tab's label was drawn in its weight and read by UIA as part of its name | M | low | `segments`, `a11y::tab` | done in #230 (`94b3943f`): `segments::{Segment, bar_width_with, selector_rects_with, draw_selector_with, draw_selector_animated_with}` ([features/tk10-segment-counts.md](features/tk10-segment-counts.md)); figures are a fixed width per digit, not tabular (TK-24 is Purge's request for that); written by Claude Opus 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not seen by a person |
| TK11 | **A treemap for Purge's TK-11** (`docs/TOOLKIT_REQUESTS.md` in Purge): weighted tiles for the Footprint view, with hit test, keys, a Rest tile, hatched shares and a UIA list | L | low | `mdshared-ui` `treemap`, `a11y` | done in #236 (`3640a337`): `treemap::{layout, Options, Layout, Tile, tile_at, nav, position, ink_on, draw_tile, TileLook, tile_fill}`, `a11y::{tile_list, TileRow}`; `Layout::Balanced { flip: 1.7 }` is Purge's mockup split, `Squarified` the default ([features/tk11-treemap.md](features/tk11-treemap.md)); written by Claude Sonnet 5.5, 2026-12-04. Not seen by a person; Linux and macOS run only in CI |
| TK5b | **The palette query box's edit menu as UI Automation nodes** (Purge's follow-up at `56dbab1`, `docs/TOOLKIT_REQUESTS.md` in Purge): TK-5's `a11y::palette` gives the query box and the results, not the edit menu the query box opens (Cut, Copy, Paste, Select all, Undo, Redo), so its rows cannot be read or invoked by UIA. Expose it as `a11y::menu` nodes owned by the query box, as the text area's edit menu would be | S | low | `mdshared-ui` `a11y`, `palette` | open |
| TK12 | **Hatch fill and dashed stroke for Purge's TK-12** (`docs/TOOLKIT_REQUESTS.md` in Purge): hatched Footprint tiles, the Weak band and drive bars, the dashed drop frame | M | low | `mdshared-ui` `gfx`, `tokens` | done in #224 (`b7414378`): `Painter::{hatch, stroke_path_dashed, frame_dashed}`, `gfx::Hatch`, `tokens::hatch_ink`, the `hatch_specimen` example ([features/tk12-hatch-and-dashes.md](features/tk12-hatch-and-dashes.md)); written by Claude Opus 5.5, 2026-12-04. Not seen by a person; Linux and macOS run only in CI |
| TK14 | **The dimming scrim and the modal sheet for Purge's TK-14** (`docs/TOOLKIT_REQUESTS.md` in Purge): `overlay::{draw_scrim, draw_scrim_with, scrim_alpha, scrim_presence_bounds, sheet_card}` and the `Sheet<K>` model with `SheetOutcome` (press, release, key, hit, cancel on a focus scope) | M | low | `mdshared-ui` `overlay` | done in #232 (`80f8e921`): [features/tk14-sheet-scrim.md](features/tk14-sheet-scrim.md); written by Claude Sonnet 5.5, 2026-12-04. Not seen by a person; Linux and macOS run only in CI |
| TK19 | **An avatar's look** (Purge's TK-19, `docs/TOOLKIT_REQUESTS.md` in Purge): a rounded-square program tile with an initial as the fallback for a picture. `draw_avatar` stayed round and chose its own colours | M | low | `controls::display`, `picture`, `gfx` | done in #233 (`ab9c7da1`): `display::{Radius, AvatarLook, draw_avatar_with, initial}`, `Painter::text_ink_center`, `Picture` documented as one per drawn size ([features/tk19-avatar-tile.md](features/tk19-avatar-tile.md)); written by Claude Sonnet 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not seen by a person |
| TK20 | **A stepper for Purge's TK-20** (`docs/TOOLKIT_ANSWERS.md` in Purge): a row of steps with done, busy, current, pending, warning, failed and skipped marks, a busy ring that turns once in 1.4 s with its gap at three o'clock, wrapping to two rows, the success-ink connector, UIA list items and a polite status node | M | low | `mdshared-ui` `stepper`, `a11y` | done in #237 (`d94c7f2f`): `stepper::{State, Step, Look, Layout, layout, label_widths, damage, draw, draw_at, draw_animated, Words, item_label, status_text, accessibility}`, `a11y::live_text`, the `stepper_sheet` specimen ([features/tk20-stepper.md](features/tk20-stepper.md)); written by Claude Sonnet 5.5, 2026-12-04. Not seen by a person; not heard with Narrator; Linux and macOS run only in CI |
| TK7 | **A tri-state tick in a table's header** (Purge's TK-7, `docs/TOOLKIT_REQUESTS.md` in Purge): `check::{draw_tick_mixed, draw_tick_state, draw_tick_state_animated}` over `controls::checkbox::State`, `State::toggled`, `table::{draw_header_check, header_check_hit}`, `HeaderStyle::skip_untitled_edges`, `a11y::set_sort`, and a recipe for a header over `Sections`. No `HeaderHit::Check`, no field on `Tick` or `Column` | M | medium | `mdshared-ui` `check`, `table`, `controls::checkbox`, `a11y` | done in #225 (`9bc986be`): [features/tk7-header-tick.md](features/tk7-header-tick.md), `table_header_tick_sheet` specimen; written by Claude Opus 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; the UIA example and script not done; not seen by a person. The new mixed bar is snapped to device pixels while `CheckBox`'s is not: an owner decision to confirm |
| TK8 | **A cell meter** (Purge's TK-8, `docs/TOOLKIT_REQUESTS.md` in Purge): `slider::{draw_progress_with, ProgressLook}`, a 2 DIP bar snapped to whole device pixels with a minimum fill, its own track and fill colours, and a contrast form that is the fill alone for a thin bar; `draw_progress` unchanged; `examples/purge_mockup.rs`'s Size bar switched to it (the owner's choice, one change to revert) | S | high | `mdshared-ui` `slider` | done in #227 (`dc4e428a`): [features/purge-tk8-cell-meter.md](features/purge-tk8-cell-meter.md); written by Claude Opus 5.5. Not seen by a person; Windows only (headless); Linux and macOS only compiled by CI |
| TK16 | **A property grid as a checklist** (Purge's TK-16, `docs/TOOLKIT_REQUESTS.md` in Purge): most existed (`set_lead_icon`, `set_note`, `with_columns(lead_width(), 0.0)`); added `Tone::{Success, Warning, Error}` (the inks of `infobar::severity_colors`), `From<Severity> for Tone`, `PropGrid::{with_lead_tone, set_lead_tone, lead_tone}` and `{set_high_contrast, high_contrast}` | S | medium | `mdshared-ui` `propgrid` | done in #242 (`510ab34f`): [features/purge-tk16-propgrid-lead-tone.md](features/purge-tk16-propgrid-lead-tone.md), `propgrid_checklist_sheet` specimen; written by Claude Sonnet 5.5, 2026-12-04. Narrator not run; not seen by a person; Linux and macOS only in CI |
| TK21 | **A stacked bar and its legend** (Purge's TK-21, `docs/TOOLKIT_REQUESTS.md` in Purge): `controls::stackbar::{Part, StackLook, bar_rects, draw, draw_with, legend, draw_legend, describe}` and `a11y::image`; the track is the caller's (Purge passes `pal.hover`) | M | low | `mdshared-ui` `controls` | done in #244 (`bb29b269`): [features/tk21-stackbar.md](features/tk21-stackbar.md); written by Claude Sonnet 5.5, 2026-12-04. Not seen by a person; Windows only (headless); Linux and macOS only compiled by CI |
| TK22 | **A timeline strip** (Purge's TK-22, `docs/TOOLKIT_REQUESTS.md` in Purge): `timeline::{Timeline, Point, Layout, Parts, Hit, Outcome, Look, draw_timeline}`, a horizontal strip of dated points with Earlier and Later paging for the History card; a new module, nothing existing changed | L | medium | `mdshared-ui` `timeline` | done in #245 (`0e1179f9`): [features/tk22-timeline-strip.md](features/tk22-timeline-strip.md), `timeline_sheet` specimen; written by Claude Sonnet 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not seen by a person; no example and no UIA script yet |
| TK23 | **The title-row search** (Purge's TK-23, `docs/TOOLKIT_REQUESTS.md` in Purge): `search::{Search, Found, Action, Lead, Empty, Footer, Outcome, rank, draw_search, draw_search_list, draw_search_presence}`, a host route (`Search::input_event`, `on_timer`) and `a11y::{search_field, search_list, search_option_id, search_entry}`: a field with a non-modal, grouped, ranked list under it, actions on each row, a footer and an empty state; a press outside closes it and comes back `Outside` for the application to pass on or use up | L | high | `mdshared-ui` `search`, `a11y`, `palette`, `menu`, `overlay` | done in #250 (`464b57a5`): [features/purge-tk23-title-row-search.md](features/purge-tk23-title-row-search.md); written by Claude Sonnet 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not tried with Narrator; not seen by a person. The pill field (slice D) is TK23b |
| TK23b | **The search's looks** (Purge's TK-23b, after TK-23): opt-ins `FramedField::{with_round_ends, with_trailing_room, trailing_rect}` (a 40 px pill with room for the Ctrl K keycaps), `Footer::shaded` and `Search::with_caps_headings`; all off by default, drawing unchanged without them | M | medium | `mdshared-ui` `controls::field`, `search` | done in #260 (`fc527667`): [features/purge-tk23b-search-looks.md](features/purge-tk23b-search-looks.md); written by Claude Opus 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI; not seen by a person |
| TK23c | **Full text of a cut search result.** Report cut title and detail and offer the hovered or current row to the caller-owned tooltip | S | low | `mdshared-ui` `search`, `tooltip`, `overlay` | done in #293 (`487c9bf8`): [feature](features/purge-tk23c-search-cut.md); run on Windows, headless; Linux and macOS not run; not seen by a person |
| TK23d | **A shared search action column.** Keep primary actions at a common right edge and extra actions to their left | S | low | `mdshared-ui` `search` | done in #296 (`a7f9d379`): [feature](features/purge-tk23d-search-action-column.md); run on Windows, headless; Linux and macOS not run; not seen by a person |
| TK25 | **A fixed Information fill for Purge's TK-25** (`docs/TOOLKIT_REQUESTS.md` in Purge): InfoBar F tints the Info fill by the accent, which moves Purge off its mockup with Violet; an opt-in for `#EEF5FC` light / `#1B2A33` dark for any accent | S | low | `mdshared-ui` `infobar` | done in #240 (`16a1a69f`): `InfoFill::{Accent, Fixed}`, `InfoBar::info_fill`, `info_fill_kind`, `severity_colors_with` ([features/tk25-info-fill.md](features/tk25-info-fill.md)); written by Claude Sonnet 5.5, 2026-12-04. A builder on the bar, not a `Look` field (a new public field would break a struct literal). Run on Windows, headless; not seen by a person |
| TK26 | **Wipe a secret field's released text** (Purge's TK-26), including composition, paste and growth | M | medium | `mdshared-ui` `textfield` | implemented in #294 (`adf57cec`). [Feature note](features/tk26-secret-field-wipe.md) |
| TK27 | **Windowed selectable request text for Purge.** Bound shaping work for a very long logical line while keeping selection and copy in the original source bytes | L | medium | `mdshared-ui` `seltext` | Implemented in #295 (`729ff3d4`). [Windowed LongText](features/purge-tk27-windowed-long-text.md) |
| TK29 | **Named groups in an editable combo** (Purge's TK-29), with sticky headings and keyboard navigation by option | M | medium | `mdshared-ui` `combo`, `menu` | Implemented in #298 (`dae192d1`). [Feature note](features/purge-tk29-grouped-combo.md). |
| TK9 | **A status chip with a tone and a leading glyph** (Purge's TK-9, `docs/TOOLKIT_REQUESTS.md` in Purge): `controls::display::{StatusBadge, StatusTone, STATUS_BADGE_H, status_badge_width, draw_status_badge, status_colors}`, a new passive type beside `Badge`, which is untouched (it and `BadgeSize` are not `#[non_exhaustive]`) | M | low | `mdshared-ui` `controls::display` | done in #228 (`2a880d70`): [features/tk9-status-chip.md](features/tk9-status-chip.md), `status_badge_sheet` specimen; written by Claude Opus 5.5, 2026-12-04. Run on Windows, headless; Linux and macOS only in CI. Not seen by a person |
| RF3 | **One area-average resampler, without a full-size buffer.** Review finding F3: `thumbs` copied `Image::scaled` only to avoid its `sh*w` float intermediate, which the tray icons still allocated | S | low | `mdshared_text::image`, `thumbs` | done in #84 (`2f1ea5e4`): `Image::scaled` computes each pixel on its own, byte-identical to before (tested against the old code), and `thumbs` calls it ([features/rf3-image-scaled.md](features/rf3-image-scaled.md)); written by Claude Opus 5.5, 2026-11-28; tests run on Windows, not run on Linux or macOS; the tray callers not run; enlarging is 1.3-3x slower than before, shrinking faster |
| GC1 | **The painter's label cache keeps one layout per colour.** `Gfx`'s cache key holds the colour, since the colour is a style of the parley layout, so a label drawn in several colours (a hover or theme fade) is shaped and kept once for each, up to the clear past 4000. Measured on Sözlük (2026-11-29, toolkit ffffe3e, a scratch count, one run: five words looked up, Settings, the line check, the full view): 2298 entries for 1198 distinct face, size, wrap and text, about 7 MB of Rust heap in all. Fix: colour the glyphs when drawing, or keep the colour out of the key some other way; and evict by use rather than clear all | S | medium | `gfx`, `mdshared_text::text` | open |
| IBR1 | **InfoBar action rectangles for Purge.** Expose the rectangles of visible actions and the overflow button, including while disabled | S | low | `mdshared-ui` `infobar` | Implemented in #283 (`28700687`) as [`InfoBar::action_rect`](features/infobar-action-rects.md). |

## Markdown preview follow-ups (2026-12-12)

| ID | Work | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| PV1 | **Validate picture dimensions before copying the wire payload.** `wire::read_update` copies the borrowed RGBA field from the message body before it checks the dimensions and length. Keep the existing wire bytes and test that a rejected picture makes no second allocation for its pixels. | S | low | `mdshared-md-preview` `wire` | done, merged in #373 (`20f67270`) and #385 (`5011bfb2`): dimensions and length are checked while the pixels are still borrowed |
| PV2 | **Bound the preview queues.** The preview can accumulate requests and updates while the other side is busy. Set limits or coalesce work while preserving request ordering where it matters and accounting for every request in the update acknowledgements. | M | medium | `mdshared-md-preview` `serve`, `serve_stdio`, preview clients | open, predates #373 |
| PV3 | **Make the largest advertised preview frame fit on the pipe.** An 8192 × 8192 full frame with all optional fields absent has a body eight bytes over `MAX_MESSAGE`. Account for the fixed fields and any optional answers when sizing or splitting an update. Test the limit with and without optional answers. | M | medium | `mdshared-md-preview` `wire`, `Server::frame` | fixed in #385 (`5011bfb2`). [Audit](features/r2-picture-panics.md#sixth-review) |
| PV4 | **Keep the enclosing link with each floated picture.** Two floated images can share an empty document offset, and the float hit then looks up the first image's link for both. Carry each image's own span information into its float box and test adjacent linked and unlinked floats at the same offset. | S | medium | `mdshared-md-render` `layout::floats`, `layout::hit` | done, merged in #382 (`9d016e82`): each float carries its own image's link |
| PV5 | **Check bitmap source lengths without overflow.** The `Bitmap::image` guard multiplies the source dimensions by four with unchecked `usize` arithmetic. Reject dimensions whose byte count overflows before comparing it with the slice length. Exercise an overflowing pair with a short source buffer. | S | medium | `mdshared-text` `bitmap` | done, merged in #385 (`5011bfb2`): `pixel_bytes` checks for overflow first |

## The owner's numbering

The task that set out this work (2026-11-24) numbered the items differently. The same items:
A5 = L2, A9 = F6, A11 = W2, A12 = L1, A13 = L7 + L8, A14 = L9, A15 = W1, A18 = W3, A19 = W4 + L3,
A20 = W5, A21 = W6 + W7, A22 = W8, A23 = W9; M1 = M3 (seek bar), M2 = M4 (knob, fader),
M3 = M2, M4 = M5 (cover art), M5 = M1 (media session); F3 = L6, F4 = F3, F5 = F5, F6 = F4,
F7 = L5, F8 = F7 (deferred); T1 = T1, T3 = T2, T6 = row damage, part of T1, T7 = T7; the
`mdshared-term` gaps = T3 + T4 + T6.

## Reviews and owner choices, 2026-11-29 to 2026-12-01

Findings of the reviews of 2026-11-30 and 2026-12-01 (ids as the pull requests name them). The
other pieces of this stretch are the K rows above.

| Ids | What | Status |
|---|---|---|
| A1, A2 | `mdshared-app`: undo holds the library folder from before its plan; Unix refuses a link as a folder | fixed; merged in #146 (`4956cb8`) |
| A3 | `mdshared-app`: a key whose owner cannot be told is left alone | fixed; merged in #149 (`00806a7`) |
| A4 | `mdshared-fetch`: a plainly local URL is refused before any proxy is chosen | fixed; merged in #147 (`da16939`) |
| A5 | `mdshared-fetch`: the resolver threads a DNS timeout leaves running are bounded | fixed; merged in #151 (`dd98f55`) |
| A6 | `LongText` measures the paragraph before the caret before taking its top | fixed; merged in #152 (`d805ad0`) |
| B1-B3 | `mdshared-text`: DirectWrite overflow checks, loader reset, `text_sheet` sizes and the COM guard | fixed; merged in #156 (`c21e1eb`) |
| B4 | Background keep checks its style write; the host refuses an unkept window | fixed; merged in #158 (`bd6bda6`) |
| B5-B7 | The `webview_child` example caps and checks its captures | fixed; merged in #159 (`a554abf`) |
| B8 | Host child ids are unique in the process | fixed; merged in #160 (`7b44285`) |
| B9, B10 | Reopen and open handlers are called unlocked; the macOS tray checks the main thread first | fixed; merged in #150 (`1d3793c`) |
| B11-B13 | Windows tray: old callbacks, its own window class, `WM_CLOSE` | fixed; merged in #148 (`a3e40c7`) |
| Fable review, slice a | `mdshared-app`: the key's two "left as it is" sentences; an unknown self is an unknown owner | fixed; merged in #163 (`38ed424`) |
| Fable review, slice b | The layout cache is bounded by its text; the text area's menu paste is always an edit | fixed; merged in #165 (`1f5e956`) |
| Fable review, slice c | The splitter strip and the date picker's Control key, with three tests | fixed; merged in #164 (`a131bae`) |
| Fable review, slice f | RichView link jitter, multi-click drags and relayout; Feed zero-height items and opt-in unfollow; wheel hand-off | implemented in #268 (`ec0eed2c`); see [feature notes](features/fable-f-rich-feed.md) and [review follow-up](features/fable-f-follow-up.md), and [end tolerance](features/fable-f-end-tolerance.md) |
| Fable review | `mdshared-md-render`: a paragraph with more styled runs than parley holds is drawn, not a panic | fixed; merged in #166 (`c499ab4`) |
| Fable review | `mdshared-app`: a line of three backticks with a backtick after them opens no fence | fixed; merged in #167 (`f70174e`) |
| OH1 | `mdshared-pty`: a batch file named with trailing spaces or dots still runs through `cmd.exe` with its quoting and guard (an argument `x&echo ...` ran a second command; the class of Rust's CVE-2024-43402). Unix untouched | fixed; merged in #171 (`488febb`) |
| OH2 | `mdshared-app`: an unsigned undo removes nothing for good outside the library (the owner's option 2): `undo()` keeps it, `undo_with` with the system bin recycles it, a bin that removes for good (`Bin::removes_for_good`) falls back to a removal confined to the library. Signed records and removals inside the library unchanged | fixed; merged in #173 (`d3a46f4`); see [features/i14-signed-run-records.md](features/i14-signed-run-records.md) |
| RU1 | **Rust 1.100.** The updater took a binary run from cargo 1.100's new `target/release/build/<package>/<hash>/out` layout for an installed copy (`cargo_built` now also looks for a cargo `CACHEDIR.TAG` in an ancestor); clippy's new `needless_range_loop` in `sections_tests.rs` | fixed; merged in #168 (`c0eb97d`). CI's toolchain pin is still 1.99.1 |
| FG1 | **The default focus look of text fields is focus G** (the owner's choice): the 1 px accent border plus a 2 px inner glow of the accent at 25% alpha, no bottom bar, solid under high contrast (`controls::field::focus_glow`). It changes every application using `FramedField`, `ComboBox`, `NumberField`, `TokenField`, the date picker's date field, the colour picker's hex field and the paged settings form | done; merged in #169 (`a8d9b29`) |
| FG2 | The single-page settings form (`settings.rs`) and its frozen copy (`settings/frozen.rs`) keep the old bottom underline on a focused text row, because two tests compare the live form with the frozen copy pixel for pixel; it goes when the single-page form is retired. The frozen copies are untouched on purpose (`settings/frozen.rs`; `settings/pages/frozen.rs` also exists): whether the colour picker's frozen copies keep the old bar was not checked here | open |
| IB1 | **InfoBar F** (the owner's choice): the primary action is `ActionKind::Accent`; opt-in `overflow_after(n)` puts the rest behind a "..." button (`OVERFLOW_ID`, `overflowed`, `overflow_menu`); `inline_actions(true)` keeps actions on the title row only for a one-line bar, and other bars put them on a bottom row at the right (**a change for callers that used it on a bar with a message, meta line or slot**). An Info bar's fill and border now follow the accent, reported by mdmail; unchanged for the default accent | done; merged in #170 (`1b6cd82`) |
| IB2 | The InfoBar's overflow menu has not been seen in a window; the specimens of F were chosen by the owner from rendered sheets | open |

## Single-instance review (2026-11-28)

| Ids | What | Status |
|---|---|---|
| S1, S9 | Keep large path selections within matching wire budgets and skip paths that cannot be framed. | Fixed; merged in #85 (`b8c95a4`) |
| S2, S4–S8, S10 | Clarify older-peer reporting, restore the legacy path API, add the private runtime fallback, and fix and test predecessor detection and deferral. | Fixed; merged in #85 (`b8c95a4`) |
| S4 follow-up, M1–M4, M6–M8, M10 | Distinguish lock failure from contention, make Unix runtime candidates independent of the launch environment, and finish selection result and timing rules. | Fixed; merged in #85 (`b8c95a4`) |
| R2-M1–M3 | Do not fall back past a possibly live primary, use the macOS user temp directory, and test the Unix runtime base checks. | Fixed; merged in #85 (`b8c95a4`) |

## Independent review: updater, text fields, plan and task toggles

- U1–U2: AppImage retired copies with hard links and filesystems without `flock` — implemented; [Linux lock and recovery rules](LINUX.md#appimage-self-update).
- U3–U5: bounded single-line paste and task toggles at the decoded-text limit — implemented.
- F1–F2: clipped plan rename hits and click counting in field padding — implemented; not seen by a person.
- Follow-up review (U2/U3/U5): take the AppImage claim only after the download, recover abandoned
  local claims, and preserve a short first clipboard line even when the remaining text is large.
- `Guarded::restore_engine` takes the manifest's bytes, so a caller fetches the manifest before the
  lock is tried: a repair while another copy holds the installation still makes that one request
  (found in mdedit#39's review). Wanted: a form that takes a fetch for the manifest and tries the
  lock first — open.
- `runs`' private `in_library` (`runs/seal.rs`), the test undo uses for an unsigned run's writes,
  is rebuilt by mdedit from `paths::comparable` and `same_path` to mark such runs before Undo is
  pressed (mdedit#42; its review noted the copy can drift). Wanted: export it, additively — open.
- `wipe_string` is `pub(crate)`, so mdedit wipes its typed API key with a copy of it (mdedit's
  `feat/p1-bars`). Wanted: make it public, additively — open.

## mdedit's frosted menus and info bar (2026-12-11)

Found while mdedit took up the menu pieces at `ce0a195` (mdedit#49, its DESIGN section 102 and
D-320 to D-322) and the info bar (mdedit#46).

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
- **The lit row's strokes during the hover fade:** implemented in #389 (`0588e518`).
  `Glass::with_pointer_hover_fill_only()` lets an app use just the fill for pointer hover.
  [Feature note](features/menu-glass-pointer-hover.md).
- **The info bar's action in a narrow window:** `InfoBar` keeps its action on the title row only
  while the title has `MIN_INLINE_TEXT` (160 px) beside it, so under about 440 px mdedit's AI
  bar grows to a second row (80 px). Wanted: an `inline_actions` option that lets the title
  shrink below 160 px (ellipsised) so the bar stays one row.

## The notes library's logs between processes (2026-12-11)

From the review of mdedit #53 (F11). `library::times::record_open` holds a lock of the library
folder from its read of `opened.ini` to its write, so two threads of one process both keep their
opens. Two processes (mdedit and mdview on one library, or two windows that are two processes)
are not held by it: each reads, adds its line and renames the whole over, and the later rename
drops the other's line.

- **One ordered writer of `opened.ini` across processes:** done in #387 (`6f5532b2`), opt-in:
  `times::record_open_coordinated` and the coordinated writers in `library::order` take one
  operating-system lock per library folder (`library::LibraryLock`, the file `.library.lock`)
  and answer `WouldBlock` when it is busy, for the app to try again. `record_open` itself still
  holds only the threads of one process. Writing the opens that wait when an app exits is the
  app's part.

## Filing parts into new notes (2026-12-12)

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

## The system's high contrast on Linux (2026-12-12)

Found in the review of mdedit #49. Open.

- **`platform::system_high_contrast()` blocks up to 500 ms on Linux:** it asks the settings
  portal over D-Bus on a helper thread and waits for it on the caller's thread for up to half a
  second (`system_accent` the same). mdedit now reads it on a thread of its own; a caller on its
  window's thread can hold a frame that long. Wanted: a form that does not block (the last
  answer kept and refreshed in the background), or a watcher of the portal's `SettingChanged`
  that wakes the window loop. The dark setting and the wish for less motion already work that
  way (`LastGood` and `read_and_watch` in `platform.rs`); the contrast and the accent do not.

## Windows file identity for filing note parts

- Refuse hard-linked aliases in `mdshared-app`'s `runs::start_parts` on Windows — implemented, merged in
  #95 (`e7342ff`); [feature notes](features/windows-file-identity.md).
- Follow-up: the final path component is read without following a reparse point and the file-ID
  query has tests of its own (`runs/file_id_windows.rs`) — done. Open: say in the feature notes
  what a check made once cannot catch.

## mdplay's colour picker requests (2026-11-28)

| Id | What | Status |
|---|---|---|
| MP-P1 | **Which stop of the open colour picker has the keyboard**, for an application that blinks the hex caret and maps Space: `colour_picker::PickerFocus`, `Picker::picker_focus`, `settings::Form::picker_focus` | done; merged in #88 (`1fe58d6`) |
| MP-P2 | **An outside press on an untouched confirming picker changes nothing**, even when the row's text is not a colour (it applied the grey fallback) | fixed; merged in #88 (`1fe58d6`) |

## mdplay menu marks (2026-11-28)

- Menu radio marks in the check column (`menu` and `submenu`): implemented, merged in #94
  (`f56b237`). See [the radio mark feature](features/menu-radio-marks.md).

## Caustica parity (maybe, owner 2026-11-29)

Caustica is a path tracer in Rust whose UI is egui 0.37, drawn over a D3D12/Vulkan swapchain the
renderer owns. It has about 20k lines of egui UI: six tabs of settings, an outliner, a timeline,
floating windows (Statistics, Graph, Console, Assets), material thumbnails, and a gizmo and
overlays drawn over the 3D viewport. The owner asked what this toolkit would need to match egui,
or do better, for an app like it. **Every row is a maybe:** nothing is committed or ordered, and
the owner has not decided to switch. Linux parity is needed for all of it (Caustica ships Windows
and Linux builds), with no new system dependencies beyond what winit already needs.

A throwaway spike drew Caustica's Render tab with this toolkit at `8f0c57a`, without `host`, and
measured full repaints:

| Scale | Panel size (px) | Mean | p95 | Upload |
|---|---|---|---|---|
| 1.0 | 340×1152 | 0.38 ms | 0.46 ms | 1.6 MB |
| 1.5 | 510×1728 | 0.83 ms | 1.28 ms | 3.5 MB |
| 2.0 | 680×2304 | 1.41 ms | 1.68 ms | 6.3 MB |

The first frame took 16–18 ms, cold. A cleared 2560×1440 layer plus the panel took 2.1–2.6 ms
(mean) and 14.8 MB per frame. The look was judged good; the gaps are below.

**A. Embedding.** Without these the toolkit cannot be used in Caustica at all.

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| CA1 | **Draw into a caller-owned surface without `host`.** The app supplies events, a size and a scale, and gets back a premultiplied, sRGB-encoded RGBA bitmap, transparent where nothing was drawn, ready to upload as a texture and blend over a 3D image. Today's `Bitmap` is opaque BGRA | L | high | `gfx`, `Painter`, D3 (a fade that keeps frost's alpha mark) | maybe |
| CA2 | **Damage rectangles out.** Each frame returns the changed regions, or none, so the app uploads only those; an idle frame costs nothing. Target: a slider drag redraws and uploads well under 0.2 ms at 1.5 scale | M | medium | K1's damage regions, CA1 | maybe |
| CA3 | **Separately cached layers,** one per panel, popup or overlay, each repainting on its own and composited by the app in z-order | M | medium | CA1, CA2 | maybe |
| CA4 | **An input adapter without `host`:** winit 0.30 events turned into the toolkit's events, reporting "wants pointer" and "wants keyboard" per event as egui does (so unused input reaches the 3D viewport), with the cursor shape, IME rectangle and clipboard requests handed back to the app | M | medium | `host`'s event reduction, `cursor`, K10's IME, `platform` clipboard | maybe |
| CA5 | **Per-frame scale changes** (per-monitor DPI) with the caches staying valid | S | medium | CA1, glyph and layout caches | maybe |

**B. Widgets egui has that Caustica uses.**

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| CA6 | **A number field like egui's DragValue:** drag to scrub, click to type, range clamping, logarithmic scale, decimals, a unit suffix, Shift and Ctrl for fine and coarse steps; and a slider paired with an editable value box | M | low | `textfield`, `slider`, `controls` | maybe |
| CA7 | **Floating windows inside one native window:** movable, resizable, collapsible, a title bar with close, z-order and bring to front, clamped to the area, size and position saved. Docking would beat egui but is not required | L | medium | `focus` scopes, `splitter`, CA3 | maybe |
| CA8 | **A multi-line text area** for the console, an AI chat panel and the script field | — | — | K9 `textarea` (#111) | covered by K9 |
| CA9 | **A plot:** line series with axes, a hover readout, zoom and pan (egui_plot's job), for frame-time graphs and histograms | M | low | `viewport`, `Painter` paths | maybe |
| CA10 | **The colour picker with HDR linear values:** intensity above 1, a Kelvin row, hex and RGB fields | M | low | `colour_picker` | maybe |
| CA11 | **Images the app updates every frame** without preparing them again (material-ball thumbnails, a video preview): `Picture` with a cheap pixel update | S | low | K14 pictures | done: `live_picture` (#341, `aa1a9a85`, [features/ca11-live-picture.md](features/ca11-live-picture.md)); `Picture` itself is unchanged. Left over: the host still copies each presented rectangle twice more (its bitmap to the window buffer, then the system), which is the larger part of a frame; see the notes |
| CA12 | **Context menus on any region, submenus, and tooltips that hold widgets,** not only text | S | low | `menu`, `submenu` (L1), `tooltip`, `flyout` | maybe (menus and submenus exist) |
| CA13 | **A tree with drag reordering and reparenting** for the outliner, with Ctrl and Shift multi-select | M | low | `outline` (#104), `dnd` (K8), `select` | maybe |
| CA14 | **Modal dialogs over the app area,** with focus trapped inside them | S | low | `overlay`, `focus` scopes | maybe (scopes exist) |

**C. Porting cost.** The biggest factor in whether a switch happens.

| Id | What | Size | Risk | Builds on | Status |
|---|---|---|---|---|---|
| CA15 | **A thin immediate-mode layer over the retained models**, such as `ui.slider("Bounces", &mut v, 1..=32)`, `ui.checkbox`, `ui.combo`, `ui.collapsing`, with automatic ids and row/column auto-layout; the layer keeps widget state under the hood. With it, porting 20k lines of egui is mostly mechanical; without it, it is a rewrite | L | high | `layout` (K5), every widget model | maybe |
| CA16 | **A widget gallery example and a contact sheet** covering every item above, as `controls_specimen` does now | S | low | everything above | maybe |

**D. Where it could beat egui** (worth keeping in mind, not required):

- The text is already crisper than egui's greyscale text; on Windows TS6 renders glyphs with
  DirectWrite.
- Motion and accessibility (AccessKit) are already better.
- The Fluent palette and tokens.
- If CA1–CA3 are done well, the idle cost of a damage-tracked UI is lower than egui's
  re-tessellation every frame.

## Sözlük on macOS (2026-11-29)

| Id | What | Status |
|---|---|---|
| MU1 | **Safe self-update of an unnotarised macOS bundle:** size and hash checked before anything is written, an install lock, quarantine, `codesign` and identifier checks, a one-step swap, and a refusal an application can word for a translocated or read-only copy. See [the feature](features/mu1-macos-update-safety.md) | done in #120 (`cbd6dae9`); run on CI's macos-15 runner only, on no real Mac; Intel not run |
| MU2 | **See MU1 on a real Mac:** an app dragged from its `.dmg` to Applications, quarantined by a browser download and allowed in System Settings, updates and restarts; opened inside the `.dmg` and from Downloads it says to move it. Also: what macOS 13 and later does about "App Management" when one build of an ad-hoc signed app replaces another in `/Applications` | open |
