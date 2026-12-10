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
  host keeps no layer state (`Shared::layers` is `None`). Three places still look at that
  `None` and go on: after each present, at each press in the window, and at the end of each
  turn (the reset flag, always false). The layer calls answer `Disabled`. The two system
  libraries are not loaded: `d3d11.dll` and `dcomp.dll` are loaded by name when a window's
  devices are first made (its first `create_layer`, or a `rebuild_layers` asked before
  that), not linked, so the import table of an application that turns the feature on is
  what it was.
- **Three things on screen**, from the back: the window's own pixels (each slot filled with its
  ground colour); the layers' content, on a DirectComposition target below the window's child
  windows; a front surface, on a target above everything, that holds the toolkit's pixels over
  each slot.
- **The key.** `Cx::place_layer(p, id, slot, ground)` fills the slot with `ground` and marks
  it with `frost::mark`. What is drawn over it afterwards is the overlay: opaque pixels go to
  the front surface as they are, blended ones have the ground taken out by `frost::Key` (the
  smallest alpha that gives the drawn pixel over the ground). Opaque means: written by an
  opaque fill, or covered completely by a picture (see "Pictures over a slot" below). Text
  and icons drawn straight on the ground are blended drawing and are keyed. The ground is given with every
  call and may change in any frame (mdmail passes each message's page background); a change
  keys the slot again, in the same frame when the frame draws the whole slot, else in a
  redraw the host asks for itself.
- **Normal frames: variant (a) of the spike.** After the present the host moves the visuals,
  uploads the damage inside each slot and commits, in one composition change. A block with no
  overlay in a slot that is already clear is not uploaded, and a frame that changes nothing a
  layer shows makes no system call for the layers, not even the one that asks after the
  device (`a_frame_that_changes_nothing_a_layer_shows_makes_no_system_call`). "Clear" is a
  fact about a place of the front surface: a slot that moves to where another slot's pixels
  may lie is not clear, so its blocks are written there.
- **A frame at a new size: the spike's P2.** The front surface is resized and given the whole
  frame, slots keyed out, so the window's own pixels are covered while the two paths could be
  seen apart. The first frame at an unchanged size trims the front surface back to the slots.
  "While a resize lasts" is therefore "each frame whose size differs from the last": the host
  does not hear the system's enter and exit of a sizing loop through winit, and does not need
  to. Left out while a backdrop key is in force (the front surface would cover the backdrop).
- **Devices.** One Direct3D 11 device (hardware; WARP when that fails or with
  `Config::layers_software`), one DirectComposition desktop device. The device's state is read
  at every frame that has layer work, and only then: a device lost while the layers rest is
  found by the next frame that changes something a layer shows. A lost device, or a failed
  call in a frame's layer work or in `Cx::remove_layer`, drops every system object. A lost
  device is made again at once, three frames running at most (a device that is lost again as
  soon as it is made would otherwise be made, and the window drawn whole, every frame);
  after any other failure, and after the third, the layers stay down until
  `Cx::rebuild_layers`. Each time the application gets `Event::LayersRebuilt` and attaches
  its content to the new targets. Two calls hand their error to the caller and drop nothing:
  `Cx::create_layer` and `Cx::commit_layers`.
- **Targets outlive the reset until the event.** The event is delivered at the end of the
  turn, after `App::presented` of the frame that found the failure. The host therefore keeps
  a reference of its own to what each handed-out target points at (the inner visual and the
  Direct3D device) from the moment it lets go of the rest until the event's handler has
  returned. Of the three ways to make the `LayerTarget` promise true this was chosen because
  it is the only one that needs nothing of the application: delivering the event first would
  put an application callback in the middle of the frame's bookkeeping (before
  `App::presented`, which every application gets today after everything else), and narrowing
  the doc would leave every application to hold its own references across callbacks, with a
  use after free as the price of forgetting. The targets on the window themselves are not
  kept (a window takes one composition target of each kind), so nothing is shown through a
  kept target.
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
  `PressLost`. The window is kept in a list of its own that nothing but the focus and
  registration bookkeeping reads, so no placement, visibility, cover, reveal or capture code can see it, and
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
that used to stall. The wake flushes the whole buffer, so anything else buffered in that
frame arrives with the `Resized`. Events buffered in a frame that did not change the
window's size (a `Focused` from a `SetFocus` made during a draw) get no wake and still wait
for the next event; nothing in the host makes such a call during a frame.

## Pictures over a slot

`Painter::image` and `Painter::blit_rgba` (a `Picture`) write a pixel's three colour bytes and
leave the fourth, so a fully opaque picture over a marked slot stayed marked: it was keyed
(translucent over the page, gone where it equalled the ground) and a press on it counted as a
press on the content. Now `place_layer` tells the painter the device rectangle it marked, and
a picture pixel that covers its destination completely inside such a rectangle gets alpha
255, as under an opaque fill. A pixel covered in part keeps the mark and is keyed like any
blended drawing.

