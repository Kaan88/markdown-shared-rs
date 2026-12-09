# Three fixes to the X11 margin from mdmail's first run (W1b, part)

mdmail ran the X11 client margin of [w1b-x11-margin-children.md](w1b-x11-margin-children.md) in
a nested KWin with XWayland and reported three problems in the toolkit. Each is fixed here, in
its own commit.

## What changed

- **X errors on GTK's connection no longer end the host** (`platform/child_window/x11/errors.rs`,
  `host::run_gtk`). winit's Xlib error handler replaces GDK's for the whole process and keeps
  the last error it is given; WebKitGTK's `glXDestroyWindow` on a window already gone raised a
  GLXBadWindow on GTK's connection, which winit then reported as a panic of its own ("Failed to
  unfocus input context"). `run_gtk` now registers, once per process, after `gtk::init` and
  before `App::start`, a winit Xlib error hook (`register_xlib_error_hook`, stock winit API)
  that claims the errors whose display is GDK's X11 display (`gdk_x11_display_get_xdisplay`)
  and is not winit's. Errors on winit's own display still reach winit; GDK's error traps install
  GDK's handler while held and are untouched. If GDK and winit shared one display nothing would
  be claimed. mdmail's own hook for this can go.
- **`Cx::margin` and `Cx::content_rect`** (`host/cx.rs`, `host/margin.rs`). `margin()` is the
  host's `Inset::m` (the offset between the surface and the content, device px) in logical px;
  `(margin() * scale()).round()` gives the device px back exactly (tested at nine scales).
  It is 0 without a client route and on Wayland while maximized, tiled or fullscreen; on X11's
  client route it stays in force in those states, because the surface is still larger by it
  (the margin lies off screen, cleared to transparent) and an application converting raw
  surface positions needs it. `content_rect()` is the surface's `inner_position` moved in by
  the margin with the content's size, in physical screen px like `place::outer`; `None` on
  Wayland. The host reads the margin with the window's size (`read_window`: creation, resize,
  change of scale).
- **The first X11 window opens at `Config::size` of content** (`host/margin.rs`, `shadow.rs`).
  `Shadow::prepare_corners` grows a logical first size by `2 * EXTENT` on Wayland only. The
  host now asks it for the route too (`Shadow::prepare_route`, crate-private) and grows the size
  itself on `client-x11` with the same `grown_by_margin`. The public `prepare` and
  `prepare_corners` are unchanged (their doc says the X11 size is left alone). A restored size
  (`place::set` with what `window_state::capture` measured, as mdmail does in `App::start`) is
  the surface's, is applied after the window exists, and does not pass through this, so it does
  not grow.

## Verified

Run on this machine (CachyOS), headless: unit tests for the error predicate, the margin's
logical px, the content's screen rectangle (checked a second way, against the surface's
rectangle shrunk by the margin), and the first size (the grown surface less the margin is the
asked size in device px at scales 1, 1.25, 1.5, 1.75 and 2); clippy for `host`, `host-gtk`,
`host-gtk,host-shadow`, `host-shadow` and, with the two `[patch]` lines given on the command
line, `host-gtk,host-shadow,client-margin`; the host and shadow tests with the patches.

`examples/host` (which now prints `Cx::margin` and `Cx::content_rect` at start), built with
`host-shadow,client-margin` and the patches, under `xvfb-run` with no window manager,
`MD_SHADOW=client`: route `client-x11` and content 720 x 420 logical (the example's
`Config::size`) at scales 1, 1.5 and 2 (`WINIT_X11_SCALE_FACTOR`), margin 36, content on screen
at (36, 36) 720 x 420, (54, 54) 1080 x 630 and (72, 72) 1440 x 840 physical px. Without
`MD_SHADOW`: no route, margin 0, the content at (0, 0) 720 x 420. By the arithmetic the content
was 648 x 348 before this change (not re-run at the old commit).

Not run: the GLXBadWindow itself (no WebKit reproduction here), `run_gtk` with these changes,
an X11 window manager that honours `_GTK_FRAME_EXTENTS` (KWin) for the first size, a real KDE
or GNOME desktop, fractional scales in a real window, and the saved-size round trip over
restarts (reasoned from the code path above, not re-run). Not seen by a person.
