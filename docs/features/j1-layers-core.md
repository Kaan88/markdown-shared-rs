# Composition layers, the core (J1)

`mdshared-ui`, feature `layers` (off by default; it turns `host` on). Windows only in this cut.
Built from the spike on `spike/composition-layers` (never merged), whose measurements chose the
shape. The module is `host::layers`; its doc says how to use it. This note keeps the decisions,
the numbers and what was and was not checked.

## What it is for

An application that shows a WebView2 (mdmail's reader) had two bad choices: a child window,
which sits above everything the toolkit draws, so every menu, tooltip or dialog that crosses it
needs the child hidden, parked or replaced by a capture; or nothing. A layer is a third: the
page is drawn by the system's compositor inside the window, the toolkit's frame is presented
as always, and the toolkit's pixels that lie over the page are shown above it.

## The shape

- **The present path is not touched.** softbuffer's copy of the frame into the window (GDI)
  is exactly what it was. Layers are beside it.
- **Opt-in twice.** The Cargo feature `layers`, and `Config::layers(true)` for the window.
  With the feature off the code is not compiled. With it on and `Config::layers` unset the
  host keeps no layer state (`Shared::layers` is `None`), every hook is skipped, and the two
  system libraries are not even loaded: `d3d11.dll` and `dcomp.dll` are loaded by name when
  the first layer is made, not linked, so the import table of an application that turns the
  feature on is what it was.
- **Three things on screen**, from the back: the window's own pixels (each slot filled with its
  ground colour); the layers' content, on a DirectComposition target below the window's child
  windows; a front surface, on a target above everything, that holds the toolkit's pixels over
  each slot.
