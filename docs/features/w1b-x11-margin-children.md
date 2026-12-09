# The shadow's margin around a host window with X11 children (W1b, part)

Asked for by mdmail: it runs `host::run_gtk` on X11 (XWayland on KDE) with WebKitGTK views in
X11 child containers. `host_mode` gave a window with native children KWin's protocol only, which
X11 does not have, so mdmail had no shadow and square corners. This gives such a window the
client margin (`client-x11`) and keeps its children working inside it.

## What was added

- **Route** (`host/margin.rs`, `shadow.rs`, `shadow/x11.rs`). `host_mode(env, native_children,
  x11)` takes what the X11 window manager offers (`X11Wm { frame_extents, composited }`:
  `_GTK_FRAME_EXTENTS` in the root's `_NET_SUPPORTED`, and an owner of `_NET_WM_CM_S<n>`), asked
  once per process and only for a `host::run_gtk` window with native children (any other window
  with native children gets `x11 = None`, KWin's route, as before). With native children: Wayland
  keeps KWin's route; X11 under `Auto` takes `Client` when both are offered and nothing
  otherwise; a forced `Client` stays forced; `Kwin` has nothing on X11. Without children, or
  with `MD_SHADOW=none`, nothing changed. `MDSHARED_NO_SHADOW` still wins.
- **Maximized, tiled, fullscreen on X11** (`shadow.rs`, `shadow/client.rs`). The margin stays
  constant (the children never move). The window is "flat" when winit says maximized or
  fullscreen, or the window's `_NET_WM_STATE` holds exactly one of `MAXIMIZED_VERT`/`HORZ`, or
  its `_GTK_EDGE_CONSTRAINTS` marks an edge tiled (`client::tiled`). Flat: square corners,
  `paint_frame` clears the margin to alpha 0 (`client::clear_margin`) instead of drawing the
  shadow, and the input shape is the content alone (no resize band). This is for every
  `client-x11` window, `MD_SHADOW=client` ones included, and fixes the shadow drawn over a
  neighbouring tile.
- **Children** (`platform/child_window/x11.rs`, `host/children.rs`, `host/run.rs`). The X11
  `Server` keeps a `SurfaceFrame { m, content, radius }`, set before each frame's plan by
  `Children::set_surface` from `HostShadow::clip()`; on the other backends `set_surface` does
  nothing. A change of it re-places every child (`Children::surface_changed`, through
  `Frame::parent_changed`, now built for X11 too). `NativeChild::apply` (signature unchanged)
  configures a shown child at its bounds plus `(m, m)` (`surface_bounds`), leaves a parked one
  at `(-w, -h)`, and sets an X Shape bounding region from `child_clip(bounds, content, radius)`:
  the content's rectangle with corners cut where the corner mask covers less than half a pixel,
  in the child's coordinates, YX-banded, or no shape when the child lies wholly inside. A window
  with no margin and no radius is left unshaped, as before. Containers stay direct children of
  the toplevel.
- **Container depth.** `Server::container` under a 32-bit parent creates the container with the
  screen's root visual and depth, the default colormap, border pixel 0 and a white background
  (`container_visual`).
- **Native context menu** (`host/native_menu/gtk_menu.rs`). `anchor_rect` adds `m / gdk_scale`
  and clamps to the content's rectangle; with no margin it is the old anchor (tested against a
  copy of the old code).
- **Focus hand-back and the input method**: unchanged. Focus works on window ids; the IME's area
  already adds the margin (`InputMethod::sync`).
- **Probe**: `examples/webview_child_x11` runs `--margin` from a second manifest,
  `examples/webview_child_x11_margin` (features `host-gtk,host-shadow,client-margin` and the two
  `[patch]` forks, its own lock). It asserts the route by the parent's `_GTK_FRAME_EXTENTS`
  (`ceil(36 * scale)` on every side), the parent's depth 32 and the containers' 24, every shown
  container at `round(slot * scale) + (m, m)`, parked at `(-w, -h)`, a new `Corner` stage (a child
  past the bottom-right corner: shaped, the corner pixel and the outside cut, the page shown
  inside, the shape gone when back inside) and the menu's position, plus every existing focus,
  key, menu and parking step. With no window manager (a bare Xvfb) the probe gives the window the
  focus a manager would. CI runs it under openbox and `MD_SHADOW=client` at scales 1 and 2.

## What an application turns on

mdmail: `features = ["host-gtk", "host-shadow", "client-margin"]` and, in its workspace root,
the `[patch.crates-io]` lines for winit (`Kaan88/winit` rev
`89ace86e65387b44cec55730e5691e894b451722`) and softbuffer (`Kaan88/softbuffer` rev
`dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9`). Children placed through `Cx::place_child` need no
change. `App::raw`, `Cx::window()` and an X11 window the application positions inside the host's
window by itself are in surface coordinates, `m` device px off the content.

## Verified

- Unit tests: the `host_mode` table for every mode, children, session and window manager answer,
  and the composed route table (`host::margin::tests`); `child_clip` (inside, each corner by the
  radius checked against a plain per-pixel test, partly and wholly outside, radius 0 and 1,
  nonsense sizes), `surface_bounds`, `container_visual`
  (`platform::child_window::x11::tests`); `anchor_rect` (no margin equals the old code; margin,
  clamp, scales, nonsense) (`host::native_menu::gtk_menu::tests`); `client::tiled` from atom
  lists and `client::clear_margin` (`shadow::client::tests`).
- Headless, this machine (CachyOS, WebKitGTK 2.54, `WEBKIT_DISABLE_DMABUF_RENDERER=1` needed
  here): the probe under `xvfb-run` with no window manager, stock build and `--margin` build
  (`MD_SHADOW=client`), scales 1 and 2, all stages passed; route `client-x11`, margin 36 and 72.
  Under `kwin_wayland --virtual --xwayland` on a private session bus, no `MD_SHADOW`: the auto
  route is `client-x11` and the containers sit at slot plus 36; the probe then stops at its
  first pixel read (rootless Xwayland has no root image), so nothing past placement ran there.
- clippy `-D warnings` for `host`, `host,a11y`, `host-shadow`, `host-gtk`, `host-gtk,host-shadow`
  and `host-shadow,client-margin,host-gtk,a11y` against the forks (a `--config` patch; the
  workspace lock unchanged); both example manifests.

Not done: seen by a person; the real KDE desktop, GNOME/Mutter, a compositing X11 desktop or
sway's XWayland; whether KWin's and Mutter's quick tiling set the atoms read for "tiled"; a click
through the cleared margin of a tiled window; the shadow's look under XWayland. Windows and
macOS were not compiled here (the shared code is `Children::set_surface`, a no-op there, and
`HostShadow::clip`).
