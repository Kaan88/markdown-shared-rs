# Composition layers, the core (J1)

`mdshared-ui`, feature `layers` (off by default; it turns `host` on). Windows, and macOS (see
"macOS" below, added on `feat/layers-macos`); Linux takes the same calls by its own route
([j1-layers-linux.md](j1-layers-linux.md)).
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
- **The alpha.** `Cx::place_layer(p, id, slot, ground)` fills the slot with `ground` at
  alpha 0. What is drawn over it afterwards is the overlay, and the painter keeps its true
  alpha in the pixel's fourth byte: 255 under an opaque fill, raised by what it covers under
  every blended draw. The colour bytes stay the drawing over the ground. For the front
  surface the host takes `(1 - alpha) * ground` out again. See "True alpha over a slot"
  below; the first cut recovered the smallest alpha from the flattened colour instead, which
  was replaced. The ground is given with every call and may change in any frame (mdmail
  passes each message's page background); a change draws the slot again, in the same frame
  when the frame draws the whole slot, else in a redraw the host asks for itself.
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
Event::LayerPress { layer: LayerId, x: f32, y: f32, button: Button }
                                            // #[cfg(feature = "layers")], sent on macOS only
// added with the Linux route (j1-layers-linux.md), answered on all three systems:
impl<M> Cx<'_, M> {
    pub fn layer_at(&self, x: f32, y: f32) -> Option<(LayerId, f32, f32)>;
    pub fn layer_open_at(&self, x: f32, y: f32) -> Option<(LayerId, f32, f32)>;
    pub fn layer_capabilities(&self) -> LayerCapabilities;
}
#[non_exhaustive] pub struct LayerCapabilities { pub embedding: bool, pub pixels: bool, pub system: bool }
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

## True alpha over a slot

The first cut (`7f83305d`, `959ffc62`) marked a slot with `frost::mark` and, for the front
surface, recovered from each blended pixel the smallest alpha that gives its colour over the
ground. That is exact only for black or white ink. A translucent mid-grey fill, a coloured
antialiased edge and subpixel text came out wrong over content far from the ground, and a
soft shadow, which is ten blends of alpha 0.024 that each lose a whole level on a dark
ground, came out at twice its weight in stepped bands (seen in the demo's dark menu: the
tooltip's shadow took a red box from 217 to 108, where the same shadow drawn over red gives
about 170).

Now the alpha is carried, not recovered. Every painter the host makes for a window with
layers is "layered" (`Painter::layered`; `host::layers::layer_painter`, while no backdrop key
is in force), and so is a painter that placed a slot: every blend that does not cover a pixel
completely raises the pixel's fourth byte, `a + (1 - a) * old`, unless the pixel is opaque
already or frosted chrome. The colour bytes are the drawing over the ground, so the frame is
still what the window shows and the present path is untouched. The upload computes
`colour - (1 - alpha) * ground`, held to the alpha (`host::layers::lifted`).

**One rule for every pixel of a layered painter.** Colour and alpha must not drift apart over
blends laid on one another: the lift holds the light to 0 and to the alpha, so a colour that
fell behind its alpha is cut. The plain blend cuts the colour down (`>> 8`) while the alpha is
rounded; four black fills at 25/256 over a white slot gave colour 167 and alpha 85, which says
the ground contributes 170, and the layer showed 170 where the frame held 167. Now a layered
painter rounds colour and alpha to the nearest level in every flat blend (`span`, the path
mask), and its ten-box shadow is one blend of the boxes' joint cover, worked out before
anything is skipped (a faint shadow whose boxes each round to nothing alone was dropped whole).
Both hold on every pixel of the painter, over a slot or beside it, opaque or not: were they
used over a slot only, a shadow or a stack of translucent fills crossing the slot's edge over
the same ground stepped there, by 3 to 4 levels on light grounds, 2 on the dark palette's pane
and 6 on a near-black blue (`a_shadow_and_stacked_fills_cross_a_slot_s_edge_without_a_step`,
which failed so; now at most 1 level, no pixel more). And they hold for the whole window, not
for the painter that happened to place a slot: a frame or a damaged piece whose clip misses
the slot would otherwise draw the old shadow next to the new one from an earlier frame.

