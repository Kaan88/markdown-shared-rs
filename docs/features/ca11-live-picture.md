# A picture that changes every frame (`mdshared_ui::live_picture`, 2026-12-09, `feat/ca11-frame-picture`, roadmap CA11)

An application that draws a 3D view offscreen and reads every animated frame back into memory
(Sprawl's disk map, a video preview, a camera) has to show those pixels like any picture, with
toolkit-drawn things over them. `Picture` is the wrong tool: it prepares its source once (a
rescale, corners folded into alpha, straight RGBA) and a frame that is new on every tick would
be prepared on every tick. `live_picture` prepares nothing.

- **What it is.** `LivePicture` is three settings said once and kept by the caller (`Copy`, no
  pixels): the `Format`, the `Fit` and a corner radius. `Frame<'a>` lends the pixels for one
  call: BGRA bytes, top-down, a width, a height and a stride in bytes. `LivePicture::draw(p,
  frame, dst) -> bool` writes them into the painter's bitmap and says whether any pixel was
  written (`false` too when the clip holds only cut-away corner pixels). `device_size(dst, scale)` gives the size in device px the rectangle will be placed
  at (the painter's own rounding, checked against `Painter::dev_rect` on 4,000 random
  rectangles), so the application can size its render target before the first draw.
- **One write, no second copy.** When the frame has the rectangle's device size, is opaque and
  the corners are square, each row is copied with `copy_from_slice` and its fourth bytes are
  then set to 255: each source pixel in view is read once and the drawn area holds exactly the
  frame's bytes. A stretched frame reads some source pixels more than once or not at all; a
  premultiplied frame and the corner pixels of a rounded one read the bitmap as well. Nothing is allocated,
  nothing is kept between calls, no pass runs over the source beforehand. The stride is there
  so the caller can lend the memory a mapped Direct3D staging texture gives (`RowPitch` may be
  more than `width * 4`) without first copying it into a tight buffer: the only copy of the
  pixels on the application's side of the window is then mapped memory to the window's bitmap.
- **Why the caller's frame is not the destination.** Two ways to save even that one write were
  looked at and left. (1) Letting the application write into the bitmap's rows itself: a
  readback cannot be aimed at caller memory (Direct3D's `Map` returns its own pointer), so the
  copy only moves into the application, and the bitmap's pixels would be exposed half-drawn.
  (2) Presenting the caller's buffer as the window's own: the picture has other drawing over
  it, and the host presents one bitmap for the whole window, so this is a second surface and a
  compositing step, which is roadmap CA1 to CA3, not a picture.
- **Alpha.** `Format::Opaque` (the default, the case that matters) ignores the frame's fourth
  byte and writes 255 into the bitmap's, as every opaque shape of the painter does, except at
  pixels only partly covered by a rounded corner, which are blended and keep the bitmap's
  fourth byte, as `Painter::image` does. It is not
  copied as it is because the bitmap's fourth byte is not free: the frosted chrome marks its
  pixels with the value 254 (`frost::MARK`), and a frame whose padding byte happened to be 254
  would be keyed out as chrome. `Format::Premultiplied` lays each pixel over what is there
  (`source + destination * (255 - alpha) / 255`, rounded, stopped at 255) and leaves the
  bitmap's fourth byte; it reads the destination for every pixel and costs about three to four
  times the opaque copy (table below). There is no straight-alpha format: a render target is
  premultiplied or opaque.
- **A frame of the wrong size.** `Fit::Clip` (the default): laid at the rectangle's top-left
  pixel for pixel, cut at its right and bottom edges; where the frame is smaller, the rest of
  the rectangle is not touched and the caller paints it first if it may show. This is right
  while a window is resized and the frame is a step behind. `Fit::Stretch`: stretched or
  squeezed with nearest-neighbour sampling, device pixel `i` of `n` taking source pixel
  `floor((2 i + 1) * source / (2 n))`; the walk uses a whole step and a remainder, so there is
  no division per pixel, and it is tested against the formula. Smooth scaling is deliberately
  not here (`Painter::image` has it).
- **Clip, offset, corners.** The painter's clip and offset apply as to every shape, so a
  redraw clipped to part of the picture copies only that part. A corner radius blends only the
  pixels in the four corner squares, with the coverage `Painter::image` and `rbox` use
  (`corner_cover`, now `pub(crate)`); every other pixel is still copied, and the measured cost
  of a radius is nil. The rectangle is placed as `Painter::dev_rect` places it, but its edges
  are added to the painter's offset in 64 bits and held to the `i32` range, so a huge finite
  rectangle under an offset cannot overflow (`dev_rect` itself is unchanged).
- **Partial repaint needed nothing new.** The window host already has it: `Cx::request_redraw(
  rect)` for the picture's rectangle makes a frame whose painter is clipped to that rectangle,
  and on a steady tick (the window's buffer is the one presented last, buffer age 1) the host
  copies and presents only that rectangle (`present_with_damage`); after a resize or with a
  buffer of another age it presents the whole window. The
  application's `draw` copies the frame and then draws again whatever lies over it. An
  application with its own loop does the same with `Painter::clip` and softbuffer's damage.
  The example's ticks never draw its title row. The host hands the damage over rounded
  outwards to whole device px, in logical px; at a scale where the title row is not a whole
  number of device px (40 logical px at 4/3, a Wayland fractional scale; never at Windows'
  25 % steps) the damage's top is not the title row's logical edge, so the example asks for
  the picture's rectangle from its first device row and compares the two in device px.
- **Premultiplied or rounded, the page first.** Such a picture is laid over what the bitmap
  holds, so the example fills the page under it on every tick (inside the timed `copy`);
  a square opaque picture replaces every pixel it covers and skips the fill.
- **Nonsense in, nothing out.** A zero side, a buffer shorter than `stride * (height - 1) +
  width * 4`, a stride under `width * 4`, sizes whose byte count overflows, a rectangle or
  scale that is NaN, infinite, empty or negative, a bitmap whose buffer is shorter than its
  size: `draw` writes nothing and answers `false`. A huge finite rectangle draws what the
  bitmap holds of it. An infinite or NaN radius rounds to half the smaller side, as in
  `Painter::image`.
- **New public API:** `live_picture::{LivePicture, Frame, Format, Fit, device_size}`;
  `LivePicture::{new, fit, radius, draw}` and `Default`; `Frame::{new, with_stride, size,
  usable}`. `Format` and `Fit` are `non_exhaustive`. No existing signature, public field or
  drawing changed; nothing is drawn unless `draw` is called.

## What the application's loop looks like

```rust
// Kept in the application: said once.
let live = LivePicture::new(Format::Opaque);

// A new frame arrived (a worker's message, a timer): ask for the picture's rectangle only.
cx.request_redraw(map_rect);

// In App::draw, clipped by the host to the damage:
let frame = Frame::with_stride(mapped_bytes, width, height, row_pitch);
live.draw(p, frame, map_rect);
draw_legend(p, &pal, ...);   // everything over the picture, again
```

Render at `live_picture::device_size(map_rect, cx.scale())`; a frame of another size is cut
(`Fit::Clip`) until the next one arrives.

## Measurements

Release build (`cargo run --release -p mdshared-ui --features host --example live_picture`),
Windows 11 Pro 26300, Intel Core i7-14700KF (8 P-cores and 12 E-cores, 28 threads), 32 GB,
one 3440 x 1440 screen at 143 Hz and scale 1, softbuffer 0.4.8 (GDI `BitBlt`). The machine was
not idle: other builds were running on it, and the numbers moved by a fifth between runs.

**The copy alone, headless** (`-- --headless`; a bitmap of the frame's size, scale 1, 200
rounds each, 50 for the two slow ones; four different source frames in turn; median of a run,
two runs agreed within 0.2 ms):

| Milliseconds | 2560 x 1000 (10.2 MB) | 3840 x 1500 (23.0 MB) |
|---|---|---|
| `memcpy` of the whole frame (the floor) | 0.68 | 1.39 |
| `LivePicture`, opaque, same size | 0.94 | 2.71 |
| the same with a corner radius of 8 | 1.00 | 2.50 |
| `LivePicture`, opaque, stretched from half the size | 3.67 | 8.20 |
| `LivePicture`, premultiplied, same size (half of the pixels translucent) | 4.05 | 8.65 |
| the example's overlays | 0.57 | 0.61 |
| the bitmap's bytes to a `u32` window buffer (the host's next step, written again in the example) | 0.39 | 1.91 |

The opaque copy runs at 8.5 to 11 GB/s. At 3840 x 1500 it is twice the floor: four source
frames and the bitmap no longer fit the 33 MB cache, and a large `memcpy` writes past the
cache where a row-by-row copy does not.

**In a window** (`-- --seconds N --size WxH`, 60 ticks a second asked and presented; per tick,
median / 95th percentile; `copy` is `LivePicture::draw`, `overlay` the toolkit's drawing over
it (a card with a shadow, a tooltip with a shadow, a readout whose text changes each tick, a
translucent bar the picture's width), `present` from the end of `App::draw` to the host's
report, which is the host's copy of the damaged rectangle into the window's buffer and
softbuffer's present, plus the host's housekeeping between them (the child windows' plan,
the window's sync, the bookkeeping of the present), so an upper bound on the present itself;
these runs were opaque with square corners, before the page fill under a premultiplied or
rounded picture was added):

| Milliseconds, median / p95 | 2560 x 1000, 2 s | 2560 x 1000, 6 s | 3840 x 1500, 2 s | 3840 x 1500, 6 s |
|---|---|---|---|---|
| copy | 1.19 / 1.45 | 1.34 / 2.67 | 2.75 / 3.51 | 3.00 / 6.03 |
| overlay | 0.68 / 0.81 | 0.71 / 1.19 | 0.71 / 0.98 | 0.74 / 1.24 |
| present | 1.52 / 1.88 | 1.92 / 3.73 | 3.30 / 4.48 | 4.07 / 8.20 |
| frame (the three) | 3.44 / 4.02 | 4.06 / 7.39 | 6.84 / 8.95 | 7.89 / 15.29 |

A second 6 s run at 3840 x 1500 was slower throughout (frame 12.4 / 16.0). In every 6 s run
the 95th percentile is about twice the median, which a 2 s run does not show. The likely
reason, not verified: the window is kept in the background, and Windows moves a background
window's threads to the efficiency cores after a few seconds; the other builds on the machine
are the other candidate.

With `--fps 0` (the next tick asked for as soon as one is presented) the loop presented 253
ticks a second at 2560 x 1000 and 137 at 3840 x 1500, on one core.

**CPU of the process** (`TotalProcessorTime` read from outside when it exits; the steady part
is the 6 s run less the 2 s run, over 4 s, which takes the start and the making of the four
frames out):

| At 60 ticks a second | CPU seconds a second | Of one core |
|---|---|---|
| 320 x 200 (the loop, the overlays and next to no pixels) | 0.035 | 3.5 % |
| 2560 x 1000 | 0.33 to 0.36 | about a third |
| 3840 x 1500 | 0.65 to 0.83 | two thirds to five sixths |

**Where the time goes.** The present is the largest part, larger than the copy this feature
adds: the host copies the damaged rectangle from its bitmap into softbuffer's buffer (0.4 ms
and 1.9 ms headless), and GDI copies that to the window (about a quarter of the CPU time was
in the kernel). So the pixels are written three times between the application's frame and the
window: `LivePicture` (1), the host (2), GDI (3). Only the first is this feature's; the other
two are paid by everything the host shows, and removing one of them would be a change to the
host's present, which is a separate decision.

**Not measured:** the desktop compositor's own work (in `dwm.exe`, and the graphics card's);
a real readback (`Map` and whatever the application does before lending the frame); a
foreground window (the runs must not take the keyboard, so every window was in the
background, behind the window in use); a scale other than 1; a 4K screen: the 3840 x 1500
window was a real window of 3840 x 1540 device px, which Windows granted on the 3440 x 1440
screen with its right and bottom parts off-screen, and the host copied and presented all of
it; an idle machine; Linux and macOS (compiled by CI only, nothing run).

The command for the CPU time, from PowerShell:

```powershell
$p = Start-Process target\release\examples\live_picture.exe -ArgumentList '--seconds 6 --size 2560x1000' -PassThru -NoNewWindow
$null = $p.Handle; $p.WaitForExit(); $p.TotalProcessorTime.TotalSeconds
```

## Tests

Twenty-seven in `live_picture::tests` (`live_picture_tests.rs`), by pixels: the drawn area is
the source bytes and every pixel outside it is still the page, at scales 1, 1.25, 1.5 and 2
(`a_frame_of_the_rectangles_size_is_copied_byte_for_byte_and_nothing_outside_changes`); the
fourth byte, with 254 in the source
(`the_fourth_byte_of_an_opaque_frame_is_ignored_and_written_as_255`); a padded stride and a
last row with no padding; the clip; the offset; a smaller and a larger frame under
`Fit::Clip`; `Fit::Stretch` against the formula with a division per pixel, stretched,
squeezed, from one pixel and started mid-way by a clip; premultiplied against floating point;
rounded corners against `Painter::image` within 2 levels, with every pixel outside the corner
squares exactly the source; nonsense frames, rectangles, scales, radii and bitmaps;
`device_size` against `Painter::dev_rect`; and the placement (`Plan`, the model, no painter)
against a walk over every pixel for 3,000 pseudo-random cases. Added after the outside
review: every path (clip and stretch, opaque and premultiplied, square and rounded, scales 1
and 1.5) against a floating-point reference pixel by pixel on a bitmap whose fourth byte is
77, so a kept byte and a written 255 differ
(`every_path_matches_a_pixel_by_pixel_reference_on_a_bitmap_whose_fourth_byte_is_not_255`); a
clip through a rounded corner against the unclipped drawing; `false` for a clip holding only
cut-away corner pixels; extreme finite rectangles under offsets near both ends of the `i32`
range (which overflowed before the fix, checked in a debug build); and the placement against
`Painter::dev_rect` for 10,000 ordinary rectangles and offsets.

Run on Windows, release, 2026-12-09: all ten CI commands of AGENTS.md. Nine passed (`cargo fmt
--all --check`, the four clippy runs, the `mdshared-ui` feature tests, the `host::` tests, the
preview server's clippy and tests, `mdshared-app` without default features). `cargo test
--release --workspace --no-fail-fast` ran 6,285 tests with one failure,
`mdshared-md-render`'s `fixtures_match_the_goldens` ("showcase-light@1.0: page size changed",
3593 against 4644): it fails the same way on this machine with this branch's changes stashed
(`main` at `66f29eca`), so it is the machine's, not this change's. `check-catalogue.sh` and
`check-unsafe.sh` passed; `check-app-docs.sh` was not run (it needs `jq`, which is not
installed here; this change adds no Cargo feature and no deprecation). The example was run as
above. Not run: Linux and macOS (CI will); no mutation checks were made. **Not seen by a
person:** the example's window was shown in the background for a few seconds at a time and
nobody looked at it; the evidence is the pixel tests and the numbers above.

The review fixes (overflow-safe placement, the `false` for a clip of cut-away corners, the
example's page fill and device-px split, the wording) were run on Windows, release,
2026-12-09: `cargo fmt --all --check`; clippy of the workspace, of `mdshared-ui` with all its
features, with `host` and with none; the `mdshared-ui` feature tests and `host::` tests; the
whole `mdshared-ui` library (3,602 passed); `live_picture::` in a debug build too. Not run for
them: the workspace's tests, the preview server and no-defaults `mdshared-app` checks (nothing
there changed), the three scripts, Linux and macOS, and the example itself (compiled only, no
window opened: neither the page fill's cost nor a fractional scale was measured). The window
numbers above predate the fill.
