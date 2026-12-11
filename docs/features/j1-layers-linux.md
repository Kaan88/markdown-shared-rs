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
| S3 resize in step | yes (synced commits) | slot in step, page's new size a turn or more late | slot in step, page's new size a turn or more late | as (c) |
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
toolkit's pixels reach the window in one present, so an overlay and the page under it cannot
be out of step (S1; the Windows route is "nearly" in step by measurement), and the painter's
clip and the slot's ground do S4 and S5 with nothing extra. A resize (S3) is not in step: the
slot and the toolkit's frame move in one present, but the page's frame at the new size comes
from WebKit at least one turn of the loop later (the application resizes the off-screen
window, WebKit lays out and draws, the damage is written). Until it comes, the last frame is
cut to the slot, or the ground shows beside it. Its weakness is cost: every page change is a copy and a
present of the changed rectangle on the loop's thread.

So on Linux every session supports layers when the window asks for them:
`layer_capabilities()` answers `embedding: true, pixels: true` with `Config::layers(true)` on
X11, XWayland and native Wayland. `embedding` is false without `Config::layers`, and there the
application keeps its child-window path. (Windows and macOS answer `embedding: true, system:
true`: the system's compositor shows the content; macOS since `feat/layers-macos`.)

**An application must gate on `layer_capabilities()`, not on `create_layer` succeeding.**
Before this route, `Config::layers(true)` on Linux made every layer call answer
`Unsupported`, and an application that took "`create_layer` worked" to mean "attach a
DirectComposition visual" now gets a layer whose `LayerTarget::visual` and `device` are null.
The route is told by `LayerCapabilities`: `system` true means attach to `visual` (Windows),
`pixels` true means write frames to `LayerTarget::pixels` (Linux), and neither (with
`embedding` false) means keep the child-window path. Sprawl and mdmail read it in
`App::start`. What a session does need for (c) is a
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
  wakes the host's loop once for any number of frames written before it turns. A frame is
  refused past 16384 px a side or 2^25 px in all (an 8K frame fits; the host's copy is then
  128 MiB), and a stride whose rows overflow is refused, not wrapped. `clear()`
  shows the ground; `size()` reads the last frame's size. After `remove_layer` or
  `Event::LayersRebuilt` the handle names nothing and every call answers false.
- **The present.** `Cx::place_layer` paints the slot with its ground at alpha 0 and makes the
  painter keep the true alpha of what is drawn over it, exactly as on Windows (the code is
  shared). At the present the host copies each damaged rectangle as always and then, inside
  every placed slot, lays the frame's pixel over the content: an opaque pixel is the frame's;
  an open one (alpha 0) is the content's, over the ground where the content does not reach or
  is translucent; anything between is the frame's colour lifted off the ground
  (`layers::lifted`, the Windows route's arithmetic) and laid over the content. Later layers
  lie above earlier ones. `write` keeps a flag a row saying whether the content's row is all
  opaque; over such a row a run of open frame pixels is the content as it is, and is copied
  whole instead of blended pixel by pixel. With the client-drawn shadow's margin the same is done at the
  margin's offset, before the corners are cut.
- **A new frame of the content alone** is presented at the end of the loop's turn
  (`about_to_wait`) without asking the application to draw: the host takes each content's
  changed rectangle, moves it to the slot's place, cuts it to the slot and the window, and
  presents those rectangles from the frame it already has. Nothing while the window cannot be
  seen; the change waits for the next frame. Such a present is not a frame: no
  `App::presented`, and it is not in `last_layer_frame`'s figures (`uploaded` is the pixels
  the frame's present laid, `key` the time it took; what an expose's present or a released
  cover's repaint laid is dropped before the frame's own present, so it is not counted
  either). While the bitmap the host holds is not the window's size (a resize whose frame is
  not drawn yet, or the bitmap let go of while the window could not be seen) the content's
  changes are dropped and a whole frame is asked for, which lays every content: a present
  from the old bitmap would be of the wrong size.
