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
composite. Fully covered ink, inverse cells, selection and a filled block cursor stay opaque; explicit
backgrounds follow "Even backdrop" below. The row's finish and the animation blends avoid producing alpha 254 from
premultiplied pixels, so the chrome key does not key them out. There is no separate surface,
mask buffer, or change to the present path.

The floor keeps the scheme's foreground at least 4.5:1 against the default background in the
8-bit composite if it already had that contrast when opaque. Black and white bound the possible
composited background in each channel, so checking the near bound in luminance covers
intermediate desktop colours too. The floor is one alpha for the whole screen: every default-background cell that is
not selected, inverse or under a focused block cursor uses it, and so does an explicit
background whose ink can stay readable there. See "Even backdrop" below. This is a floor for the foreground colour, not a contrast
claim for every antialiased sample or colour-emoji palette.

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
- No test pins the subpixel path on opaque pixels while a backdrop is active. A glyph in an
  inverse cell, compared pixel for pixel with `draw_screen`, would cover it.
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

## Even backdrop (2026-12-01)

Before, each run of ink got its own alpha: ink that missed 4.5:1 at the requested opacity
raised its cells' background until it passed, and ink already below 4.5:1 when opaque (dim
greys, `[2m`, bright black) kept a fully opaque background. In Claude Switch at opacity
below 100% every grey line ("Shell cwd was reset...", tool results) and the submitted-prompt
band (an explicit background) showed as a near-opaque box over the see-through terminal.

Now the backdrop is even and the ink moves instead. `BackgroundOpacity::for_screen` picks one
alpha for the screen, the requested one raised only as far as the scheme's foreground needs
(the same value blank cells had before, so the overall look does not change). Every default
and explicit background uses it; selection, inverse cells and a focused block cursor stay
opaque. `backdrop::lift_ink` mixes each glyph's colour towards white (over a darker
background) or black (over a lighter one) until its contrast against the least favourable
desktop reaches 4.5:1 if it had that when opaque, or `min(opaque contrast, 3:1)` for dim ink,
so dim text stays dimmer than the foreground. Ink that cannot get there ends at white or
black. Glyphs, box-drawing lines, underlines and strike lines use the lifted colour; block
elements (U+2580 to U+259F, the half blocks of image viewers) are never recoloured.

An explicit background shares the screen alpha when its ink, lifted all the way, can reach
its target there (`backdrop::explicit_alpha`): a band close to the scheme background, like
the submitted-prompt band, stays even. A contrasting bar (a light status bar with black text
under a dark scheme) rises only as far as its text needs, and a block element on an
explicit background stays opaque, so terminal pictures keep their colours. The scheme's own
pair is not lifted at all, since the floor already guarantees it.

Rejected: one alpha with no lift (dim grey can vanish over a matching desktop), and a capped
raise (smaller boxes, still boxes).

Tests: `adjacent_dim_and_normal_ink_keep_the_same_background_alpha` (dark and light, 0.3, 0.6
and 0.85), `lifted_ink_keeps_its_opaque_contrast_up_to_four_and_a_half_over_any_desktop`, the
reworked floor and explicit-background tests, and the ignored `terminal_dim_backdrop_sheet`,
which writes `crates/mdshared-ui/target/specimen/term-dim-backdrop-100.png` and `-150.png`
(dark above light, desktop stripes of white and deep blue), and
`explicit_backgrounds_keep_their_colour_and_rise_only_when_their_ink_needs_it` and
`glyph_lines_and_underlines_carry_the_lifted_ink` from the review.

Run on Windows with Rust 1.99.1: formatting, the `term` Clippy and test lines, the `host`
Clippy and test lines and the workspace Clippy line from AGENTS.md. The sheet PNGs were
looked at by the agent, not by a person; no live compositor or Linux and macOS runs. This
changes what the existing `draw_*_with_background` calls draw, at the owner's request.