The fourth byte is read by softbuffer's present (ignored there), by `frost::key_out` (the
backdrop key), by `anim::region` (crossfades), by the over-chrome ink paths and by captures.
The mark is taken off only inside rectangles a `place_layer` call marked in the same painter,
so none of those sees a different byte in a window without layers, or outside the slots of a
window with them: a painter with no slot noted runs the same code as before, and with the
feature off the new code is not compiled
(`a_picture_outside_every_slot_leaves_the_fourth_byte_alone_slots_or_none`). The simpler rule,
that any completely covering picture pixel takes the mark off anywhere, was not taken: it
would also change a frosted window with no layers, where an opaque picture drawn over marked
chrome is keyed out today. That looks like the same defect there, but it is a change to what
existing applications get and is left for its own decision.

Limit: the rectangles live in the painter. A picture drawn over a slot by another painter on
the same bitmap leaves the mark.

## Numbers

All on the machine named below, every window in the background, by `examples/layers.rs`.
The tables are of the tree first committed as `7f83305d`. After the review fixes (the commit
that follows it) one run of each mode was made again; those figures are under "What was run".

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
WebView2 runtime 158, every window in the background (`MDSHARED_BACKGROUND=1`). Two trees
were run: the one committed as `7f83305d`, and the one of the review-fix commit that follows
it (called "the fix tree" here; it was run before it was committed, and nothing was changed
between the runs and the commit but this note).

On the fix tree:

- the unit tests of the model, the runner and the pictures (`cargo test -p mdshared-ui
  --features host,layers --lib host::layers`: 41 pass), and the whole `mdshared-ui` suite with
  every feature and with the defaults;
- the sheet `layers_sheet`. Its four pictures were looked at by the agent that wrote this,
  not by a person. They show what the numbers above say: the keyed picture is the reference
  over content of the ground's colour; over white content under a dark ground the shadows
  are heavy and wide and the second half of "Text on ground" is lost;
- `examples/layers_off.rs`: PASS (layer calls refused as `Disabled`, no layer frame, neither
  library loaded after 30 frames);
- `examples/layers.rs demo --shots`: five pictures, looked at by the same agent. The menu and
  the tooltip are above both slots with their shadows, the scrim dims both, light and dark,
  and both layers show again after a rebuild (one `LayersRebuilt`). One thing to see in the
  dark menu picture: the tooltip's shadow lies over the swap chain's red box and darkens it
  by about half in stepped bands (217 to 108 in the red channel at the tooltip's edge),
  heavier than the same shadow drawn straight over red would be. It is the key's limit named
  above (a shadow keyed off a dark ground over bright content), not a new defect, and it is
  the kind of thing a person should judge;
- `examples/layers.rs sync`, one run each: scroll, hardware, 600 frames: 0 mismatched; scroll,
  WARP: 0; resize, 200 steps, hardware: 0 mismatched, every frame carried the whole frame, one
  picture off its anchor; the control: 600 of 600. Host's layer work at the median 0.14 ms
  (scroll), 0.48 ms (resize);
- `examples/layers.rs cost`, one run at 2560 x 1440: present alone 1.65 / 2.33; clear
  300 x 400 slot, host 0.068 / 0.090, nothing uploaded; 300 x 400 under a scrim, host
  0.22 / 0.29; 1200 x 900, host 0.91 / 1.19. As before the fixes.

On the tree of `7f83305d` only: the four-run series and the no-jitter run of `sync`, the
WARP resize run, the two-run series and the 3840 x 2160 run of `cost`, the measurement of the
resize asked for during a frame, and the type-check of Linux (`cargo clippy --target
x86_64-unknown-linux-gnu` with a stub for `pkg-config`, which the fix tree passed again).
macOS was never built or type-checked by anyone; the pull request's CI is its first build.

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
- **A real lost device, and a real failed call.** The rebuild was run through
  `Cx::rebuild_layers` only. What follows a lost device or a failed call (in a frame and in
  `remove_layer`), the bound on repeated rebuilds and the keeping of retired targets are
  tested against a recording stand-in for the system (`host/layers/run_tests.rs`), not
  against DirectComposition: `GetDeviceRemovedReason` failing was not provoked (that needs a
  driver reset), and whether every DirectComposition call does fail on a lost device was
  not observed.
- **A picture over a slot on screen.** That an opaque picture takes the mark off is tested on
  the frame's bytes; no example draws a picture over a slot, so it was not seen composed.
- **A backdrop together with layers** (`Cx::set_backdrop`): the whole-frame path is skipped
  by design, and the slot's own pixels in the window are keyed by the chrome's key; not run.
- `Painter::rbox_a_over_chrome` and `Painter::fade` over a slot: they look at the painter's
  backdrop key, which is not the slot's ground; not tried.
- Overlapping slots, more than two layers at once, a minimized or hidden window with layers,
  `Config::release_when_hidden` with layers: covered by the model's tests only.
- Linux: the feature was only type-checked there (clippy, cross). macOS: not even that.
- What the system's compositor and the graphics card spend on a layer frame is not in any
  figure here: the costs are of the loop's thread.