- **A slot moved or re-grounded** in a frame that did not draw all of it is drawn again by the
  next frame (the same books as Windows: `Slots::plan`'s `redraw`).
- **Focus.** The page never has the system's keyboard focus: every key and every pointer event
  reaches the host, and the application forwards what the page should get. So
  `Event::ChildFocus` is not sent for a layer on Linux, the application keeps its own "the
  page has focus" and its shortcuts come first (S6). A press on a slot's open ground keeps the
  rule of the Windows route (it does not take the keyboard back from a native child).
- **`Cx::layer_at(x, y)`** (both systems): the top-most shown layer whose slot holds the
  logical point, and the point from the slot's top-left corner. The slot alone decides: a
  point under a menu, a shadow or a scrim drawn across the slot still answers the layer, so
  an application that routes the pointer by it alone would send a click through its scrim to
  the page; its own hit tests must come first.
- **`Cx::layer_open_at(x, y)`** (both systems, the same signature and meaning as on Windows,
  pull request 356): the layer and the point in its slot **only** where the last frame drew
  nothing of the toolkit's over it (the slot's open ground, alpha 0 as `place_layer` left
  it); `None` under a menu, a tooltip, a shadow, a scrim or a dialog. **Route forwarded
  pointer input by this.** The host notes, at each frame's present, which pixels of each
  shown slot were open (one bit a pixel, the record the Windows route keeps for the blocks it
  keys); a slot that moved is open nowhere until a frame draws it at its new place.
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

## Input and focus: what works and what the application must do

The page never has the system's focus and never sees the system's input: the host gets every
event, and the application forwards what the page should have, as GDK events to the view (or
WebKit calls). What that means, case by case:

- **Pointer.** Forward a motion, press or release when `cx.layer_open_at` answers the layer, or
  while a drag that began on the page is held. A drag (text selection) needs the press,
  motions **with `GDK_BUTTON1_MASK` in their state** while the button is held, and the
  release; a motion without the mask ends the selection (`input.rs` does this). The event's
  `x_root` / `y_root` are root coordinates (the off-screen window's origin plus the point).
  The wheel goes as a `GdkEventScroll` (smooth deltas); the page's cursor shape is the
  application's to mirror (`mouse-target-changed` says what is under the pointer).
- **Focus, caret and selection.** The view only draws a caret and a live selection when GTK
  thinks it has focus: call `view.grab_focus()` and send the off-screen window a synthesized
  `GdkEventFocus` (focus in) when the application's focus enters the page, and focus out when
  it leaves. Without them a selection is drawn inactive and keys do nothing.
- **Keys.** Map the host's key to a `GdkEventKey` (keyval from the key, hardware keycode
  where known, state from the modifiers) and send it while the application's focus is in the
  page. The application's shortcuts come first (S6).
- **Find, Copy, Select All.** No keyboard route is needed: `view.find_controller()` for Find,
  and `view.execute_editing_command("Copy")` / `"SelectAll"` for the editing commands.
