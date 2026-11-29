# The tray on macOS, and being told of a reopen (`tray`, `open_documents`, roadmap W10 part 1)

Sözlük closes and minimises to the tray, and on macOS it had to grey those switches:
`Tray::new` answered `Unsupported`. A window it hid would also have had no way back from the
Dock or Finder. The owner then asked for the Mac's own style of menu bar icon, a one-colour
template image. All of it is additive. No signature changed and no new crate was added
(features of `objc2-app-kit` and `objc2-foundation`, which were already there).

## The status item

`tray/mac.rs` puts an `NSStatusItem` in the menu bar. What it decides without asking AppKit
(the picture's size, the menu's rows, what a press does) is in `tray/bar.rs`, which is tested
on every system.

- **Clicks.** The primary click is `Event::Clicked`, as on Windows and Linux, so an
  application's toggle works unchanged. The menu opens on a secondary click or a
  Control-click; another button is `MiddleClicked`; a press without a pointer is `Clicked`.
  Many Mac menu bar icons open their menu on the primary click instead; that would have meant
  `Clicked` never arrived. A status item with a menu reports no clicks, so the menu is lent to
  the item for the one press that opens it. The press is acted on when the button is let go:
  with the menu opened from the right button's press, the button's mouse tracking was still
  waiting for the release the menu had taken, and Sözlük's "Quit" item closed its windows but
  the process did not end until another click.
- **Threads.** AppKit takes a status item on the main thread only. `Tray` stays `Send` and
  `Sync` as on the other systems: the AppKit objects stay in a list on the main thread and the
  tray holds a number. `Tray::new` and every change answer an error of kind `Other` off the
  main thread. A tray dropped off it asks the main thread to remove the item.
- **Picture.** 18 points high, its shape kept, at most 36 points wide, with a representation
  for one and for two pixels a point. The icon of `Tray::new` and `set_icon` keeps its colours,
  like the other systems' icons.
- **Template icon** (the Mac's own style for a menu bar, asked for by the owner).
  `Tray::set_template_icon(&mut self, sizes: &[Image]) -> io::Result<()>` gives the item a
  template image: AppKit reads the alpha alone and draws the shape dark on a light menu bar,
  light on a dark one and highlighted while pressed. `sizes` is one glyph at one or more sizes;
  18 by 18 and 36 by 36 are used as they are, 36 by 36 alone does for both. It is a method
  and not a field of `Identity`, which applications build as a literal. On Windows and Linux it
  does nothing and answers `Ok`, so the coloured icon stays and no `cfg` is needed. Call it
  right after `Tray::new` to start with it; `set_icon` puts a coloured icon back.
- **Menu.** Access marks are stripped (a Mac's menus have no access keys), a hint is the
  item's tooltip (a real key equivalent would be a shortcut, which a hint is not), check marks
  and disabled items are the system's.
- `Identity::name` is the first tooltip, `Identity::id` the name the item's place is saved
  under. `is_shown()` is always true.

## Reopen

`open_documents::on_reopen(impl Fn() + Send + 'static)` installs a handler for
`kAEReopenApplication` the way `on_open` installs its own, in a class of its own, so an
application that calls only `on_open` is as before. It is in `open_documents` because it is
the same mechanism and the same trap (AppKit replaces handlers while launching). It takes the
place of AppKit's handler, which brings back a minimised window: the application shows,
unminimises and focuses its window itself. Elsewhere it does nothing.

## What was run

On Windows, Rust 1.99.1, before the template icon: `check-catalogue.sh`, `check-unsafe.sh`,
the ten commands of AGENTS.md, and the `host` and `tray` examples (the shell took the icon;
nothing was clicked).

On CI's macOS 15 runner (Apple Silicon), run
[46249995433](https://github.com/Kaan88/markdown-shared-rs/actions/runs/46249995433): clippy
and the tests, and `.github/scripts/mac-tray-smoke.sh`, which runs the `tray` example as a
bundle. Its screenshots and output (artifact `mac-tray-aarch64`) showed:

- the blue icon in the menu bar (a light menu bar, one pixel a point);
- a second `open` of the bundle: one process still, and `reopen` printed;
- a left click (posted by the script): `Clicked`, and in a later picture the right click's menu
  with "Play / Pause", "Shuffle", a separator and "Quit", without access marks;
- "Shuffle" chosen with the arrow keys: `Chosen(2)`, and a check mark on it when the menu was
  opened again;
- the tray dropped from another thread: the icon gone from the menu bar.

The pictures of that run are of the coloured icon, from before the template icon.

**The template icon**, on the same runner, run
[46260784612](https://github.com/Kaan88/markdown-shared-rs/actions/runs/46260784612) (on
`f3d7a52`; Linux, Windows and macOS passed). The `tray` example gives a ring around a dot at
18 and 36 px, and the smoke script also switches the system to dark mode, which the runner
allowed. Its screenshots, looked at by an agent, showed:

- on the light menu bar the glyph in one dark colour, like the system's icons beside it;
- on the dark menu bar the same glyph in white;
- with the menu open, on either bar, the system's highlight behind the glyph;
- the glyph gone after the tray was dropped.

The runner's screen has one pixel a point, so only the 18 px picture was on it.

**Not seen by a person on a real Mac.** Not run anywhere: a Control-click, a two-finger tap, a
middle click, VoiceOver, the tooltips beyond the one in a picture, `set_icon` (also after a
template icon), a Retina screen and with it the 36 px picture, a menu bar tinted by a wallpaper,
a menu bar without room, dropping the tray while its menu is open, a reopen by a real Dock or
Finder click (only `open`), `on_reopen` together with `on_open`, an Intel Mac (it runs on pushes
to `main`; the smoke script does not run there). The Linux and macOS type-checks from Windows
were not run; CI compiles both.

Part 2 of W10 (Linux registering again when the watcher restarts) is open.
