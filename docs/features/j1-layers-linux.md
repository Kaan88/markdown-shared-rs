# Composition layers on Linux (J1)

`mdshared-ui`, feature `layers`, Linux. The same calls as on Windows
([j1-layers-core.md](j1-layers-core.md)): `Config::layers(true)`, `Cx::create_layer`,
`layer_target`, `place_layer`, `hide_layer`, `remove_layer`, `commit_layers`, `rebuild_layers`,
`last_layer_frame`, `Event::LayersRebuilt`, and two new calls on both systems, `Cx::layer_at` and
`Cx::layer_capabilities`. What differs is the target: on Linux the application hands the
layer's content over as pixels (`LayerTarget::pixels`, a `LayerPixels`), and the host lays its
own frame over them at every present. This note holds the study that chose that route, the
shape of it, and what was and was not run.

## The study

The job is mdmail's reader: a web page in a rectangle of the window, with the toolkit's menus,
tooltips, shadows, scrims and toasts drawn over it (the seams S1 to S10 of mdmail's
`docs/webview-seams.md`). Today on Linux the page is a WebKitGTK child window (`host::run_gtk`,
X11 and XWayland only, [k3-x11-child-windows.md](k3-x11-child-windows.md)), parked and replaced
by a still whenever an overlay crosses it, and on native Wayland there is no page at all. Four
routes were weighed.