- **Clipboard on Wayland.** GDK's off-screen window never has the seat's focus or an input
  serial, so GTK cannot take the Wayland selection: `execute_editing_command("Copy")` does
  not reach other applications. The application fetches the selection itself and puts it on
  the host's clipboard: the dependable way is `evaluate_javascript` in an isolated world
  (`window.getSelection().toString()`), which needs `enable-javascript` on with
  `enable-javascript-markup` off (the page's own scripts are still stripped), or a web process
  extension. On X11 GTK's clipboard works, but going through the host is the same on every
  session. Not run.
- **IME.** Text input with an input method needs a `WebKitInputMethodContext` subclass that
  takes the host's preedit and commit (`Event::Preedit`, `Event::Text`) and gives them to
  WebKit, and the caret's rectangle back for the candidate window. Not done in the example;
  it is a mail reader's concern only where the page is editable (a compose view).
- **WebKit's own pop-ups do not work off screen**: a `<select>`'s list, the context menu,
  drag and drop out of the page, tooltips. The recipe turns the context menu off; a reader
  rarely has a `<select>`, and one that must would draw its own.

## What an application must do (the hardened view)

For HTML it did not write (a mail), the example's `harden` is the minimum, and mdmail copies
it:

1. An ephemeral context (`WebContext::new_ephemeral`): nothing kept on disk.
2. JavaScript off: `enable-javascript` and `enable-javascript-markup` false (an application
   that runs its own scripts, for the selection say, keeps `enable-javascript-markup` false
   and turns `enable-javascript` on: the page's scripts and handlers are removed as it is
   parsed, the application's run); with them off,
   windows opened by script, local storage, databases, WebGL, Web Audio, media streams, full
   screen, developer tools, DNS prefetching, hyperlink auditing and file access from file
   URLs off too.
3. `decide-policy`: every navigation refused but the application's own `load_html` (a flag
   set just before it, taken by the first navigation of kind "other"); a link click is
   refused and its address handed to the application, which opens it in the browser if the
   person wants; new windows refused; a response WebKit cannot show (a would-be download)
   refused. Meta refreshes, iframes' loads and form submissions are navigations too, and are
   refused by the same rule.
4. `create` answers no view; `context-menu`, `script-dialog`, `enter-fullscreen`,
   `show-notification` and `print` are handled (return true) so nothing is shown;
   `run-file-chooser` is cancelled; `permission-request` is denied; the context's
   `download-started` cancels the download.
5. Remote content (images, style sheets, fonts from the network) is **not** blocked by the
   above: an application that must block it adds a `WebKitUserContentFilter` or a web process
   extension (`send-request`).
6. Gate on `layer_capabilities()` (above), forward input by `layer_open_at`, write frames from
   `damage-event` with one kept image surface clipped to the damage, and on
   `Event::LayersRebuilt` take the new handle.

## Costs, measured and to measure

- `lay` on Windows 11 (release, `host::layers::pixels::tests::lay_timing_on_a_large_slot`, a
  1920 x 1080 slot of opaque content, a mean of 30 presents, review round 1): under a frame
  open all over 5.9 to 6.7 ms a present before the opaque-row fast path, 2.6 ms after; with
  a scrim (alpha 128) over half the slot 10.3 to 10.8 ms before, 9.6 ms after (the scrimmed
  half is blended pixel by pixel either way). One machine, no Linux runner figures yet.
- **To measure on Wayland: softbuffer's buffer age.** The host's present copies only the
  damaged rectangles when the window's buffer holds the last frame (age 1) and the whole
  window otherwise. Softbuffer's Wayland back end keeps more than one buffer and may answer
  age 2 (the buffer before the last) for every present while frames alternate between them;
  the host then copies, and lays the content under, the whole window for every new frame of
  the page, not the changed rectangle. On a large window with a live page that is the
  difference between a few hundred pixels and millions a frame. Not measured (no desktop
  here); the fix, if it is so, is to keep the last two frames' damage and present their
  union at age 2.

## The recipe (the example `layers_webkit`)

`crates/mdshared-ui/examples/layers_webkit` (a workspace of its own, like `webview_child_x11`,
so the toolkit's builds never build WebKitGTK):

1. `Config::layers(true)`, `host::run_gtk_native` (or `run_gtk`); in `App::start` check
   `cx.layer_capabilities().pixels` (and keep the child-window path when it is false).
2. `cx.create_layer()`, `cx.layer_target(id)?.pixels`.
3. A `webkit2gtk::WebView` (hardened as above) with `HardwareAccelerationPolicy::Never` and its background colour
   set to the slot's ground (no white frame before the page), in a `gtk::OffscreenWindow` of
   the slot's size in device px divided by GTK's scale.
4. On the off-screen window's `damage-event`: paint `offscreen.surface()` into one kept
   `cairo::ImageSurface` (ARGB32, made again only at a new size), clipped to the damaged
   area, and `pixels.write(w, h, stride, data, Some(area * scale))`.
5. In `draw`: `cx.place_layer(p, id, slot, ground)` before anything that may lie over it.
6. Pointer events that land on the page's open ground (`cx.layer_open_at`) go to the view as GDK
   events (`examples/layers_webkit/src/input.rs`: motion with the button mask while held,
   press and release, the window, device and root coordinates filled in as GDK fills them).
   Keys likewise when the application's focus is in the page (see "Input and focus").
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

**Review round 1** (Fable's review of pull request 355): a present of the content alone from a
bitmap of the wrong size (after a resize whose frame was not drawn yet, or after the bitmap
was let go of) is dropped and a whole frame asked for; the docs say to gate on
`layer_capabilities()` (`system` or `pixels`), not on `create_layer` succeeding;
`Cx::layer_open_at` (the open ground only, as the Windows pull request 356 has it) added,
`layer_at` unchanged; the example's view hardened (JavaScript off, every navigation refused
but the application's own, no context menu, dialogs, file chooser, permissions, downloads) and
its click probe made to work with JavaScript off (a checkbox and CSS), with a link click
refused and its address handed over; the example keeps one image surface and paints only the
damage; `lay` copies runs of open pixels over opaque content rows; `write` counts its length
with checks and refuses more than 2^25 px; layers off makes no waker; an expose's or a cover's
present no longer counts in the next frame's figures; the drag's button mask and root
coordinates in the example's forwarder; the "S3 in step" claim taken back. Tests run on
Windows: `host::layers` (61, among them the new ones for the size check, the open ground at
every pixel against the frame's alpha, the fast path against the plain blend over 40 random
frames, overflowing strides and the pixel cap), and the timing above. Linux: type-checked
from Windows as before, then CI.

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