- **The key.** `Cx::place_layer(p, id, slot, ground)` fills the slot with `ground` and marks
  it with `frost::mark`. What is drawn over it afterwards is the overlay: opaque pixels go to
  the front surface as they are, blended ones have the ground taken out by `frost::Key` (the
  smallest alpha that gives the drawn pixel over the ground). The ground is given with every
  call and may change in any frame (mdmail passes each message's page background); a change
  keys the slot again, in the same frame when the frame draws the whole slot, else in a
  redraw the host asks for itself.
- **Normal frames: variant (a) of the spike.** After the present the host moves the visuals,
  uploads the damage inside each slot and commits, in one composition change. A block with no
  overlay in a slot that is already clear is not uploaded, and a frame that changes nothing a
  layer shows makes no system call at all.
- **A frame at a new size: the spike's P2.** The front surface is resized and given the whole
  frame, slots keyed out, so the window's own pixels are covered while the two paths could be
  seen apart. The first frame at an unchanged size trims the front surface back to the slots.
  "While a resize lasts" is therefore "each frame whose size differs from the last": the host
  does not hear the system's enter and exit of a sizing loop through winit, and does not need
  to. Left out while a backdrop key is in force (the front surface would cover the backdrop).
- **Devices.** One Direct3D 11 device (hardware; WARP when that fails or with
  `Config::layers_software`), one DirectComposition desktop device. The device's state is read
  at every frame that has layer work; a lost one, or any failed call, drops everything. A lost
  device is made again at once; after any other failure the layers stay down until
  `Cx::rebuild_layers`. Either way the application gets `Event::LayersRebuilt` and attaches
  its content to the new targets.
- **Two visuals per layer.** The host owns the outer one (offset, clip, visibility) and hands
  out the inner one, so nothing the content sets on its target moves the layer.

## API added

```rust
// Cargo: mdshared-ui = { ..., features = ["layers"] }
impl Config {
    pub fn layers(self, enabled: bool) -> Config;
    pub fn layers_software(self, software: bool) -> Config;
}
impl<M> Cx<'_, M> {
    pub fn create_layer(&mut self) -> Result<LayerId, LayerError>;
    pub fn place_layer(&mut self, p: &mut Painter, layer: LayerId, slot: Rect, ground: Rgb)
        -> Result<(), LayerError>;
    pub fn hide_layer(&mut self, layer: LayerId) -> Result<(), LayerError>;
    pub fn remove_layer(&mut self, layer: LayerId) -> bool;
    pub fn layer_target(&self, layer: LayerId) -> Result<LayerTarget, LayerError>;
    pub fn commit_layers(&mut self) -> Result<(), LayerError>;
    pub fn rebuild_layers(&mut self) -> Result<(), LayerError>;
    pub fn last_layer_frame(&self) -> Option<LayerFrame>;
    // feature `host` alone:
    pub fn register_focus_child(&mut self, child: RawWindowHandle) -> Result<ChildId, ChildError>;
}
pub struct LayerId(/* private */);
#[non_exhaustive] pub struct LayerTarget { pub visual: *mut c_void, pub device: *mut c_void,
                                           pub generation: u64, pub software: bool }
#[non_exhaustive] pub struct LayerFrame { pub frame: u64, pub whole: bool, pub uploaded: u64,
    pub committed: bool, pub key: Duration, pub upload: Duration, pub commit: Duration }
#[non_exhaustive] pub enum LayerError { Unsupported, Disabled, UnknownLayer, NotDrawing,
                                        TooManyLayers, Failed(String) }
pub const MAX_LAYERS: usize = 64;          // host::layers
Event::LayersRebuilt                        // #[cfg(feature = "layers")]
```

`LayerTarget` carries raw, borrowed COM pointers (an `IDCompositionVisual2*` and the host's
`ID3D11Device*`) rather than types of the `windows` crate, so the toolkit's public API does
not pin an application to a version of that crate.

## Focus

A WebView2 in composition mode still makes one child window of the host's window, a 0 x 0
`Chrome_WidgetWin_0`, which holds the keyboard while the page has it.

- `Cx::register_focus_child` registers such a window for its focus alone. The host's
  child-focus bookkeeping (`host/child_focus.rs`, unchanged) then reports
  `Event::ChildFocus(Some(id))` instead of `Focus(false)` with the modifier reset and
  `PressLost`. The window is kept in a list of its own that nothing but the three focus
  functions reads, so no placement, visibility, cover, reveal or capture code can see it, and
  `register_child`'s users are not affected: with the list empty each of those functions does
  what it did.
- With `Config::layers`, a press that lands on a shown slot's open ground (the frame's pixel
  is still the marked ground colour, so nothing of the toolkit's is over the content there)
  does not take the keyboard back from a child; every other press does. Without layers the
  rule is the old one, `Config::native_children` (`layers::press_takes_focus`, tested for
  both).
- Keys pressed in the page never pass through the host: they go to WebView2 and, when the
  page does not use them, to the controller's `AcceleratorKeyPressed`, as with a windowed
  WebView2. The example takes F6 and Escape there.

## A size asked for during a frame

The spike found that `Window::request_inner_size` called from `App::presented` got a repeat
present and no redraw at the new size. The cause is winit 0.30.13 on Windows, not the host:
`EventLoopRunner::send_event` buffers every event that arrives while the application's handler
runs, and flushes the buffer after each event it delivers, except after `RedrawRequested`,
which it delivers and returns from without the flush
(`winit/src/platform_impl/windows/event_loop/runner.rs`). `SetWindowPos` inside the frame
sends `WM_SIZE` at once, its `Resized` is buffered, the `InvalidateRgn` that follows is
validated by the `DefWindowProc` of the `WM_PAINT` being handled, and nothing is left to wake
the loop. Measured before the fix: the `Resized` arrived 5.2 s later, with the next timer.

The fix is in the host: after a frame it compares the window's size with the one it last
read and, when they differ, sends itself one empty wake. winit delivers it, flushes, the
`Resized` arrives and the window is drawn at the new size (measured: 0.1 ms after the
request). This changes what an existing application gets, for the better, only in the case
that used to stall. Other events buffered the same way (a `Focused` from a `SetFocus` made
during a draw) still wait for the next event; nothing in the host makes such a call during a
frame.

## Numbers

All on the machine named below, every window in the background, by `examples/layers.rs`.

**In step (`sync`).** Each frame moves a slot; the frame draws a marker beside it in the
window's own pixels, the layer's content has a line along its edge, and
Windows.Graphics.Capture of the window itself is read until the frame is settled. A frame
counts as mismatched when any picture shows the marker and the content apart. Frames are
spread over the refresh period by a random wait of 0 to 7.5 ms. An opaque card with a blended
band lies over part of the slot, so frames upload to the front surface as well. Limits of the
method, from the spike: a picture is delivered only when the composed picture changed, and
nothing proves every composition is delivered.

| run | frames mismatched |
|---|---|
| scroll, 600 frames, hardware, four runs | 0, 1, 2, 0 (3 of 2400; each one picture, the window's pixels one step, 7 px, ahead of the layer) |
| scroll, 600 frames, no random wait | 0 |
| scroll, 600 frames, WARP | 0 |
| resize, 200 steps (3 px by 2 px each), hardware, four runs | 0, 0, 0, 0 (every frame carried the whole frame; in one run one picture showed the old frame at the new size, both paths together) |
| resize, 200 steps, WARP | 0 |
| control: the marker drawn one step late on purpose, 600 frames | 600 (so the check sees a one-step lag) |

No frame failed to settle within 250 ms in any run. The scrolling figure is the spike's for
the same order (1 of 2400 there): nearly, not exactly, in step. The spike's `DwmFlush`
variant was not built (it held the loop's thread 4 ms at the median).

**Cost (`cost`).** A 2560 x 1440 window drawn whole, back to back, 300 frames per mode after
30 to warm up; milliseconds, median / p95; the loop's thread only. "Over" is the application's
clock from the end of `draw` to the entry of `presented` (softbuffer's present of the whole
window plus the layer work) less the same with no layer shown; "host" is the host's own clock
round its layer work. Two runs.

| mode | over no layer shown | host: key + upload + commit |
|---|---|---|
| no layer shown (present alone: 1.53 / 2.38 and 1.55 / 2.48) | 0 | 0 |
| a clear 300 x 400 slot (keyed, found clear, nothing sent) | +0.25 / +1.20 and +0.39 / +0.50 | 0.075 / 0.13 and 0.075 / 0.11 |
| **a 300 x 400 slot under a scrim and a moving box, all of it sent every frame** | **+0.34 / +0.29 and +0.23 / +0.89** | **0.23 / 0.29 and 0.21 / 0.35** (key 0.07, upload 0.06, commit 0.09) |
| a 1200 x 900 slot under the same | +1.25 / +1.46 and +1.26 / +1.26 | 0.92 / 1.21 and 0.93 / 1.18 (key 0.48, upload 0.33, commit 0.11) |

The differences of the application's clock are small against the present's own run-to-run
spread (its p95 moves by a millisecond between modes); the host's clock is the steadier
figure. At 3840 x 2160 (an oversized window on the same monitor, one run): present alone
3.69 / 4.48; the 300 x 400 overlap +0.26 / +0.30, host 0.25 / 0.33; the 1200 x 900 one
+0.86 / +0.61, host 0.89 / 1.06.

A whole-frame (resize) frame of the 1000 x 760 sync window cost the host 0.52 to 0.61 ms at
the median, 0.98 to 1.17 at p95 (0.45 / 0.59 on WARP). The whole-frame cost at 1440p was not
measured again here; the spike measured +1.9 ms for the same upload.

Keying remembers the last marked pixel and what it became, so a scrim or a shadow over flat
ground costs a comparison a pixel; before that, the 300 x 400 mode cost the host 0.76 ms
(0.58 of it keying) and the 1200 x 900 one 5.8 ms.

**The key (`layers_sheet` and the picture tests).** Over content of the ground's own colour
the keyed picture is the reference exactly (0 channels differ) for a menu with its shadow, a
tooltip, text on the ground, and a dialog with its scrim, in both palettes at scale 1 and
1.5. Over content far from the ground it is not: white content under a dark ground gives a
shadow that is too dark and wide (worst channel off by 202 for the menu, 73 for the dialog)
and loses dark text drawn straight on the ground; a gradient under a mid-grey ground is off
by 34 to 56 at worst, in the shadows and the edge band. Opaque bodies are the same pixels
always. That is why the ground is given per call.

**The resize asked for during a frame.** Before the fix a `Resized` for a
`request_inner_size` made in `App::presented` arrived 5.2 s later (with the probe's next
timer); after it, 0.1 ms later, and the frame at the new size 0.3 ms after the request.

## What was run, and what was not

Run on Windows 11 (26300), one 3440x1440 monitor at 143 Hz, scale 1.0, RTX 4070 Ti SUPER,
WebView2 runtime 158, every window in the background (`MDSHARED_BACKGROUND=1`):

- the unit tests of the model and the picture tests (`cargo test -p mdshared-ui --features
  layers --lib host::layers`), and the sheet `layers_sheet`, whose four pictures were looked at
  by the agent that wrote this, not by a person;
- `examples/layers.rs`: `sync` (scroll and resize, hardware and WARP, and the control),
  `cost`, `demo --shots` (five pictures looked at by the same agent: the menu and the tooltip
  above both slots with their shadows, the scrim over both, light and dark, and the window
  after a rebuild);
- `examples/layers_off.rs`: PASS (layer calls refused, no layer frame, neither library loaded
  after 30 frames).

Not run, not verified:

- **Not seen by a person.** No picture here was judged by the owner.
- **Focus in the foreground.** In the background the host's window never has the keyboard in
  winit's eyes and `has_focus` asks for the foreground window, so `Event::ChildFocus` from
  `register_focus_child` was not observed: the registration succeeded, the thread's focus
  moved into the page and back, and the events are the ones `child_focus.rs` already sends
  for a registered child. Owed by hand: click in the page, see `ChildFocus(Some)` and the
  chrome stay active; press F6 and Escape on a real keyboard (here they were posted to the
  page's focus window as messages); click a menu over the page and see the keyboard come back.
- **A live resize by the window's border**, which runs the system's sizing loop: the resize
  here was `request_inner_size` in steps.
- **A real 4K monitor** (the 4K cost figure is an oversized window on a 1440p monitor), **a
  change of DPI**, **a second monitor**, and a monitor on another adapter.
- **A real lost device.** The rebuild was run through `Cx::rebuild_layers` only; the path that
  finds `GetDeviceRemovedReason` failing was not provoked (that needs a driver reset).
- **A backdrop together with layers** (`Cx::set_backdrop`): the whole-frame path is skipped
  by design, and the slot's own pixels in the window are keyed by the chrome's key; not run.
- `Painter::rbox_a_over_chrome` and `Painter::fade` over a slot: they look at the painter's
  backdrop key, which is not the slot's ground; not tried.
- Overlapping slots, more than two layers at once, a minimized or hidden window with layers,
  `Config::release_when_hidden` with layers: covered by the model's tests only.
- Linux and macOS: the feature was only type-checked there (see the pull request).
- What the system's compositor and the graphics card spend on a layer frame is not in any
  figure here: the costs are of the loop's thread.
