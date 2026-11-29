# A translucent terminal background (`mdshared_ui::termview`, feature `term`, roadmap CS1)

Enable Mica or Acrylic with `Cx::set_backdrop`, then use `draw_screen_with_background` or
`draw_rows_with_background` with `BackgroundOpacity::new(0.65).with_padding(true)`. Padding
is opaque by default. Redraw the whole area when changing the opacity or padding option;
otherwise the rows call still works with damage bands. To blink the cursor, use
`cursor_blinks_on` to decide what to pass to `View::cursor_shown`. The old draw calls and
opacity `1.0` give the same opaque pixels as before.

On Windows the host asks DWM for per-pixel alpha through the blur-behind setup, and for Mica
or Acrylic through the system backdrop attribute. It copies damaged BGRA pixels into
softbuffer's Win32 DIB, keys out alpha-254 chrome, and softbuffer copies the DIB to the window
with `BitBlt`. The terminal does not use that chrome key colour or its veil. Each affected row
replaces its background with premultiplied pixels. Over translucent pixels, glyphs use
grayscale coverage instead of subpixel colour masks. Partial coverage of glyphs, colour emoji,
box edges and shades blends both colour and alpha, leaving the uncovered fraction for DWM to
composite. Fully covered ink, explicit backgrounds, inverse cells, selection and a filled block
cursor stay opaque. The row's finish and the animation blends avoid producing alpha 254 from
premultiplied pixels, so the chrome key does not key them out. There is no separate surface,
mask buffer, or change to the present path.

The floor keeps the nominal ink at least 4.5:1 against the default background in the 8-bit
composite if it already had that contrast when opaque. Black and white bound the possible
composited background in each channel, so checking the near bound in luminance covers
intermediate desktop colours too. Ink that starts below 4.5:1 (for example dim ANSI colours)
keeps its original opaque background instead of being recoloured. This can make individual
`ls --color` cells look like solid rectangles; that is expected and avoids making those
colours harder to read. This is a floor for the foreground colour, not a contrast claim for
every antialiased sample or colour-emoji palette.

The stock host uses the opaque path when the backdrop is off, unavailable or refused, when
the window loses focus, under high contrast, and on Linux and macOS. If an application owns
its own loop, only give the painter a frost key while its present path supports premultiplied
alpha and a backdrop is active. These pixels are ready to present: do not pass the terminal
area through the chrome's `Cx::frost`. Ordinary scrollbars (including animated and horizontal
variants) and `Painter::text` for IME or search labels are not safe directly over these pixels.
Reserve an opaque gutter or fill an opaque backing under the full overlay bounds, including
its antialiased edges. Repaint the terminal when removing the overlay.

Verified on Windows: requested debug lint and test commands, the release lint and test
matrix (the workspace runs skipped `explorer_tests`), the two-second host example,
fail-before checks with the new paths disabled, and `terminal_backdrop_sheet` (simulated
desktops, light and dark, at 1 and 1.5). The two-second `term_backdrop` runs logged the
backdrop active while focused for Acrylic and Mica, and inactive with `--off` and on focus
loss. No compositor screenshot or human visual approval; high contrast was not toggled
live. Linux and macOS were not run.

The review fix was checked with the Windows debug commands, the specimen, and two-second
terminal runs with Acrylic, Mica and the backdrop off. Pixel regressions check the edges
over black and white, the frost marker throughout a fade, and repeat repaint of an already
translucent row. The release matrix was not rerun for the review fix.

Left open from the re-review:
- No test pins the subpixel path on opaque pixels while a backdrop is active. A glyph on an
  explicit background, compared pixel for pixel with `draw_screen`, would cover it.
- The repaint test is a regression guard: it also passes on the commit before the fix.
- Overlays are documented only. `scroll::draw_scrollbar` (0.55 and 0.85 alpha) still lets the
  desktop show through for an app that skips the gutter. Possible guards: a `debug_assert!` on
  a destination alpha below 255 that is not the chrome value, or an opaque-backing option on
  the scrollbar.

The Astra review fixes keep Swash colour outlines premultiplied over translucent pixels and
leave bitmap strikes and the legacy opaque glyph path unchanged. Terminal glyph ink is clipped
to its owning one- or two-cell span only with backdrop translucency active. Outside termview,
finish plain premultiplied drawing with `frost::finish_premultiplied(bitmap, device_rect)` before
the key pass; that rectangle must not include deliberately marked chrome. Page crossfades and
slide-fades use the painter's frost key to decode mixed chrome and premultiplied endpoints.

On Windows with Rust 1.99.1, the requested debug checks passed: formatting, both Clippy
checks, the catalogue check, the workspace suite (2,373 passed, excluding `explorer_tests`)
and the terminal suite (58 passed). Each blocking regression failed before its fix. The
default Rust 1.100 run instead hit a Clippy warning in `sections_tests.rs` and an updater
test that assumes Cargo puts test binaries in `deps`. No live compositor pixels, visual
approval, Linux or macOS runs were part of these fixes.

## Left open from the Astra review (2026-11-26)

- **5 — Transition fallback:** A saved translucent page can be blended into an opaque frame
  after focus loss or another change to the backdrop. Until snapshots track the key, callers
  should cancel the switch or redraw and rebase its saved page when the frost key changes.
- **6 — Stale availability:** Power saver or the system transparency preference can change
  while the window stays focused. Backdrop availability is cached; invalidating it on system
  changes and repainting when the effective state changes still needs OS-level work.
- **7 — Win32 presentation:** The locked softbuffer 0.4.8 backend uses a 32-bit DIB and
  `BitBlt(SRCCOPY)`, but softbuffer's public buffer contract says the high byte must be zero.
  Alpha preservation is not guaranteed. Check pixels at the compositor before upgrading the
  backend, or move to one with an explicit alpha contract.
- **8 — Opaque baseline:** The fallback test is now named for what it compares: two current
  entry points. An independent row-wide glyph reference covers the narrow-cell overhang case,
  not the full pre-CS1 renderer.