**(a) Wayland subsurfaces.** The content in a `wl_subsurface` of the host's surface, the
toolkit's pixels over the slot in a second subsurface above it (the same three planes as
DirectComposition), with synchronized subsurfaces so that the parent's commit (softbuffer's
present) brings all three to the screen at once. The toolkit can reach winit's `wl_surface`
and `wl_display` (raw-window-handle) and make the subsurfaces on its own event queue
(`wayland-client` and `wayland-backend` with `client_system` are already dependencies, for
KWin's shadow). The obstacle is the content: a subsurface can only hold buffers made on the
same client connection, and WebKitGTK draws into GTK's own surface on GDK's own connection.
GTK3 cannot adopt winit's `wl_display`, winit cannot adopt GDK's, and `xdg-foreign` relates
toplevels, it does not embed. So (a) shows only content the application renders itself on the
toolkit's connection: its own EGL or Vulkan, or WPE's exported buffers (b). It is also Wayland
only: X11 and XWayland, where mdmail runs today, would need a second route.

**(b) WPE WebKit off screen.** WPE renders without a window; `wpebackend-fdo` exports each
frame (a dmabuf, an EGLImage, or shared memory), which the toolkit draws as a layer, and the
application forwards input with `wpe_view_backend_dispatch_*`. It works on X11 and Wayland
alike and would feed (a) on Wayland. Its costs: no maintained Rust binding (hand-written FFI to
two C libraries, loaded at run time); a second engine for mdmail beside WebKitGTK, with its own
web, network and GPU processes to ship; distro availability is thinner (Ubuntu 22.04 has
`libwpewebkit-1.0` and `wpebackend-fdo` in universe, 24.04 has `libwpewebkit-1.1`; few desktops
have them installed, so an AppImage must bundle them, which is less trodden than bundling
WebKitGTK); accessibility is its own ATK island (S9) and IME is the application's to wire.

**(c) WebKitGTK off screen.** The same engine mdmail already uses (wry's `webkit2gtk`), in a
`gtk::OffscreenWindow` instead of a child window: GTK draws the view into an off-screen surface
and emits `damage-event`; the application copies the damaged part into the layer, and forwards
the pointer and keys as GDK events (`gtk_widget_event`). Nothing of it is shown by the system,
so it works the same on X11, XWayland and native Wayland, and GDK may even be on a different
window system than winit. With hardware acceleration off for the view
(`HardwareAccelerationPolicy::Never`), WebKitGTK draws with its CPU backing store and no GL
context is asked of the off-screen window. The costs: a copy of each changed rectangle
(off-screen surface, then the layer's buffer), and the page drawn on the CPU (a mail page is
not a game; a video in a mail is the worst case). `GtkOffscreenWindow` is GTK3 only, which is
what WebKitGTK 4.1 and wry 0.57 are. Snapshots (`webkit_web_view_get_snapshot`) were the
fallback inside (c): a whole re-render per picture, tens of milliseconds, fine for a still but
not for a live page (S2), so not used.

**(d) X11.** XComposite can redirect a WebKitGTK child window off screen
(`CompositeRedirectManual`), with XDamage saying when to read its pixmap back
(`XShmGetImage`), so the toolkit could draw it under its overlays. Input would still go to the
redirected child where it lies, so every overlay over the slot would need an input shape cut
out of the child, kept in step frame by frame; a compositing window manager owns the
toplevels' redirection, so a second client's manual redirect of a subwindow is allowed but
untested on KWin and Mutter; and it is X11 only. With (c) available on X11 too it buys nothing.

| | (a) subsurfaces | (b) WPE | (c) WebKitGTK off screen | (d) XComposite |
|---|---|---|---|---|
| Content mdmail has | no (WebKitGTK cannot be put in one) | new engine | yes, the same | yes |
| Sessions | Wayland | all | all | X11 / XWayland |
| S1 overlay order, S2 live page | yes | yes | yes | yes, input shape per overlay |
| S3 resize in step | yes (synced commits) | page is the toolkit's frame | page is the toolkit's frame | as (c) |
| S4 no white flash | ground under the slot | ground | ground; view's background set to it | ground |
| S5 clip and corners | rectangle only (viewporter), corners drawn above | painter clips | painter clips | painter clips |
| S6 keys | page has no system focus: the host gets every key | same | same | child keeps X focus |
| S7 wheel | forwarded | forwarded | forwarded (`GdkEventScroll`) | child gets it |
| S8 DPI | buffer scale | device scale factor | GTK's integer scale plus zoom | X11 scale |
| S9 accessibility | none | ATK island | ATK island (off-screen window) | as today |
| S10 start | as today | new process tree | as today, plus a copy | as today |
| New dependencies | none (crates in the lock) | WPE + fdo, FFI | none in the toolkit; app has `webkit2gtk` | `x11rb` composite and damage |
| CI (Ubuntu runners) | Weston headless | packages exist, untested | Xvfb and Weston headless, `libwebkit2gtk-4.1-dev` already installed by `linux-child-x11` | Xvfb |
| Effort | medium, and only for content mdmail lacks | high | low in the toolkit, medium in the app | high |

**Chosen: (c), behind a route that does not know about WebKit.** The toolkit side is "a layer
whose content is pixels the application hands over, laid under the frame by the host": the
pixel route. It is what (b) and (d) would need too, so either can feed it later without a
change of API, and (a) remains the way to a GPU-composited layer if one is ever wanted (it
would be a third value of `LayerCapabilities`). Its strengths for the seams: the page and the
toolkit's pixels reach the window in one present, so nothing can be out of step (S1, S3; the
Windows route is "nearly" in step by measurement), and the painter's clip and the slot's ground
do S4 and S5 with nothing extra. Its weakness is cost: every page change is a copy and a
present of the changed rectangle on the loop's thread.

So on Linux every session supports layers when the window asks for them:
`layer_capabilities()` answers `embedding: true, pixels: true` with `Config::layers(true)` on
X11, XWayland and native Wayland. `embedding` is false without `Config::layers` and on macOS,
and there the application keeps its child-window path. What a session does need for (c) is a
GTK main context that runs while the host waits: `host::run_gtk` (X11 and XWayland) or the new
`host::run_gtk_native` (each toolkit on what the session offers, so native Wayland too).

## The shape

- **Opt-in twice**, as on Windows: the feature and `Config::layers(true)`. Without the latter
  the host keeps no layer state and every call answers `Disabled`; nothing is laid. With it,
  nothing of the system's is made: a layer is a slot in the books plus a buffer.
- **The target.** `LayerTarget::pixels` (Linux only; `visual` and `device` are null and
  `software` is true there). `LayerPixels` is a small copyable name, good on any thread:
  `write(width, height, stride, bytes, changed)` takes premultiplied BGRA (cairo's `ARGB32` on
  a little-endian machine), reads only the changed rectangle (all of it at a new size), and
  wakes the host's loop once for any number of frames written before it turns. `clear()`
  shows the ground; `size()` reads the last frame's size. After `remove_layer` or
  `Event::LayersRebuilt` the handle names nothing and every call answers false.
- **The present.** `Cx::place_layer` paints the slot with its ground at alpha 0 and makes the
  painter keep the true alpha of what is drawn over it, exactly as on Windows (the code is
  shared). At the present the host copies each damaged rectangle as always and then, inside
  every placed slot, lays the frame's pixel over the content: an opaque pixel is the frame's;
  an open one (alpha 0) is the content's, over the ground where the content does not reach or
  is translucent; anything between is the frame's colour lifted off the ground
  (`layers::lifted`, the Windows route's arithmetic) and laid over the content. Later layers
  lie above earlier ones. With the client-drawn shadow's margin the same is done at the
  margin's offset, before the corners are cut.
- **A new frame of the content alone** is presented at the end of the loop's turn
  (`about_to_wait`) without asking the application to draw: the host takes each content's
  changed rectangle, moves it to the slot's place, cuts it to the slot and the window, and
  presents those rectangles from the frame it already has. Nothing while the window cannot be
  seen; the change waits for the next frame. Such a present is not a frame: no
  `App::presented`, and it is not in `last_layer_frame`'s figures (`uploaded` is the pixels
  the frame's present laid, `key` the time it took).
- **A slot moved or re-grounded** in a frame that did not draw all of it is drawn again by the
  next frame (the same books as Windows: `Slots::plan`'s `redraw`).
- **Focus.** The page never has the system's keyboard focus: every key and every pointer event
  reaches the host, and the application forwards what the page should get. So
  `Event::ChildFocus` is not sent for a layer on Linux, the application keeps its own "the
  page has focus" and its shortcuts come first (S6). A press on a slot's open ground keeps the
  rule of the Windows route (it does not take the keyboard back from a native child).
- **`Cx::layer_at(x, y)`** (both systems): the top-most shown layer whose slot holds the
  logical point, and the point from the slot's top-left corner: where a forwarded pointer
  event lands. The slot alone decides; the application's own hit tests (its menus, a dialog)
  come first.
- **`Cx::layer_capabilities()`** (both systems): `embedding`, `pixels` (Linux), `system`
  (Windows). `#[non_exhaustive]`.
- **`host::run_gtk_native`** (`host-gtk`, Linux): winit picks its window system (native
  Wayland where the session has it), GTK is initialised as `GDK_BACKEND` allows, and the GTK
  main context runs while the host waits (the loop of `run_gtk`). No X11 children there; use
  `run_gtk` for those.
- **Rebuild.** Nothing of the system's can be lost, so `Event::LayersRebuilt` comes only after
  `Cx::rebuild_layers`: every content is let go of, the layers keep their ids and slots, and
  the new handles show the ground until written.

The model and the arithmetic (`host/layers/pixels.rs`) build on every system, so their tests
run on Windows too; only Linux's host uses them.

## The recipe (the example `layers_webkit`)

`crates/mdshared-ui/examples/layers_webkit` (a workspace of its own, like `webview_child_x11`,
so the toolkit's builds never build WebKitGTK):

1. `Config::layers(true)`, `host::run_gtk_native` (or `run_gtk`); in `App::start` check
   `cx.layer_capabilities().pixels`.
2. `cx.create_layer()`, `cx.layer_target(id)?.pixels`.
3. A `webkit2gtk::WebView` with `HardwareAccelerationPolicy::Never` and its background colour
   set to the slot's ground (no white frame before the page), in a `gtk::OffscreenWindow` of
   the slot's size in device px divided by GTK's scale.
4. On the off-screen window's `damage-event`: paint `offscreen.surface()` into a
   `cairo::ImageSurface` (ARGB32), and `pixels.write(w, h, stride, data, Some(area * scale))`.
5. In `draw`: `cx.place_layer(p, id, slot, ground)` before anything that may lie over it.
6. Pointer events that land on the page (`cx.layer_at`) go to the view as GDK events
   (`examples/layers_webkit/src/input.rs`: motion, press and release, the window and device
   filled in as GDK fills them). Keys likewise when the application's focus is in the page.
7. On `Event::LayersRebuilt`, read the target again and write to the new handle.

## What was run, and what was not

Written on Windows 11; no Linux desktop and no WSL on the machine.

- The pixel route's unit tests (`host::layers::pixels`, 13) run on Windows: the blend against
  floating point over 20000 random pixels (within half a level), the books (handles, stale
  handles after a removal, a rebuild and the window's end, refusals of nonsense frames, the
  changed rectangle read alone, one wake for many frames, changes cut to slot and window and
  dropped for a hidden layer, later layers above, the margin, a short buffer), and the
  acceptance by pixels: a shadow, a translucent fill, blended and opaque rounded boxes and
  text over a slot, laid by the host over a gradient far from the ground, against the same
  drawn straight over the gradient, light and dark, scale 1 and 1.5: within 2 levels, as on
  Windows. The whole `mdshared-ui` lib suite with every feature on Windows.
- Linux was type-checked from Windows (clippy, `x86_64-unknown-linux-gnu`, a stub
  `pkg-config`; nothing linked or run) for `host`, `host,layers`, `host-gtk`,
  `host-gtk,layers`, `host-shadow,layers` and CI's feature list, and the example
  `layers_webkit`.
- CI (the pull request's runs): the `linux` job builds and tests the route with CI's feature
  list (`layers` is in it); `linux-host-gtk` adds clippy and the tests with `host-gtk,layers`;
  `linux-child-x11` builds `layers_webkit` and runs it three ways: under Xvfb with Openbox
  (`run_gtk_native`, both toolkits on X11) and with `--gtk-x11` (`run_gtk`), reading the
  window's pixels back from the X server (the open page, the toolkit's opaque bar over it, the
  half-black scrim over it, the chrome beside the slot), forwarding a click to the page
  through GDK events and seeing the page's own colour change reach the screen, and rebuilding
  the layers; and under headless Weston with `--wayland` (winit and GDK both on native
  Wayland), where everything but the pixel read-back is checked. First run (pull request 355,
  `20beb838`), both X11 modes: the open page read `[200, 30, 30]` (the page's colour exactly),
  the toolkit's bar `[30, 158, 60]`, the half-black scrim over the page `[100, 15, 15]`, the
  chrome `[43, 43, 48]`; after the forwarded click the page `[30, 60, 200]` and the scrim
  `[15, 30, 100]`; the same after the rebuild, with the old handle refused. A whole 400 x 260
  slot laid in 0.3 to 3 ms on the runner. Headless Weston: the same steps passed (page loaded,
  frames written, click seen in the page's frames, rebuild), with GDK criticals about a missing
  seat (Weston headless has no input devices, so the forwarded events carry no device).

Not run, not verified:

- **Not seen by a person**, on any desktop. No real Wayland compositor (KDE, GNOME) and no
  real X11 window manager beyond CI's Openbox and Weston headless.
- Keys forwarded to the page (the example forwards the pointer only), the wheel, text
  selection and the clipboard from an off-screen view, IME, the page's cursor shape (the
  application must mirror WebKit's cursor to the host's), drag and drop.
- A real page's frame rate and the cost of the copy on a large slot (4K), a video, and
  GTK's integer scale against a fractional host scale (S8).
- Accessibility of the off-screen page (S9): its ATK tree is not in the host's (which has no
  Linux adapter).
- WebKitGTK versions other than the runner's, and WebKitGTK with hardware acceleration on
  (not supported in an off-screen window; the example turns it off).