- **Where it is done.** `span` (fills, boxes, frames, gradients, columns, lines), the path
  mask (`fill_path`, `stroke_path`, `ring`, `arc`, hatches, dashes), the icon mask, the soft
  shadow, pictures (`image`, `blit_rgba`), `blit`, and text, which the painter now hands to
  the text engine in one place (`Painter::lay`) with the engine's over-chrome ink (new in
  `mdshared-text`: `draw_layout_clipped_tinted_over_chrome`). Snapshots and `fade` mix whole
  pixels, alpha included: right for a fade in place over the same ground; not for
  `slide_fade`, `push` or a page switch that moves pixels across a slot's edge, or for a
  snapshot taken before a ground change, whose alpha belongs to another place or ground
  (not tested; a stated limit).
- **The audit** (`gfx/layered_tests.rs`). Each of the 47 drawing calls of the painter (public,
  and the crate-internal ones) is drawn over a slot on a black and on a white ground, at scale
  1 and 1.5. Every pixel must have the same alpha on both, no colour above its alpha (the
  additive-glow signature), and an alpha within one level of the cover the two grounds show;
  stacks of draws (fills, a shadow, text, a hover) within two. Three scans read every source
  file of the crate from disk when they run, so a file added later is read too: every `pub`
  function (any `pub(...)`, `const`, `unsafe`) of an `impl` block of the painter and every
  function of a trait's `impl ... for Painter` must be driven or named as drawing nothing;
  every function anywhere in the crate that takes `&mut Bitmap` must be named with the reason
  it may write outside the rule (17: the snapshots of `anim::region` and `anim::page`, the
  backdrop's `frost`, the host's frame, the slot itself, the terminal view's glyphs); and every
  call of the text engine's drawing (`engine.draw_...`, however the lines break) must be in
  `Painter::lay`, in `gfx/ink.rs`'s scratch bitmap or in the terminal view. Not seen by them: a
  write through the painter's public `bmp` field, or into a slice of its pixels, by code that
  holds a painter.
- **Not covered by the audit:** drawing over a slot that does not go through the painter the
  slot was placed with: a second `Painter` made by hand on the same bitmap, a direct write to
  `Painter::bmp`, `mdshared_text::Bitmap`'s own `rrect`, `line` and `image`, the document
  renderer (`mdshared-md-render`) and the terminal view (its own engine calls). Their opaque
  pixels are fine when they write alpha 255; their blended pixels over open ground are lost.
  The widgets (`menu`, `overlay`, and the rest) draw through the painter; two of them, a menu
  and a dialog, are in the picture tests, the others were not each driven.
- **The shadow.** In a window with layers a shadow is one blend of the ten boxes' joint
  cover, rounded once, on every pixel. This is the reference the owner chose: the ideal
  shadow, not the ten truncating blends. Its price is that the shadow of a window with layers
  is not the shadow of the same window without them. Measured by `layers_weight_sheet` (a
  menu, a tooltip and a dialog's card; the darkening summed over a band beside each, the
  same at scale 1 and 1.5): on the light palette's pane `#f3f3f3` 116 to 118% of the old
  weight (deepest pixel 23 levels against 20); on the dark palette's pane `#262626` 76 to 86%
  (deepest 8 against 10 by a menu, 14 against 20 by a dialog, which draws its shadow twice);
  on a near-black blue `#141a24` 55 to 62%. The old shadow takes about one level off a dark
  channel per box whatever the channel's value, so on near-black grounds it was far heavier
  than its alpha says (and bluer); the light one lost its alpha's fraction (0.010 cut to
  2/256). The strength (`shadow_with`'s `k`) at which the new shadow of one box weighs what
  the old one did at 1 (summed darkening below and beside the box, and its deepest pixel,
  measured in steps of 0.05 to 0.25): about 0.82 on `#f3f3f3`, 1.25 on the dark pane
  `#262626`, 1.5 on the dark page `#202020` and 1.75 on `#141a24`. No one strength matches
  the old shadow, because its weight came from rounding, not from its alpha. So the rule was
  switched, not matched; looked at side by side (`layers-weight-*.png`), the new shadow on
  the light pane is a shade heavier, on the dark palette's pane a little lighter and clearly
  there, and on `#141a24` faint: the old one was a near-black halo, the new one is the even
  soft shadow the alpha says, and a menu there lifts off the page mostly by its border. Only
  an application's own `shadow_with` calls can be drawn heavier today; the widgets' shadows
  use strength 1, and `set_shadow_scale` is held to at most 1. Whether the widgets' shadow
  should be heavier on near-black grounds in a window with layers was put to the owner
  (2026-12-10): keep the lighter look, so widget shadows stay at strength 1.
- **Text.** On a slot's open ground text and icons are laid with one coverage for the three
  channels, because the front surface has one alpha for a pixel. Measured with
  `layers_text_sheet` (two lines, 13 and 11 px, light and dark, scale 1 and 1.5): the ink's
  weight on the slot is 100.0 to 100.1% of the same text beside the slot (asserted within 2%
  by `text_on_a_slot_s_open_ground_weighs_what_it_weighs_beside_the_slot`), and the coloured
  fringe pixels go from about 1000 (1700 at scale 1.5) to none. So no change of weight, and
  a change of colour at the edges: enlarged four times the text beside the slot shows the
  red and blue fringes of the subpixel masks and the text on the slot is neutral grey. Text
  on anything opaque over a slot (a menu, a tooltip, a dialog) is the ordinary subpixel text.
- **Acceptance** (`over_content_far_from_the_ground_the_layers_show_what_drawing_over_the_content_would`).
  A shadow at two strengths, a translucent mid-grey fill, blended and opaque rounded boxes, a
  ring, a filled path, an icon and text, and a whole menu and dialog, over saturated red,
  white and a gradient under a dark ground and over near-black and a gradient under a light
  one, at scale 1 and 1.5: the layers' picture is within two levels of the same drawing made
  straight over the content by a layered painter. That reference goes through the layered
  painter on both sides, so it proves the lift and the composition, not the painter's rules.
  An independent one: `stacked_draws_over_a_slot_are_what_straight_alpha_compositing_gives`
  draws four stacks (four black fills at 25/256; fill, fill, shadow, text, hover; a scrim, a
  menu's fill and two hover states; two light shadows, dark text and a hover) over five
  grounds and checks each pixel where every draw covers fully (text with its own coverage)
  against straight alpha compositing in floating point done in the test: the frame's colour
  and alpha within 1.75 levels (1.50 measured; the painter before this pass was 2.77 off),
  the layers' picture over content of five greys within 2.5 (2.30 measured; was 3.01), and
  over content of the ground's colour the frame's own pixel within one level (no lift cut).
- **Nothing else moves.** A painter that is not layered runs the code it ran, and a window
  without layers makes none. `a_painter_with_no_slot_writes_every_byte_the_base_wrote` drives
  every one of the 47 calls at scale 1 and 1.5 (and the three shadows at the shadow scale 0.6
  too: 100 cases) over a bitmap whose fourth byte runs through 0, 77, the chrome's mark and 255,
  and compares a hash of the whole BGRA buffer with the one `959ffc62` gave (Windows only: the
  fonts are the system's). PNGs drop the fourth byte; this does not. Every specimen picture the
  ignored tests write was rendered at `959ffc62` and at this change (every ignored test of
  `mdshared-ui` with every feature, release): 594 files at `959ffc62`, 620 here, the 594 in
  both compared by their decoded pixels, 590 identical; the four that differ are the layers'
  own sheets (`layers-key-*`), and the 26 new ones are this change's sheets (`layers-edge-*`,
  `layers-weight-*`, `layers-text-*`). The one ignored test that fails,
  `gfx::italic_tests::upright_dump`, fails at `959ffc62` too.
- **The painter's cost.** `gfx::layered_tests::painter_cost` (ignored, release, run alone)
  times each of the 47 calls at scale 1.5, a painter not layered and a layered one; the same
  measurement was run at `959ffc62`, three runs each, alternating, best of three per call. Not
  layered (every window without layers): 2173 us for the 47 at `959ffc62`, 2186 here (+0.6%,
  within the run-to-run spread). Layered: 3022 us, +39%, nearly all of it the ten-box shadow,
  whose joint cover is worked out in floating point on every pixel: `shadow` 275 against 516
  us, `shadow_under_frame` 209 against 318, `fade` (which draws a shadow) 445 against 669;
  translucent boxes 10 to 20% more; the path mask, text, pictures and `blit_rgba` within the
  spread. So a window with layers pays about a quarter of a millisecond more each time it
  draws the shadow of a 110 x 70 box at scale 1.5, and more for a larger one.
- **The opaque picture rule of `959ffc62`** (take the mark off inside noted rectangles) is
  gone: a picture raises the alpha like every other draw. Its limit stays in another form:
  it must be drawn by the painter the slot was placed with.
- **A backdrop key together with layers** is refused: while a backdrop key is in force
  `Cx::place_layer` draws nothing, hides the layer and answers `LayerError::Backdrop`, and the
  host's painters are not layered (the window draws as one without layers). The slot's pixels
  would reach the window with an alpha below 255, which a window with a backdrop shows as
  light added to the backdrop. Not run with a backdrop on screen; the refusal is read, not
  driven by a test (`Cx` needs a window).

## Numbers

All on the machine named below, every window in the background, by `examples/layers.rs`.
The figures of the key (the paragraph "The key" below, and the sheet's description under
"What was run") are of the first cut and no longer hold: see "True alpha over a slot".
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
macOS was not built or type-checked on this tree; see "macOS" for the port and what was run
there.

On the tree of the true-alpha change (`feat/layers-overlay-alpha`), same machine, later:

- the whole `mdshared-ui` suite with every feature (4246 pass) and with the defaults (3575,
  as before), and every ignored sheet (see "Nothing else moves");
- `layers_sheet` and `layers_text_sheet`, looked at by the agent: over content far from the
  ground the two columns now agree (worst channel off by 2, was 202);
- `layers demo --shots`, five pictures looked at: in the dark menu the tooltip's shadow lies
  over the red box as an even soft darkening, no bands; `layers_off`: PASS;
- `layers cost 1280x800`, this change against `959ffc62` built in a second worktree and run
  one after the other: present alone 0.31 against 0.28 ms (no code of the present changed);
  host's layer work for a clear 300 x 400 slot 0.042 against 0.046, under a scrim 0.17
  against 0.14, 1200 x 900 under a scrim 0.62 against 0.60. Within the run-to-run spread;
- **`layers sync` is not at 0 in this session, on either tree.** Scroll, 600 frames, three
  runs each, alternating: `959ffc62` 108, 72, 108 mismatched; this change 86, 94, 107. WARP:
  115 against 72. Each is one picture a frame with the two paths one step apart, in both
  directions. Earlier the same day `959ffc62` gave 0 on this machine; what changed on the
  machine is not known (other builds were running). So this change is not shown to make it
  worse, and the claim "nearly in step" above rests on the earlier runs only. Run again by the
  coordinator with the display awake (eight runs of 600 frames each): `959ffc62` 3 of 4800,
  `2e2ad269` 7 of 4800, under build load; within what these counts can tell apart. The
  example now prints the capture's cadence and calls a run INVALID when no two pictures came
  closer than one and a half refresh periods (a display asleep).

After the review of `2e2ad269` (one blend rule for the whole window, the backdrop refusal),
same machine, other builds running throughout:

- the `mdshared-ui` lib suite with every feature and with the defaults, `mdshared-text`, the
  `layers` example's tests and every ignored sheet (counts in the pull request's report; the
  sheets in "Nothing else moves"); the four new tests of findings 1, 2 and 4 were run against
  `2e2ad269` and failed there (stacks 2.77 levels off in colour, 3.01 shown over content; the
  faint shadow's alpha 0 inside every box; the edge stepped by 4 levels on the light grounds,
  2 on `#262626`, 6 on `#141a24`); here the stacks are 1.50 and 2.30 off and the edge at most
  1 level, no pixel more;
- `layers_edge_sheet` and `layers_weight_sheet` looked at by the agent: the four-times crops
  across the slot's edge show no step, the difference panel is black; the weight sheets as
  described under "The shadow";
- `layers demo --shots`, five pictures looked at (the menu's shadow enlarged and
  contrast-stretched over both slots and the gap): smooth, no bands, halos or steps;
  `layers_off`: PASS;
- `layers cost 1280x800`, this change against `2e2ad269`, two runs each, alternating: the
  machine was loaded and one run of each was two to three times slower throughout; the
  quiet runs give present alone 0.33 against 0.35 ms, the host's layer work for a clear
  300 x 400 slot 0.043 against 0.050, under a scrim 0.19 against 0.30, 1200 x 900 under a
  scrim 1.30 against 1.33. The host's layer work is the same code; no change is shown.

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
- **A backdrop together with layers** (`Cx::set_backdrop`): refused (`LayerError::Backdrop`);
  not run.
- `Painter::rbox_a_over_chrome` and `Painter::fade` over a slot: they look at the painter's
  backdrop key, which is not the slot's ground; not tried.
- Overlapping slots, more than two layers at once, a minimized or hidden window with layers,
  `Config::release_when_hidden` with layers: covered by the model's tests only.
- Linux: the feature was only type-checked there (clippy, cross). macOS: see "macOS" below.
- What the system's compositor and the graphics card spend on a layer frame is not in any
  figure here: the costs are of the loop's thread.

## macOS

Added on `feat/layers-macos`, on top of `feat/layers-overlay-alpha`. The public API is the same
on both systems: `Config::layers`, `Cx::create_layer`, `place_layer`, `hide_layer`,
`remove_layer`, `layer_target`, `commit_layers`, `rebuild_layers`, `last_layer_frame`,
`Event::LayersRebuilt`, `Cx::register_focus_child` and `Event::ChildFocus`. The model
(`Slots`, `Plan`, `keyed`, `lifted`, `open_at`) and the runner (`layers/run.rs`, `Books`) are
the Windows ones, unchanged but for the system's error type, which is now each platform's own
(`platform::layers::{Error, Result}`); the system side is `platform/layers_appkit.rs`.

**What is on screen.** From the back: softbuffer's sublayer of winit's view, with the frame as
always; each layer's two views, subviews of winit's view whose backing layers sit at
`zPosition` 1 (so above softbuffer's sublayer whatever order AppKit keeps the sublayers in), a
later layer above an earlier one; and the front, a plain Core Animation layer added to winit's
view's layer at `zPosition` 2. The outer view is the host's: its frame is the slot (device px
over the window's backing scale, so the edges land on device pixels), it clips its subviews
(`clipsToBounds`, `masksToBounds`) and is hidden while the layer is. The inner view fills it
with an autoresizing mask, and `LayerTarget::visual` is that inner view's `NSView*` (not
retained for the caller); `device` is null and `software` false. Content put in the inner view
with an autoresizing mask of width and height follows every move and resize of the slot by
itself, so the application has no bounds to keep.

**The front.** Core Animation replaces a layer's picture whole, so the front's pixels are kept
in memory at the window's size (`Front`): the planned blocks are written there (the same
`keyed` pixels as on Windows: premultiplied, the ground taken out by the alpha), a trim clears
everything outside the kept slots, and a commit makes one `CGImage` (device RGB, as softbuffer's
own) of the smallest rectangle that still holds a pixel and sets it as the front's contents at
that rectangle. A frame that changes nothing a layer shows makes no call, as on Windows. Its
cost was not measured: a commit copies the extent (about the slots' area, 1.1 MB for a
600 x 450 px slot) into a new picture.

**One transaction.** In a window with layers the host opens a Core Animation transaction
(implicit animations off) before the frame's draw and commits it after the layers' work. The
application's draw, softbuffer's present (whose own `begin`/`commit` nests inside it) and the
slots' frames and the front's picture are one change on screen. A frame at a new size therefore
needs no whole frame on the front: the host passes `whole_ok = false` on macOS, so the front
stays the slots' size during a resize. Without `Config::layers` no transaction is opened and the
frame is presented exactly as before.

**Presses.** A view inside a slot takes every press AppKit sends there, including one on a
menu the toolkit draws over the page. The outer view (`MdsharedLayerSlot`, an `NSView`
subclass) answers `hitTest:` with nothing where the front holds a pixel of the toolkit's
(alpha above 0), so the press goes on to winit's view, and asks `NSView`'s own hit test
everywhere else, so a press on the open page reaches the page. The front's pixels are the ones
last committed. The compositor adds a mouse-moved tracking area to winit's view, so the host
sees the pointer over the page while the page holds the keyboard (as the AppKit child
registration does).

**A press the page took: `Event::LayerPress { layer, x, y, button }`** (added after review,
feature `layers`; the `Event` enum is `#[non_exhaustive]`, so this adds and breaks nothing).
On macOS a press on the open page goes straight to the page, so without it neither winit nor
the application would hear of it, and a toolkit menu or dropdown open beside the slot could not
close on a click into the page. With the first layer the host installs a local event monitor
(`SlotInput`): AppKit calls it with each mouse-down before it sends the event on; where AppKit's
hit test leads into a slot's target view, the host is told (through its proxy) and the
application gets `LayerPress` with the layer, the place in logical px and the button (left,
right, middle, back, forward; AppKit's other buttons are not told). It arrives just after
AppKit handed the press to the page (the host is woken for it): the page has it whatever the
application does, and no `Press` or `Release` is sent for it. A press on the
toolkit's pixels over a slot stays an ordinary `Press`. Windows sends no `LayerPress`: there
every press in the window is a `Press` and the application forwards it to the WebView2 itself,
so it hears every press already; an event for symmetry would only repeat `Press` (not added).

**Hover and the cursor under a toolkit overlay.** WebKit's own tracking areas take mouse moves
by place, not by AppKit's hit test, so a page under a menu drawn over it would hover and set its
cursor. The same monitor sends a mouse move over a toolkit pixel on a slot to winit's view and
drops it for everyone else. When the pointer comes onto such a pixel from the page, whatever
hears the moves of each view the application put straight into the slot's target is first sent
one move far outside it, so its hover ends: the owner of each of the view's tracking areas that
asks for moves and has a `mouseMoved:` of its own (WebKit's `WKWebView` takes its moves through
such an owner object, not in the view itself; a plain view's or `NSResponder`'s `mouseMoved:`
would hand the move up the responder chain to winit's view, so it is not sent there). Then
winit's view's cursor rectangles are invalidated, so its cursor comes back. Moves over the open page pass as before. WebKit ignores a
move outside a web view that holds the keyboard, so a page that has the keyboard keeps its
hover under a menu until the pointer comes back onto it (a press on the toolkit, which opens
most menus, takes the keyboard back first).

**Two small fixes after review.** A commit whose picture could not be made leaves the front
marked as changed, so the next commit (the next frame's, or the application's
`commit_layers`) tries it again; before, the change was forgotten and a direct `commit_layers`
did nothing the second time. And a copy of a rectangle out of a whole bitmap (`upload_bytes`,
which nothing calls on macOS today: a frame there never carries the whole bitmap) now copies
from the rectangle's first pixel to its last, not to the end of the bitmap.

**Capabilities and the open ground** (after `main` brought the Linux route, which added
`Cx::layer_capabilities`, `layer_at` and `layer_open_at` with all-false and `None` answers for
macOS). With `Config::layers(true)` macOS now answers `LayerCapabilities { embedding: true,
system: true, pixels: false }`: the content is an `NSView` shown by the system's compositor,
attached to `LayerTarget::visual`, as on Windows. `layer_at` answers by the slot as on the
other two. `layer_open_at` answers from the open-ground record (`Slots::note_open`) that the
runner shared by Windows and macOS keeps for every block it keys for the front, so on macOS the
same frame pixels that become the front (and that the slot's hit test reads to send a press to
winit's view or to the page) say where the ground is open. Without `Config::layers` all three
answer as before (all false, `None`). Tested by
`the_open_ground_of_a_slot_is_where_the_presented_frame_drew_nothing_over_it` (the runner, on
Windows and macOS) and by `layers_appkit`'s self-check on a real window.

**Focus.** `Cx::register_focus_child` takes, on macOS with `Config::layers`, an AppKit handle
whose view is a layer's target; any other view is `ChildError::InvalidWindow` (a raw pointer to
a view the host does not hold has no lifetime to trust), and without `Config::layers` macOS
answers `Unsupported` as before. The registered view has the keyboard while the key window's
first responder is it or a view inside it (the `WKWebView` and WebKit's own subviews): the host
reports `ChildFocus(Some(id))` and, when the keyboard comes back, `ChildFocus(None)`, with no
`Focus(false)`. A run-loop observer wakes the host when the first responder changes (the one the
AppKit child registration uses, here without its tracking area). Unregister the id before the
layer is removed or rebuilt and register the new target after `LayersRebuilt`.

**Rebuild and loss.** Nothing is lost on macOS: `lost()` is false, so a rebuild happens only
when the application asks (`rebuild_layers`). It goes as on Windows: the old views leave the
window, the inner views the application was handed are kept alive until `LayersRebuilt` has
been handled, and the application moves its content into the new targets then.

**Not done.** A corner radius for a slot: there is none on Windows either, and the API has no
place for it; rounded corners are drawn by the toolkit over the slot's corners and show above
the content like any other overlay. `Config::layers_software` means nothing on macOS. A
backdrop key never arises on macOS (no backdrop there).

**Example.** `examples/layers_appkit.rs` (macOS only): a `WKWebView` (made with `objc2-web-kit`,
the version wry already brings in, a development dependency) and a plain coloured view in two
layers, under a blue box with its shadow that crosses both and a black scrim at alpha 0.5 over
the coloured one. Without arguments it checks itself and ends with `RESULT PASS` or `RESULT
FAIL`; `--hold SECONDS [--animate] [--resize] [--shots DIR]` shows it for looking at, sliding the
coloured slot or resizing the window, and writes eight pictures of its own window (a process may
read its own windows without the right to record the screen).

### What was run on macOS, and what was not

On a MacBook Air (Apple silicon, macOS 27.2.1, Retina, scale 2), the owner logged in at the
console, the example started over ssh:

- `layers_appkit`'s self-check: `RESULT PASS`, 40 checks. In four states (first frame; after
  the coloured slot moved 60 px over 30 frames; after the window grew by 120 x 80 points with
  `request_inner_size`; after `rebuild_layers` and the content moved to the new targets): both
  slot views lie exactly on their slots and show; a press on the box over the page reaches
  winit's view, one on the open page the `WKWebView`, one on the open coloured view that view;
  the box over the page is the same colour as the box beside it (the front against the
  window's own pixels, read back from the window server: equal); the open page and the open
  coloured view are the colour of the same sRGB colour shown in a plain subview outside the
  layers (equal; the capture goes through the display's profile, so the page reads `#68b096`
  for `#38a482`, and so does the reference); the scrim over the coloured view is half its light
  within 12 levels (measured 2 to 12 levels above half in the three channels; the two
  colour conversions of the capture). The
  web view made first responder gave `ChildFocus(Some(id))`, and winit's view made first
  responder again `ChildFocus(None)`. A removed layer's view left the window and a press there
  reached winit's view.
- `--hold 5 --shots`, still, `--animate` and `--resize`: 24 pictures of the example's own
  window, looked at by the agent that wrote this (not by a person): the box and its shadow over
  the page, the gap and the coloured view, the scrim over the coloured view, no white or
  unpainted band at any edge. In each of the 24 the scrim (the front) and the coloured view
  (the slot) were measured: their left and right edges are the same pixel columns and the scrim
  starts on the row after the view's last open row, while the slot slides (8 pictures, x from
  742 to 836) and while the window resizes (8 pictures, the slot's bottom edge between rows 761 and 975).
  The pictures were taken between frames, a quarter of a second apart: they show that each
  committed state is consistent, not that every composed frame was.
- The front's model (`platform::layers::tests`, five tests of writing, trimming, resizing and
  reading back) and the runner's tests (`host::layers::run::tests`, now built on macOS too).
- After the review (`Event::LayerPress`, moves under the toolkit's pixels, the retried commit,
  the bounded copy): clippy with every feature, clean; the self-check, `RESULT PASS`, 43 checks,
  3 skipped. New: a left click posted to the application's queue on the open page gave one
  `LayerPress` for the page's layer at the click's place (200, 220) and no `Press`; one on the
  box over the page gave one `Press` and no `LayerPress`. The two hover checks said SKIP: on
  that Mac the window is never the key window (the example is started over ssh and cannot
  activate itself), and there posted moves do not hover the page at all, so whether the page
  under the box loses its hover, and whether the cursor comes back, was not seen.
- After `main` (the Linux route) was merged in: clippy with every feature and with `host`
  alone, clean; `platform::layers` and `host::layers` tests (debug), 72 passed; the self-check,
  `RESULT PASS`, 60 checks, 3 skipped (focus and the two hover checks, as before). New among
  them: `layer_capabilities` is `embedding: true, system: true, pixels: false`, and in all
  four states `layer_open_at` names the page's layer at the open page and the plain view's at
  its open part (at the right place inside each slot) and nothing under the box or on the
  window's own ground.
- **Found, not caused by this work:** on that Mac the page in its layer turns dark grey
  (`#1e1e1e`) between 3.0 and 3.75 s after the example starts, with no input at all, in hold
  mode too, and the same at the branch's head before the review fixes (`bacd9228`). The window
  stays visible (`occlusionState` visible), not key, its application not active; the coloured
  plain view and the front are unaffected. The self-check reads every colour before then, so
  it passes. Why was not found: WebKit throttling the page of an application that is never
  active is a guess, not a finding. It needs a look by a person at a Mac, with the window
  active.

Not run on macOS:

- **A border drag** (the system's live resize). The resize was `request_inner_size` in steps.
- **Typing in the page and a real click.** Focus was moved with `makeFirstResponder`, as a
  click does; the clicks and moves were posted to the application's own queue, not made by a
  person or the window server, and no key was posted.
- **Hover and the cursor under the box** (above), and a menu beside the slot actually closing
  on a `LayerPress` (the example has no menu; it checks the event only).
- **Another scale**, a second monitor, a scale change while shown; an Intel Mac.
- **The cost** of a frame with layers (nothing was measured), and memory: the front keeps a
  window-sized buffer (about 23 MB at 2940 x 1912 px).
- **A person's look.** Not seen by a person.
