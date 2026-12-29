# Porting an application to the toolkit

For a person or an agent bringing an application onto `markdown-shared-rs`: a new window, an
application that has its own drawing code today, or one moving from another toolkit. It says
what to decide first, how to depend on the crates, the shape every application here has, the
rules each one keeps, what the toolkit already offers and when to use which piece, the order of
work for a port, how to test, the mistakes the applications before you made, and how to stay
current once you have shipped.

It is the guide. The other pages are the reference, read in this order as you need them:

| Page | Read it for |
|---|---|
| [CATALOGUE.md](CATALOGUE.md), its ["I want to ..."](CATALOGUE.md#i-want-to-) index first | Every public module, by need. Before writing any piece of a window. |
| [CHANGES.md](CHANGES.md) | What changed for applications, commit by commit: new opt-ins, deprecations, changes in behaviour. Every time your pin moves. |
| [ANIMATION.md](ANIMATION.md) | How motion is asked for while drawing, and the window loop's part in it. |
| [LINUX.md](LINUX.md) | What runs off Windows, what was only compiled, the window shadow and its patched crates. |
| [features/](features/) through [FEATURES.md](FEATURES.md) | The notes of one feature: its design, its API, what was run. |
| [ROADMAP.md](ROADMAP.md) | What is still open here, and which pieces an application plans itself. Finished rows are in [ROADMAP-DONE.md](ROADMAP-DONE.md). |
| [../AGENTS.md](../AGENTS.md) | The rules for changing the toolkit itself, when your port needs a change here. |

## In ten minutes

1. Add the crates at one commit of `main` (all of them at the same `rev`, see
   [Depend on it](#2-depend-on-it)):

   ```toml
   [dependencies]
   mdshared-ui = { git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<full sha>", features = ["host"] }
   mdshared-app = { git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<full sha>" }
   mdshared-text = { git = "https://github.com/Kaan88/markdown-shared-rs", rev = "<full sha>" }

   [features]
   default = ["a11y"]
   a11y = ["mdshared-ui/a11y"]
   ```

   The `[features]` table is the application's own. Cargo features belong to each package: the
   skeleton's `#[cfg(feature = "a11y")]` asks whether *your* package has `a11y` on, not
   whether `mdshared-ui` has, so your package declares an `a11y` that turns the toolkit's on,
   and turns it on by default. Listing `a11y` only in `mdshared-ui`'s `features = [...]` builds
   the toolkit's tree but compiles the skeleton's accessibility out. The skeleton reaches
   AccessKit through the toolkit's re-export (`use mdshared_ui::a11y::{self, accesskit}`), so you
   add no `accesskit` dependency. An application that always ships accessibility may instead put
   `"a11y"` in `mdshared-ui`'s `features` and delete the skeleton's `#[cfg(feature = "a11y")]`
   lines; then it needs no `[features]` table for it.

2. Copy [`crates/mdshared-ui/examples/app_skeleton.rs`](../crates/mdshared-ui/examples/app_skeleton.rs)
   into `src/main.rs`. It is the smallest whole application on the window host: a title row
   with caption buttons (left to the system on macOS, `chrome::NATIVE_FRAME`), a push button
   that works from the pointer, the keyboard (Tab, Enter, Space, a focus ring) and a reader, a
   worker thread, a named timer, accessibility. CI compiles it, so it matches the API of the
   commit you pinned. Run it in this repository with
   `cargo run -p mdshared-ui --features host,a11y --example app_skeleton`.
3. Turn on the features your application needs from [the table](#features), at least
   `host-shadow` if it ships on Linux (forwarded like `a11y` above, or named in
   `mdshared-ui`'s `features` when no `cfg` of yours asks for it).
4. For each thing the window must do, find its line in the
   ["I want to ..."](CATALOGUE.md#i-want-to-) index before writing it.
5. Copy [the block for your AGENTS.md](#a-block-for-your-applications-agentsmd) into your
   repository, so the next agent that works on it keeps these rules too.

## 1. Decide: the host, or a loop of your own

The toolkit draws everything itself into a bitmap of BGRA bytes and has no window loop, except
one opt-in host, `mdshared_ui::host` (feature `host`). Choose before writing
anything else; changing later means rewriting the loop.

| Take the host (`host::run`) when | Write your own winit loop when |
|---|---|
| The application is one window (dialogs, menus, popups and sheets are drawn inside it), or several top-level ones ([w1b-several-windows](features/w1b-several-windows.md)). | It has tabs torn into windows ([ROADMAP](ROADMAP.md) W1b), or several windows beside GTK. |
| You want the toolkit to own the loop, the present, the damage, the timers, the first frame, the resize band, the input reduction, the shadow and the accessibility adapter. | It already has a tuned loop that works (mdview, mdedit and mdmix's panel have theirs). |
| | The toolkit's drawing runs inside another program (mdplay's `ui-rs`, a static library for a foobar2000 shim). |

Every application started since the host exists uses it: Purge, Sözlük, mdmail, Claude Switch
and Claude Workers (and the utilities' form host on their Linux branch). Without the host you write what it does: the winit
`ApplicationHandler`, the softbuffer surface and its present with damage, the timers folded
into one `ControlFlow::WaitUntil` ([ANIMATION.md, "The window loop"](ANIMATION.md#the-window-loop)),
the first frame drawn before the window shows, each widget's `cancel` on `Focus(false)`, and on
Linux the shadow's steps yourself ([LINUX.md, "The app-side checklist"](LINUX.md#the-app-side-checklist)).
[CATALOGUE.md, "What an application still writes itself"](CATALOGUE.md#what-an-application-still-writes-itself)
shows such a frame.

An application that needs GTK3 on its UI thread on Linux (an embedded WebKitGTK view) runs
`host::run_gtk` (feature `host-gtk`) instead of `host::run`: X11 and XWayland only. mdmail
starts `run_gtk` when an X11 display is there and falls back to `host::run` on Wayland
without its native children.

## 2. Depend on it

### The dependency lines

- **One commit for every crate.** Name every `mdshared-*` crate at the same full commit SHA.
  The crates depend on each other by path inside one checkout; two commits give two copies of
  a crate, and a type from one (`mdshared_app::backdrop::Backdrop`, `mdshared_text::Bitmap`) is
  not the type the other expects.
- **A `rev`, not a branch.** Nothing here reaches your application until you move the pin, on
  purpose ([Staying current](#10-staying-current)). Pin a commit of `main`.
- **Commit `Cargo.lock`**, and build with `--locked` in CI. After moving the pin, run
  `cargo update -p mdshared-ui -p mdshared-app -p mdshared-text` (and each other `mdshared-*`
  you name) so the lock follows, then check that the lock's diff names only those crates and
  what they brought.
- **The toolchain.** The workspace is edition 2024 and CI builds with Rust 1.99.1; use that or
  later.
- **Working on both sides at once.** Point the application at a checkout on disk while you
  change the toolkit, and remove it before you merge:

  ```toml
  [patch."https://github.com/Kaan88/markdown-shared-rs"]
  mdshared-ui = { path = "../markdown-shared-rs/crates/mdshared-ui" }
  mdshared-app = { path = "../markdown-shared-rs/crates/mdshared-app" }
  mdshared-text = { path = "../markdown-shared-rs/crates/mdshared-text" }
  ```

### The crates

| Crate | Take it for | Its own dependencies |
|---|---|---|
| `mdshared-ui` | The painter, palettes and tokens, icons, every widget and model, animation, keys, the platform glue, the window host | `mdshared-app`, `mdshared-text`, winit |
| `mdshared-text` | `Bitmap`, the text engine, fonts, images | parley, swash, png |
| `mdshared-app` | Plumbing with no window: settings file, paths and files, recents, single instance, watching, workers, fuzzy match, formatting, updates, crash reports | notify, sha2, hmac |
| `mdshared-fetch` | Downloads with strict limits (WinHTTP, the system libcurl elsewhere) | none of ours |
| `mdshared-highlight` | Syntax highlighting, whole blocks and line by line | syntect |
| `mdshared-term`, `mdshared-pty` | A terminal emulator's model; a pseudo-terminal | none of ours |
| `mdshared-md-*` | Markdown pages: parse, lay out, draw, the separate rasterizer and the preview protocol | see [CATALOGUE.md, "Markdown pages"](CATALOGUE.md#markdown-pages) |

### Features

Every feature in the table is off by default except `mdshared-app`'s `full`, which is on (and
which `mdshared-ui` turns on for itself, so only an application without `mdshared-ui` can drop
it, with `default-features = false`). Turning a feature off removes
its code and its dependencies from your binary. Turn on what the application uses and nothing
else. A feature your own code tests with `#[cfg(feature = "...")]` must be one your package
declares and forwards (`a11y = ["mdshared-ui/a11y"]`, as in [In ten minutes](#in-ten-minutes));
the toolkit's features are invisible to your `cfg`s.

| Feature (crate) | Turn it on when | What it brings | Platforms |
|---|---|---|---|
| `host` (`mdshared-ui`) | The application's windows, one or several, are on the toolkit's loop. | `host::run`, `App`, `Cx`, `Event`, `Config`; softbuffer | all |
| `a11y` (`mdshared-ui`) | Always, for a shipped application. | `a11y::*` (an AccessKit tree from the widgets' models) and, with `host`, `App::accessibility` served to UI Automation | the tree everywhere; the adapter on Windows only |
| `host-shadow` (`mdshared-ui`) | The application ships on Linux. | The host gives its window the drop shadow (KWin's protocol on KDE Wayland, square corners) | Linux; nothing changes elsewhere |
| `client-margin` (`mdshared-ui`) | With `host-shadow`, for the shadow and rounded corners on every Wayland desktop (and X11 when forced, or for a `host-gtk` window with X11 children on a compositing window manager such as KWin on XWayland). Needs the two patches below. | The client-drawn margin; `x11rb` | Linux |
| `host-gtk` (`mdshared-ui`) | GTK3 must run on the host's thread (a WebKitGTK child, or a WebKitGTK view drawn off screen into a layer). | `host::run_gtk`, X11 children (`Cx::create_x11_child_container`); `host::run_gtk_native` (GTK's loop on whatever window system each toolkit picks, native Wayland included; no X11 children) | Linux; `run_gtk` X11 and XWayland |
| `layers` (`mdshared-ui`) | A window shows content the painter cannot draw (a WebView2 in composition mode, a swap chain, a `WKWebView`; on Linux a WebKitGTK view drawn off screen) under the toolkit's own menus and dialogs. | `host::layers`: `Config::layers(true)`, `Cx::{create_layer, place_layer, layer_target, remove_layer, layer_at, layer_open_at, layer_capabilities}`, `Event::LayersRebuilt`, and on macOS `Event::LayerPress` (a press the content took: close popups on it as on a press outside them); turns `host` on; on Windows DirectComposition and Direct3D 11 through the `windows` crate, loaded only when a window's devices are first made (its first layer); on macOS AppKit views and Core Animation layers (`objc2-quartz-core`, `objc2-core-graphics`, already in the lock); on Linux no system library (the content is handed over as pixels, `LayerPixels`) | Windows, macOS and Linux |
| `notify` (`mdshared-ui`) | The application sends system notifications. | `notify::Notifier` (toasts under an AppUserModelID on Windows, the notification server on Linux) | Windows, Linux |
| `media-session` (`mdshared-ui`) | It plays media and should answer media keys and show what is playing. | `media_session::MediaSession` (SMTC, MPRIS) | Windows, Linux |
| `recycle` (`mdshared-ui`) | It deletes the user's files. | `platform::recycle` and friends (the Recycle Bin, the Trash) | all |
| `term` (`mdshared-ui`) | It draws a terminal. | `termview` over `mdshared-term` | all |
| `full` (`mdshared-app`, default) | Leave it on unless you only parse notes and wiki-links. | everything of `mdshared-app` | all |
| `exchange-required` (`mdshared-app`) | A macOS application must update by the one-step bundle exchange only. | | macOS |
| `server` (`mdshared-md-preview`) | The application draws Markdown preview pages itself. | the drawing loop of the preview | all |
| `test-hooks` (`mdshared-md-engine`) | Never in a build that ships: the engine's own tests and the renderer's ignored deadline test. | `MDV_ENGINE_STALL` makes every engine job hang | all |

Without a feature its model types are often still there, so code that names them compiles
everywhere; `Notifier::new` and `MediaSession::new` then answer `Unsupported`.

### Linux: the shadow's patched crates

`client-margin` needs a winit that can give the Wayland window a content margin and a
softbuffer that presents with alpha. Put these in the workspace's root `Cargo.toml` (a
`[patch]` in a member is ignored), at the revisions [LINUX.md](LINUX.md#enabling-it-in-an-app)
names:

```toml
[patch.crates-io]
winit = { git = "https://github.com/Kaan88/winit", rev = "89ace86e65387b44cec55730e5691e894b451722" }
softbuffer = { git = "https://github.com/Kaan88/softbuffer", rev = "dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9" }
```

The patches apply on every system, so your Windows and macOS builds use the forks too (they
change nothing there). Without the patches and `client-margin`, `host-shadow` still gives KDE
KWin's shadow with square corners, and other desktops none. A build with `client-margin` and
without the patches does not compile, rather than run without a shadow.

### Linux: system packages to build

What CI installs on Ubuntu: `cmake pkg-config libfontconfig1-dev libfreetype6-dev libx11-dev
libxcb1-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev
libxkbcommon-x11-dev libx11-xcb-dev`, and `libgtk-3-dev` for `host-gtk`
(`libwebkit2gtk-4.1-dev` for a WebKitGTK child). At run time the system's libcurl, the
settings portal and the session bus are used when they are there; each call fails soft and has
a time limit without them.

## 3. The shape of an application

### Model, drawing, events

These hold for every module and every application ([../AGENTS.md](../AGENTS.md#shape-of-the-code)):

- **A model and its drawing are apart.** A widget is a model (plain state, pure functions of
  rectangles and numbers, testable without a painter) and `draw_*` functions that take a
  `&mut Painter`, a `&Palette` and the model and change nothing.
- **No callbacks, no retained tree.** Your application owns the events. It hands a press, a
  key or a wheel turn to the model (`press`, `drag`, `release`, `key`, or one `event` call for
  the newer widgets), which answers what happened (a `bool`, an `Outcome`, a hit), and your
  application acts on the answer.
- **Nothing remembers the layout.** You give a model its rectangle on every call, so a resize
  needs no telling. Lay out in one function that both `draw` and `event` call, or keep the
  rectangles `draw` computed for the next event.
- **Logical pixels everywhere.** The painter multiplies by the scale. A scale change is an
  event, not a rewrite.
- **No clock inside a model.** Time comes in as an argument (`cx.now()`), so your own models
  test on a clock moved by hand too.

### What the host asks of you: `App`

| Method | Called | Do here |
|---|---|---|
| `start` | Once, the window made but hidden | Start workers with `cx.proxy()`, ask for a backdrop, set first timers, read the scale. |
| `event` | For every `Event` | Change the models; ask for a redraw of what changed (`cx.request_redraw(rect)`). |
| `draw` | For each frame (each damage rectangle with `damage_regions`) | Paint every pixel of `damage` from the models; change nothing. |
| `message` | A worker sent one through the `Proxy` | Take the worker's result; ask for a redraw. |
| `timer_fired` | A named timer (`cx.timer_at`) came due | Act; set it again if it repeats. |
| `presented` | After each present | Start a wait that must begin once a change is on screen (`cx.next_frame()`). |
| `damage_regions` | Once, before `start` | Answer true to get one `draw` per rectangle instead of one for their union. |
| `accessibility` | When an assistive technology is listening (feature `a11y`) | Add every node, every time; answer the focused one. |
| `raw` | Every winit event, before the host reduces it | Only for what the host does not reduce: touch, pen, key releases. |
| `window_closed` | A window has closed | Drop what you kept for its key; stop its worker. |
| `last_window_closed` | No window is open any more, also when the system destroyed the only one | Nothing: the application ends. Write it to do nothing if it goes on in the tray. |

`Cx`, given with every call, is how you ask the host for things: redraws
(`request_redraw`, `request_redraw_all`, `animating`), time (`now`, `wake_at`, `timer_at`,
`cancel_timer`), the window (`drag_window`, `title_double_click`, `toggle_maximize`,
`minimize`, `restore`, `hide_window`, `show_window`, `exit`, `set_title`,
`set_maximize_button`, `set_no_resize`, `set_cursor`), the input method (`set_ime_focus`),
the look (`set_dark`, `set_backdrop`, `frost`), state (`size`, `scale`, `focused`,
`maximized`, `high_contrast`, `mods`, `hidden`, `background`), the animator (`anim`), the
window's fonts (`gfx`), native children (`register_child`, `place_child`, ...), and
accessibility (`accessibility_changed`). Each is documented where it is defined, in
`crates/mdshared-ui/src/host/cx.rs`.

### Frames

- **Paint every pixel of the damage.** The bitmap still holds the last frame there; a
  rectangle you leave unpainted shows old pixels. The simplest correct `draw` paints the whole
  window every time and lets the clip cut it to the damage.
- **Ask for every animated value on every frame, whatever the damage**, or name it with
  `Animator::keep`. A frame that drew only a caret still ends the animator's frame, and a value
  not asked for starts afresh next time: a fade restarts, a blink stops.
- **Ask for redraws of rectangles, not of the window**, once the application works: the host
  presents only what changed, and an idle window does no work. `request_redraw_all` is for a
  change of theme, of palette or of layout.
- The host repaints everything itself after a resize, a change of scale, a change of backdrop,
  and when the window comes back from being covered, minimized or hidden.

### Time and threads

- `cx.wake_at(instant)` is one anonymous wake (`Event::Wake`); `cx.timer_at(name, instant)` is
  a named timer you can move or cancel (`App::timer_fired`). Use names for anything with its
  own life (an autosave, a toast's end, a field's caret: `FieldInput::timer_name`).
- **A timer belongs to a window, not to the application:** the one the call that set it came
  with (`cx.window_key()`), and it goes when that window closes. With several windows, set it in
  the window it is for: `cx.with_window(key, |cx| cx.timer_at(..))`. In `App::message` the window
  is the oldest open one, whichever that is then. For a time that must outlive every window (a
  daily check, an end after N seconds) a thread of your own sleeps and sends a message
  (`examples/windows.rs`, `--seconds`).
- A worker reaches the loop only through `Proxy::send`, which answers false once the application
  has ended (stop then), or `Proxy::send_to` for one window (dropped by the host once that window has
  closed; it still answers true, so stop its worker in `App::window_closed`). For one background task with cancel and progress use
  `mdshared_app::job`; for many small ones (thumbnails, sizes) `mdshared_app::pool`, which drops
  stale work by generation.
- Never block the loop's thread: file dialogs (`platform::pick_*_async`), portal reads and
  downloads all have forms that answer later.

## 4. The rules every application keeps

Each of these was a bug in an application before it became a rule. Check them before you call
a port done.

1. **End every `match` on `Event` with `_ => {}`.** The enum is `non_exhaustive`: a variant
   added later, or one a feature brings, breaks nothing that has the arm.
2. **Give up a lost press, in one function.** On `Event::PressLost { button }` (the window
   lost the keyboard with a button held; Alt+Tab or a dialog in the middle of a drag) no
   release is coming. Write one function that lets go of everything and call it when
   `press::is_lost(&event)` is true: `PressLost`, `Focus(false)` (without the host only that
   one comes) and `Scale`. In it, `press::let_go_all(&mut [&mut self.a, &mut self.b, ..])`
   takes every press-holding widget (each is a `press::LetGo`) and answers whether to redraw;
   keep the press of buttons you hit-test yourself in a `press::Armed<Target>` and put it in
   the same list. Call by hand, beside the list, the ones whose answer you must act on:
   `settings::Form::cancel` (apply and save on `Changed`) and the `release` of a slider, a
   knob, a splitter and a table header (the moment to seek or save). A field, framed field,
   text area or rich view you route with `on_event` lets go by itself on all three events:
   give it every event. The routers of the drop-down, the menu button, the combo box, the
   search box and the popover let go on `PressLost` and `Focus(false)` but not on `Scale`:
   give them every event and also put them in the list, so a change of scale lets them go.
   When you add a widget, add it to the list; its `cancel` doc says so.
3. **Wire a text field whole.** Use `textfield::FieldInput` (one `event` call, its timer, its
   edit menu drawn last) or a widget built on it (`controls::field::FramedField::on_event`,
   `rename`, `combo`, `tokenfield`), not the old click-only `TextField::press`/`drag`, which
   are deprecated. A field so wired gets mouse selection, double and triple clicks, edge
   scrolling, the edit menu, the Menu key and Shift+F10, undo when asked, and the input method.
4. **Open context menus from the keyboard too:** `Event::MenuKey` and Shift+F10 (many
   keyboards and every Mac lack the Menu key).
5. **Give an open popup the pointer first.** While a menu, drop-down, flyout or colour popup is
   open, pass it pointer events before the page, and when it says `over`, do not pass them on
   (`popup`). A press that dismissed something should not count as the first half of a double
   click: `cx.forget_click()`.
6. **Opt in to the input method** where text is typed: `cx.set_ime_focus(Some(caret))` while a
   text surface has the keyboard, `None` when none has. `FieldInput` does it for its field.
7. **Follow the system, from the start.** `Event::Theme`, `Event::Contrast` and `Event::Scale`
   come only on a change, never at start: read the theme (`platform::system_is_dark()`), the
   contrast (`cx.high_contrast()`) and the scale (`cx.scale()`) yourself when you make the
   first palette. `Event::Theme { dark }` comes only where winit reports a change (Windows and
   macOS); on Linux, X11 and Wayland alike, it never comes: the setting is the portal's, which
   winit does not watch, so also give
   `platform::watch_system_dark` a wake that sends your application a message, and read
   `system_is_dark()` again when it comes (`app_skeleton` does both). `Event::Contrast`
   (Windows) makes the tokens again (`tokens`); off Windows read
   `platform::system_high_contrast()` off the loop's thread. Pass the new darkness to
   `cx.set_dark` for the Windows title bar. Reduced motion is the host's: it passes
   `platform::motion_reduced()` to the animator and follows changes.
8. **Accessibility from the first window** (feature `a11y`): build the whole tree in
   `App::accessibility` from the same models that draw (`a11y::button`, `a11y::text_input`,
   ...), with ids from author names (`a11y::id`), and call `cx.accessibility_changed()` when
   something changes that no redraw shows. Only Windows has an adapter today, but the tree is
   built and tested everywhere.
9. **Close on `CloseRequested`** with `cx.exit()`, or hide to a tray with `cx.hide_window()`
   (a no-op on Wayland, where the window keeps drawing; plan for it). With several windows answer
   it with `cx.close_window(cx.window_key())`. A dialog that asks "keep running in the tray?" may
   hide its owner and close itself in one call: the owner stays hidden. While the owner is hidden,
   or minimized on Windows, a new dialog over it is not seen either: bring it forward
   (`cx.bring_forward(key)` shows both) or open it without an owner.
10. **Let test runs stay in the background:** `Config::background_from_env()` reads
    `MDSHARED_BACKGROUND=1`, so automated runs never take the user's keyboard or come in front.
11. **Keep the window's place between runs with `window_state::Saver`:** the settings key and
    file are yours, the rest is three calls. In `App::start`, `cx.restore_place(&saved)` and
    `Saver::new().with_saved(&saved)`; on `Event::Moved` and `Event::Resize` (a maximize comes
    as one), `cx.timer_at("place", saver.changed(cx.now()))`; in `App::timer_fired` for that
    name, write what `saver.capture(cx.now(), cx.window())` gives, if anything; on
    `CloseRequested`, the same with `saver.capture_now(cx.window())`. Do not read
    `WindowEvent::Moved` in `App::raw` for this any more. On Wayland `Moved` never comes and a
    client is not told where its window is, so a capture gives nothing there: the saver keeps
    the value saved last, and the compositor places the window.
12. **On Linux, turn on `host-shadow`** (and `client-margin` with the patches for rounded
    corners). A window without it has no shadow on any Linux desktop.
13. **Do not copy the toolkit's code into the application.** If a widget almost fits, change it
    in the toolkit, additively ([When the toolkit lacks something](#11-when-the-toolkit-lacks-something)).
14. **Give a long menu's scrollbar the mouse.** A `Menu` or a `Cascade` you drive yourself chooses
    the row under its scrollbar until you give it the bar's events: `bar_press` before the click
    (when it is `over`, do not click), `pointer_with_bar` in place of `pointer`, `bar_release` on
    **every** left release, also of a press on a row, `bar_leave` on `Event::PointerLeave`, and
    `let_go` with the rest of rule 2. Wake at a menu's `bar_deadline` and call `bar_tick`; a
    cascade's `deadline` and `tick` include it. A `Dropdown`, a `ComboBox`, the settings
    forms and a hosted `FolderPickerInput` take those events themselves. Give them **every** move
    and left release, also right after their list closed: the release of a press on its bar is
    still theirs (a folder picker's goes to `take_dismiss_release`). For a held track's repeat pass
    `App::timer_fired` to `Dropdown::on_timer` and `ComboBox::on_timer` (without the host, wake at
    `bar_deadline` and call `bar_tick`), wake at a form's `text_scroll_deadline` for its
    `tick_text_scroll`, and tell a form that the pointer left the window (`pointer_leave`), or
    the bar stays wide. Call their `cancel` on lost focus (rule 2), or the thumb is still held after
    Alt+Tab. While the pointer is on the bar it is drawn wide and no row is lit, so Enter closes a
    drop-down unchanged. In a menu without a filter field that you drive yourself, do not choose
    `Menu::chosen` on Enter while its row is scrolled out of view (`row_rect` against `rect`).

## 5. What the toolkit offers, and when to use it

A map by area. Each line says when to reach for the piece and, where two pieces are close,
which to take. The [catalogue](CATALOGUE.md) has every module and the ["I want to ..."](CATALOGUE.md#i-want-to-)
index has the call to start from.

### The window and its chrome

| Need | Use | Notes |
|---|---|---|
| The title row, caption buttons, tabs in the title | `chrome` | `win_button_rect`, `draw_win_button(_animated)`, `draw_tab`; leave `chrome::DRAG_MIN` of the row empty so it can still be dragged. On macOS (`chrome::NATIVE_FRAME`) the traffic lights are the system's; start tabs at `TABS_LEFT`. |
| Resizing an undecorated window, title double click | `window` (and the host, which does the band itself) | `window::EDGE` is the band's width. |
| Windows 11 snap layouts | `cx.set_maximize_button(rect)` (host), `snap` without it | |
| Resize a Windows window via `SetWindowPos` with dimensions that already include the outer sizing frame | `snap::with_framed_resize` | Wrap the synchronous call on the window's event-loop thread. |
| Rounded corners, the drop shadow | `corners`, `shadow`; with the host `Config::corners` and the `host-shadow` feature | Windows uses DWM; Linux routes in [LINUX.md](LINUX.md). |
| A backdrop (Mica, Acrylic) behind the chrome | With the host: `cx.set_backdrop`, `cx.frost(painter, rect)`, Windows only, refused under high contrast and when the system shows none. With your own loop: `frost` (Windows), `blur` (KWin's blur on KDE Wayland) | The host has no backdrop off Windows yet (ROADMAP W1b). |
| The window's place kept between runs | `window_state::Saver`, `Cx::restore_place` (rule 11) | |
| Two windows side by side | `place` | |
| Memory given back while minimized | `Config::release_when_hidden(true)` | Off by default. |
| A window that never takes focus (tests) | `Config::background`, `background_from_env` | |

### Drawing and look

| Need | Use | Notes |
|---|---|---|
| Boxes, frames, text, icons, clip, opacity | `gfx::Painter` | Everything else draws through it. |
| Colours | `theme` (`LIGHT`, `DARK`) for the chrome; `tokens` for an accent made legible and high-contrast palettes; `appearance` for the look as a user setting | Start with `theme`; take `tokens` when the user picks an accent or high contrast matters. |
| Icons | `glyph` (`Painter::icon`) | SVG path data; add one there rather than drawing it in the application. |
| Pictures | `mdshared_text::image` to decode under limits, `picture` to keep one at its drawn size, `thumbs` for many, `live_picture` for pixels that are new every frame (a 3D view read back, a video) | A `Picture` prepares its source once; a `LivePicture` prepares nothing and copies once. |
| Rich or styled text | `richtext` (your own parley layout), `richtext::block` (a styled block for an editor) | Interface text is `Painter::text`. |
| Every shadow lighter, or none | `gfx` shadow scale (K-shadow) | |
| Motion | `anim::Animator` and the `_animated` drawing functions | [ANIMATION.md](ANIMATION.md); the host owns the window's one animator (`cx.anim()`). |

### Input and focus

| Need | Use | Notes |
|---|---|---|
| Which widget has the keyboard, Tab order, focus rings, scopes for dialogs | `focus` | Declare the order each frame. |
| Shortcuts | `keys` (parse and match), `commands` (a command table with the user's own keys) | |
| Double and triple clicks | the host's `Event::Press { clicks }`; `clicks` without the host | |
| The pointer's shape | `cursor`, `cx.set_cursor` | |
| Drag and drop inside the window | `dnd` | Files from the system: `Event::FileDropped`, or `Config::file_drop_points` for a drop with its point. |
| F6 between panes | see the index ("Let F6 move between a window's panes") | |

### Controls

| Need | Use | Instead of |
|---|---|---|
| Buttons (four kinds, icon, menu, split) | `controls::button` | |
| A framed text field (search box, path) | `controls::field::FramedField` with `on_event` | a bare `TextField` |
| A single-line field's whole input | `textfield::FieldInput` | `TextField::press`/`drag` (deprecated) |
| Multi-line plain text with undo and find | `textarea` | |
| Read-only text that can be selected and copied | `seltext`, `seltext::rich` for a transcript | |
| Check boxes, radio groups, chips | `controls::{checkbox, radio, chip}`, `check` | |
| A toggle switch | `toggle` | |
| A drop-down list | `dropdown` | a menu opened by hand |
| An editable combo box | `combo` | |
| A number with step buttons | `controls::number` | |
| A slider, seek bar, progress, spinner | `slider`, `seek` | |
| A knob or a fader | `knob` | |
| A date and a time | `datepicker` | |
| A colour | `colour_picker` | |
| Segmented switch, selector bar | `segments` | |
| Navigation rail | `rail` | |
| Expander | `expander` | |
| Link-styled text button | `link` | |
| Steps of a process | `stepper` | |
| Address chips | `tokenfield` | |
| Rename in place | `rename` | |
| Dashboard tiles, badges, avatars | `controls::display` | |
| A stacked bar | `controls::stackbar` | |

### Lists, tables, trees

| Need | Use | Notes |
|---|---|---|
| Rows of one height | `rows` (and `select` for the selection, type-ahead) | Visible range, hit, keys, reveal, rubber band. |
| Rows of different heights in groups with sticky headings | `sections` | Mail, messages. |
| A bottom-anchored growing list (chat, log) | `feed` | |
| An icon or thumbnail grid | `grid` | |
| A table's columns (widths, sort, header) | `table` | Rows drawn with the row helpers. |
| Columns the user hides, shows and reorders | `table`: `with_pinned`, `column_menu` and `apply_choice`, `press_movable`/`drag_to`/`release_at`, `draw_header_move` | Draw the cells of `table.shown()`; a column keeps its index. [features/l4-table-column-chooser.md](features/l4-table-column-chooser.md) |
| Labels and values | `propgrid` | |
| A folder tree | `tree`; any other tree `outline` | |
| A file list read on a worker | `mdshared_app::dirlist`, `dirwatch` | |
| Weighted tiles | `treemap` | |
| Dated points on a line | `timeline` | |
| Pinned tabs, stale tabs | `pins`, `stale` | |
| Rows and columns of boxes | `layout` | CSS flexbox, cut down. |
| An area cut in two by a handle the user drags, with collapse and a saved position | `splitter` | |
| Side panes: their head, head switches, a selectable row's fill, the splitter line | `pane` | |
| Scrolling | `scrollarea` (one model for a view, bars, wheel, keys); `viewport` and `scroll` for parts | |

### Menus, popups, dialogs, feedback

| Need | Use | Notes |
|---|---|---|
| Popup and context menus | `menu`, `submenu` for cascades | Radio marks, rich rows, filter field are opt-in. Rule 14 above for a long one's scrollbar. |
| A menu bar inside the window (File, Options, Help) | `menu_strip` | Pass it every key and every `Event::Modifiers`; call `close` on `Event::Focus(false)`. |
| A context menu above a native child | `cx.show_native_context_menu` | |
| A card anchored to something | `flyout` (and its light-dismiss popover) | |
| Routing the pointer to a popup first | `popup` | Rule 5 above. |
| The command palette | `palette` | |
| A search in the title row with results | `search` | |
| A settings dialog or an inline settings page | `settings`, `settings::pages` | Described by rows of data. For a wide inline page, add `with_two_columns()` and pass the combined width to `inline`. |
| A modal sheet and its scrim | `overlay` (dialog pieces), `focus` scopes | |
| Toasts, tooltips | `overlay` (bubbles, rich toasts), `tooltip` (timing), `anim::Stack` (a stack of toasts) | |
| InfoBars | `infobar` | |
| Bars across the page (update, crash report) | `notice` | |

### The system

| Need | Use | Notes |
|---|---|---|
| Clipboard, open a URL or file, the file manager, file dialogs, theme, accent, contrast | `platform` | Use the `_async` dialogs. |
| The Recycle Bin or Trash | `platform::recycle` (feature `recycle`) | |
| Tray icon | `tray` | The host makes none of its own. |
| A count on the taskbar button | `taskbar` | |
| System notifications | `notify` (feature `notify`) | |
| Media keys and now playing | `media_session` (feature `media-session`) | |
| The Mac menu bar, files opened from Finder | `menu_bar`, `open_documents` | |
| Native child windows (a web view) | `Config::native_children`, `cx.register_child`, `place_child`; `child_window` | Check `cx.child_window_capabilities()` first. |
| An AppImage's desktop entry | `desktop_entry` | |

### Application plumbing (`mdshared-app`, `mdshared-fetch`)

| Need | Use |
|---|---|
| Settings file (`key=value`, atomic save, the data folder) | `settings` |
| Paths and files read with change stamps; safe replace | `paths`, `files` |
| Edit group files in a library shared by multiple apps | Hold `library::LibraryLock` through the read, check and replace. Use `library::move_listing` for both edits in a cross-group move. [Library and run writes](features/release-library-run-writes.md) |
| Coordinate library puts, order saves and opened-log updates | Use `put_note_coordinated`, `Order::write_coordinated` or `Order::write_merged_coordinated`, and `record_open_coordinated`. Retry the whole edit on `WouldBlock`. [Library and run writes](features/release-library-run-writes.md) |
| Apply or recover a journalled library move | Carry bounded scan bytes in `moves::CheckedGroup`. Use `preflight_with_groups`, `write_with_locking` and a staged publication gate on the worker. Use `undo_with_revision` for current journals. Existing `prepare` and `undo` also recover signed v1 moves. Review v1 journals on a worker with `review_legacy_move_with_approval`. For an unsigned whole-library move, ask the user to choose the return folder and call `review_legacy_move_with_return_root`. Show the resolved paths and the exact changes from `LegacyMoveApproval::edits` before calling `undo_legacy_with_approval`. Show checkpoint errors and the kept-file and staging-path reasons from Undo. The checked move APIs require `Disk` or the three receipt-aware hooks on a custom adapter. The original move APIs can also observe legacy copies that delegate to `files::create_new`. [Library and run writes](features/release-library-run-writes.md) |
| Coordinate a standalone save with runs that use the same file | Use `files::replace_coordinated`, or hold a `files::TargetLock` across staging and publication. [Library and run writes](features/release-library-run-writes.md) |
| Save or remove the exact run record reviewed by the caller | Keep the token from `runs::load_with_revision` and use `Record::close_if_revision` or `runs::remove_if_revision`. [Library and run writes](features/release-library-run-writes.md) |
| Recent files; where the user was in each | `recents`, `places` |
| One running instance, hand a second launch's files to it | `single`, `single_mutex` (Windows), `folder_lock`; `mdshared_ui::handover` brings the hand-over to a winit window |
| Watching open files or a folder | `watch`, `dirwatch` |
| A background task; many small ones | `job`; `pool` |
| Fuzzy matching for pickers | `fuzzy` |
| Sizes, counts, times, dates, natural order | `fmt` |
| Updating in place (manifest, download, check, swap, restart) | `update`, `updater`, `selfupdate`, `relaunch`, `appimage`, `bundle` |
| Crash reports offered at the next start | `crash` |
| Downloads under strict limits, with a cache | `mdshared_fetch` |
| Searching a folder's text files | `foldersearch` |
| HTML from the clipboard as Markdown | `html_md` |

### Terminals and Markdown

| Need | Use |
|---|---|
| A terminal's model; its drawing; a pseudo-terminal | `mdshared-term`; `termview` (feature `term`); `mdshared-pty` |
| Markdown pages | `mdshared-md-*` ([CATALOGUE.md, "Markdown pages"](CATALOGUE.md#markdown-pages)), and the sibling crates of [What exists outside these crates](CATALOGUE.md#what-exists-outside-these-crates) |

## 6. Platforms

Windows is the first platform; Linux and macOS are supported and checked by CI. "Compiled" is
not "run": say which one you did for each system when you report a port.

**Windows.** Undecorated windows the application draws, DWM for corners, the shadow and the
backdrop. The host serves accessibility to UI Automation (`a11y`). One instance per session
without a socket: `single_mutex` and `handover`. `notify` registers an AppUserModelID under the
current user. Snap layouts over a hand-drawn maximize button: `cx.set_maximize_button`.

**macOS.** AppKit through winit. The traffic lights are the system's (`chrome::NATIVE_FRAME`);
`keys::Mods::ctrl` is Command; the menu bar is `menu_bar`, files opened from Finder or the Dock
are `open_documents`. Native children are AppKit views (`cx.register_appkit_child`). No
accessibility adapter yet.

**Linux.** Read [LINUX.md](LINUX.md) first. In short:

- The window's shadow is a feature (`host-shadow`, and `client-margin` with the patches for
  rounded corners). The host's shadow has run only in a headless nested KWin; the `shadow`
  module itself ran on KDE Plasma and sway; neither on GNOME. On Wayland's client route,
  maximized, tiled and fullscreen windows are square with no margin. On X11 the client route
  is taken under Auto only by a `host::run_gtk` window with native children on a window manager that honours
  `_GTK_FRAME_EXTENTS` and composites (see the GTK3 children below), and otherwise only when
  forced (`MD_SHADOW=client`). There the margin stays when the window is maximized, tiled or
  fullscreen: the corners are square, the margin is cleared to transparent and takes no input.
  Tiling is read from `_NET_WM_STATE` and `_GTK_EDGE_CONSTRAINTS`; a window manager that sets
  neither leaves a tile rounded with its shadow over the neighbour. `MDSHARED_NO_SHADOW` or
  `MD_SHADOW=none` turns it off;
  `MDSHARED_SHADOW_LOG=1` prints the route taken.
- On the client route, `App::raw`'s events and `Cx::window` are in surface coordinates (larger
  by the margin); everything the host itself gives you is in content coordinates. Do not infer
  the margin from `inner_size` and `Cx::size`: `cx.margin()` is it in logical px (0 without a
  margin, and on Wayland while maximized, tiled or fullscreen; on X11 it stays in force then),
  and `cx.content_rect()` is the content's rectangle on the desktop in physical screen px
  (`None` on Wayland, which tells no position).
- `hide_window` does nothing on Wayland.
- No accessibility adapter yet; the tree is still built.
- The theme, contrast and reduced motion come from the settings portal on a helper thread.
  winit sends no theme change there, on X11 or Wayland: use `platform::watch_system_dark` ([rule 7](#4-the-rules-every-application-keeps)).
- A font must be installed (CI installs `fonts-dejavu-core`); `Config::fonts` draws with a
  fixed list of font files instead of the system's.
- `Config::app_id` is the Wayland app id and the X11 class: it must match the desktop entry's
  name for the taskbar to show your icon and group your windows; `Config::icon_png` is the X11
  window icon.
- With the client margin, `cx.window()` is the larger surface, so a place captured by
  `window_state::capture(cx.window())` includes the margin on every side. Restore it as it is,
  with `place::set(cx.window(), ...)`: that also sets the surface, so a saved size round-trips
  without growing. Only the first size, `Config::size`, is the content's: the host grows the
  window by the margin on Wayland and on X11 alike, so the content opens at `Config::size`.
- An AppImage can update itself (`updater`, `appimage`) and write its desktop entry
  (`desktop_entry`); downloads use the system libcurl, loaded at run time.
- GTK3 children need `host::run_gtk` (`host-gtk`), X11 or XWayland only. With `host-shadow`,
  `client-margin` and the patches too, such a window gets the client margin (shadow, rounded
  corners) where the X11 window manager honours `_GTK_FRAME_EXTENTS` and composites (KWin on
  XWayland); the host moves and clips the children it places, but an X11 window you position in
  the host's window yourself, `cx.window()` and `App::raw` are in surface coordinates,
  `cx.margin()` off ([LINUX.md](LINUX.md#in-a-window-of-the-host-mdshared_uihost-feature-host-shadow)).

## 7. The order of work for a port

1. **List what the old application shows and does**: each screen, each widget, each dialog,
   each system integration (tray, notifications, updates, single instance, file associations).
2. **Map each to the toolkit** with the ["I want to ..."](CATALOGUE.md#i-want-to-) index. Write
   down what is missing. For each missing piece, decide with the owner: the toolkit (a pull
   request here, or a [ROADMAP](ROADMAP.md) row), or the application, if no other application
   could use it.
3. **The skeleton.** `app_skeleton` with your title, size and app id; features on (your own
   `a11y` forwarding to the toolkit's, [In ten minutes](#in-ten-minutes)); it builds and runs on
   each system you ship, with and without your `a11y` if you keep the `cfg`s.
4. **The main view**, its layout function and its models, drawn from them; then its input,
   keeping [the rules](#4-the-rules-every-application-keeps).
5. **Menus, popups and dialogs**, each with the keyboard (focus scopes, Escape, the Menu key).
6. **Settings and state** (`mdshared_app::settings`, `window_state`, recents), single instance,
   crash reports.
7. **The system**: tray, notifications, file associations, updates, per platform.
8. **Accessibility**, checked with a screen reader on Windows.
9. **Compare** the old and the new side by side: screenshots at scale 1 and 1.5, light and
   dark, and a person looking at both. The owner approves a look by looking at it.
10. **Write down** the pin, the features and what was run on each system in the application's
    pull request, and send the toolkit the [sibling revision table](CATALOGUE.md#what-exists-outside-these-crates)
    update.

## 8. Testing an application

- **Models first.** Your own models are plain state: test them with no window, on a clock
  moved by hand, with nonsense input (NaN, empty lists, zero sizes). Test names are sentences.
- **A run with nobody looking.** Give the application a way to close itself (`--seconds N`, a
  named timer that calls `cx.exit()`, as `app_skeleton` does) and run it with
  `MDSHARED_BACKGROUND=1`, so it never takes the keyboard. On Windows that is enough for CI.
- **Linux without a desktop.** Run the application in a headless nested KWin on its own session
  bus:

  ```sh
  dbus-run-session -- sh -c 'kwin_wayland --virtual --no-lockscreen --socket=wl-test & sleep 1;
    WAYLAND_DISPLAY=wl-test MDSHARED_BACKGROUND=1 MDSHARED_SHADOW_LOG=1 timeout 10 ./your-app'
  ```

  The shadow log line says which route was taken. A private session bus starts desktop
  daemons of its own (the portal, ksecretd, knighttimed) that outlive it and keep the output
  pipe open: stop the processes whose `DBUS_SESSION_BUS_ADDRESS` is that bus when the run
  ends, and only those. X11 and GTK: Xvfb with a session bus, as the toolkit's `linux-host-gtk`
  CI job does.
- **Pictures for a person.** An `#[ignore]`d test that draws a screen into a `Bitmap` and
  writes a PNG, light and dark, scale 1 and 1.5, is how the toolkit shows a look for approval.
- **Never drive the user's desktop** (their mouse, keyboard or windows) from a test or an
  agent; use the background and headless runs above.
- **Report what ran.** "Compiled, not run" for each system that only compiled; "not seen by a
  person" where no one looked.

## 9. What the applications before you ran into

Each of these happened in an application here and cost a fix later. The commits are in the
applications' own histories.

**Input**

- **A drag that never ends.** Windows sends no release when Alt+Tab or a dialog takes the mouse
  in the middle of a press. Claude Switch, mdhub, Purge, mdmix, mdedit, mdview and mdplay each
  fixed it on their own, widget by widget. Write one function that lets go of every
  press-holding widget and call it from `Event::PressLost` *and* `Event::Focus(false)`; Sözlük's
  `cancel_pointers` and mdmail's `Press<T>` were that function, and `press::let_go_all`,
  `press::is_lost` and `press::Armed` are it now (rule 2). Let go too on `Event::Scale`, and
  when a widget that holds a press disappears in the middle of it (Purge: a scroll bar removed
  mid-drag still got the release).
- **A field wired halfway.** A field that only took focus on release had no caret at the click,
  no drag, word or triple selection, no edit menu and no I-beam (Claude Switch's question
  card). The 2026-11-27 audit found every application had wired some widget halfway; route
  every field through `FieldInput` or a widget built on it.
- **Files dropped one by one.** winit sends one `DroppedFile` per file and nothing marks the
  last; an application kept a pending list and a 30 ms wake. Take `Config::file_drop_points(true)`
  and the one `Event::FilesDropped` per drop.
- **Popups routed by hand.** mdmail wrote its own pointer routing for popups before
  `Menu::route_pointer` and `route_wheel` existed; use `popup` and the widgets' routes.
- **Held keys.** A held Escape or Enter repeats; a settings form or text area that closes on the
  first must not act on the repeats (`key_with_repeat`, and the index's "Keep a held Escape
  from closing a settings form").

**The window**

- **`cx.size()` before the first `Resize`.** mdmail found the size stale until the first
  `Event::Resize`, and `Event::Scale` arriving before the physical resize: lay out from the
  `Resize` you get, and do not cache a layout across a `Scale`.
- **The window's place.** The host reduced no move event, so three applications read
  `WindowEvent::Moved` in `App::raw` and saved the place themselves, and two more wrote their
  own placement code. Use `Event::Moved`, `window_state::Saver` and `Cx::restore_place`
  (rule 11); `Moved` never comes on Wayland, where the window has no place to save.
- **Dark title bar lost on Windows.** winit puts the system's app mode back on the window at
  every `WM_SETTINGCHANGE`; mdmail re-asserted its own from a window subclass. The host does it
  now: say the mode with `Config::dark(..)` at the start (light is a choice too) and
  `cx.set_dark(..)` when your theme changes, and it is kept. Do not subclass the window for
  this, and do not give winit a preferred theme (`Window::set_theme`), which stops
  `Event::Theme`. A config that never calls `Config::dark` is not kept until `Cx::set_dark` is
  called.
- **Native children and the present order.** Moving a web view under a scrim or a resizing
  pane flashed old pixels in mdmail across several pins. Read `child_window`'s visibility
  rules, use `cx.capture_child` before parking a child, and record flashes at each pin move.
- **Redrawing everything.** Most applications call `request_redraw_all` for every change
  (mdmail: 713 calls against 42 partial). It is correct, but typing in a large window then
  repaints all of it; Claude Switch built a field-only path for typing latency. Ask for the
  rectangle that changed once the screen works, and turn on `damage_regions` when two far-apart
  parts change together.

**Moving the pin**

- **Pixels change without an API change.** DirectWrite became the default text rasterizer on
  Windows (every text pixel changed; `MDSHARED_DIRECTWRITE=0` gives the old frames, and mdplay
  went back to Swash), a focused field drew a glow instead of an underline, the Information
  InfoBar's fill took the accent (Purge asked for `InfoFill::Fixed`), and the Menu key became
  `Event::MenuKey`. Render your screenshots on the old pin and the new one and compare them
  byte for byte, as mdmix and Claude Workers do; read the **behaviour change** entries of
  [CHANGES.md](CHANGES.md).
- **Environment variables ignored in release builds.** The update manifest's variable and
  `MDV_ENGINE` (the path of the Markdown engine that draws formulas and diagrams) are read in a
  release build only after `mdshared_app::updater::allow_manifest_env()` and
  `mdshared_md_render::engine::allow_engine_env()`; a test setup that worked in debug did
  nothing in release. (`MDSHARED_DIRECTWRITE` is read in every build.)
- **New dependencies.** A move can bring crates (`notify` 9 and `xxhash-rust` for Claude
  Switch) that need your licence notices regenerated and, once, a newer `rust-version`.

**Writing what exists**

The applications wrote these more than once; take the toolkit's:

| Written again by applications | The toolkit's |
|---|---|
| Single instance (loopback TCP with a token, a named pipe, a lock file) | `mdshared_app::single`, `single_mutex`, `folder_lock`; `mdshared_ui::handover` |
| A tray icon (one was 1,148 lines) | `tray` |
| Notifications through notify-rust and WinRT directly | `notify` (feature `notify`) |
| A copy of the host's loop (damage, the hidden first frame, letting go on focus loss) | the host |
| The shadow wired by hand around a host window | `host-shadow` |
| Placeholder widgets later swapped for the toolkit's (Purge's `tk` module) | ask for the widget in the toolkit first |

**Without the host**

Some calls take a `Cx` and so exist only on the host (`Dropdown::input_event` routes a
drop-down through it). An application with its own loop uses the widget's model calls instead
(`press`, `key`, `event` with its own arguments); look at the widget's module doc for the route
that takes no `Cx`, and ask for one in the toolkit where there is none.

## 10. Staying current

Your pin does not move by itself, and the toolkit promises that moving it changes nothing
you did not turn on ([../AGENTS.md, "Compatibility"](../AGENTS.md#compatibility)). What it cannot
do is tell you what you could now turn on. So when you move the pin:

1. Read [CHANGES.md](CHANGES.md) from your old pin's date to the new one. Each entry is tagged:
   **opt-in** (something new you may turn on, and how), **deprecated** (what to use instead),
   **behaviour change** (what changes even if you do nothing), **action** (what an application
   should do when it moves past this commit).
2. Act on every deprecation warning the build gives: move to the replacement. Do not
   `#[allow(deprecated)]` them wholesale.
3. Turn on the opt-ins that fit, and note the ones you leave for later.
4. Run the application's own checks, and a run on each system you ship.
5. Send the toolkit the [sibling revision table](CATALOGUE.md#what-exists-outside-these-crates)
   update (a pull request here) with your new pin.

Pin a commit of `main`, never a branch, and say in the application's commit which toolkit pull
requests the move brings in.

CHANGES.md stays complete because CI holds it: a pull request here that changes a crate's code
must add to it or say it changes nothing an application can see, and every Cargo feature and
deprecation must be in the tables of this guide and of CHANGES.md.

## 11. When the toolkit lacks something

- **Look again** in the catalogue and its index, and in [ROADMAP.md](ROADMAP.md): it may exist
  under another name, or be claimed.
- **A widget that almost fits is extended here**, additively: a builder method that defaults to
  off, a new function beside the old one ([../AGENTS.md](../AGENTS.md#compatibility),
  [NEW-MODULE.md](NEW-MODULE.md)). Work on both sides with a local `[patch]`, merge here
  first, then move the application's pin to the merge.
- **A widget that is hard to wire right is the toolkit's bug.** Fix it here or add a roadmap
  row, and say so in the application's pull request.
- **Something only your application could use** stays in the application. A reusable crate of
  your own goes in the catalogue's [sibling table](CATALOGUE.md#what-exists-outside-these-crates).

## A block for your application's AGENTS.md

Paste this into the application's `AGENTS.md` (or `CLAUDE.md`), with the pin filled in, so
whoever works on it next keeps these rules:

```markdown
## Using the shared toolkit (`Kaan88/markdown-shared-rs`)

This application is built on the owner's toolkit, pinned by commit in `Cargo.toml` (every
`mdshared-*` crate at the same `rev`). Its widgets are pieces we drive; nothing calls back.

1. Before writing a piece of the window, read the toolkit's `docs/CATALOGUE.md` at the pinned
   commit ("I want to ..." index first) and use what is there. If it almost fits, change it in
   the toolkit, additively; do not copy it here.
2. Keep the toolkit's rules (`docs/PORTING.md`, "The rules every application keeps"): a `_`
   arm on `Event`; one let-go function (`press::let_go_all`) on `press::is_lost`; text fields through
   `textfield::FieldInput`; context menus from the Menu key and Shift+F10; popups get the
   pointer first; accessibility nodes from the models that draw; `Config::background_from_env`.
3. Move the pin on purpose: read the toolkit's `docs/CHANGES.md` since the old pin, act on
   every deprecation (no wholesale `allow`), turn on what fits, run this repository's checks,
   and send the toolkit a pull request for the sibling revision table in its
   `docs/CATALOGUE.md`.
4. A widget that is hard to wire right is the toolkit's bug: fix it there or add a roadmap row
   there (`docs/ROADMAP.md`), and say so in this application's pull request.
5. Test without the user's desktop: `MDSHARED_BACKGROUND=1`, a self-closing run, a headless
   nested compositor on Linux. Report what was run and what was only compiled, per system.
```
