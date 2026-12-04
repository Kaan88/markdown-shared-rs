# The dimming scrim and the modal sheet for Purge's TK-14 (2026-12-04)

Roadmap item TK14.

Purge's sheets ("review a dropped target") are drawn inside the window: the content is dimmed by
the page colour, a card stands in the middle, and nothing reaches the page until the sheet
closes. The toolkit had the card (`dialog_card`, `draw_dialog_card_footer`, `pop`), the focus scope
(`flyout::open_scope`) and the timings (`anim::document::DIALOG`), but its only dimming was
`draw_backdrop`, which is black and covers the whole window, and nothing said what a press on a
sheet meant. Everything here is new, in `overlay/sheet.rs`; no existing function was touched
except two lines in `overlay/mod.rs` that name the module and its exports.

## API

```rust
scrim_alpha(pal: &Palette) -> f32                  // SCRIM_DARK 0.85 if pal.dark, else SCRIM_LIGHT 0.80
draw_scrim_with(p, area: Rect, radius: f32, colour: Rgb, alpha: f32)
draw_scrim(p, pal, area: Rect, radius: f32, t: f32)  // pal.page at scrim_alpha(pal) * t
scrim_presence_bounds(area: Rect) -> Rect          // area.inset(-2.0)
sheet_card(area: Rect, cw: f32, ch: f32) -> Rect   // dialog_card in the area, moved to its origin

#[non_exhaustive] enum SheetOutcome { Inside, Scrim, Close, Consumed }
Sheet::<K>::open(focus, scope, first) -> Sheet<K>    // flyout::open_scope
sheet.close(focus) -> bool                           // flyout::close_scope: innermost scope only
sheet.place(area, cw, ch)                            // each frame
sheet.press(x, y) / release(x, y) / key(&KeyName) / hit(x, y) -> SheetOutcome
sheet.cancel() -> bool                               // PressLost, Focus(false)
sheet.area() / card() / scope()
```

## How Purge uses it

Per Purge's answers (`docs/TOOLKIT_ANSWERS.md`, TK-14): the scrim area is the content card's own
rectangle, which runs 12 px past the window, so only its top-left corner is round and the rail is
not dimmed; `t` comes from Purge's 120 ms ease-out passed as the `Motion` (or `document::DIALOG`
if the timing is the same), settling at once under reduced motion; the card is
`flyout::draw_card` with Purge's own action row and a `ScrollArea` body, not the footer band of
`draw_dialog_card_footer`; on `SheetOutcome::Scrim` Purge ignores the press, so only Escape
(`SheetOutcome::Close`) and Cancel close the sheet; Purge stops frosting while a sheet is open, so
the scrim is always over opaque pixels.

## Design notes

- `t` is a presence, not an alpha, and `draw_scrim` at 1 (or NaN, or above 1) is
  `draw_scrim_with(.., pal.page, scrim_alpha(pal))` pixel for pixel; at 0 or below nothing is drawn.
  It mirrors `draw_backdrop_presence`.
- One radius. To round only some corners, give an area that runs past the window: the corners
  outside it are cut square.
- The scrim uses `rbox_a`, not the over-chrome fill of #214: a scrim never reaches alpha 1 and
  must stay see-through over frosted chrome, and over-chrome pixels are premultiplied, which breaks
  text drawn on them later.
- The model acts on the press, as `Flyout` and the settings window do. A release is the content's
  only if its press began on the card, so the click that opened the sheet, and a press dragged from
  the scrim onto the card, act on nothing. No outcome is for the page (the palette's hosting
  contract).
- Two sheets with one scope id are one scope to `Focus`; each needs its own id.
- Accessibility: `a11y::dialog(.., modal = true)` names the card, and `Node::set_hidden` hides the
  nodes behind it. Nothing here does that.

## Departures from the brief

- `SheetOutcome` is `#[non_exhaustive]` (the brief said it should not be, like `flyout::Outcome`):
  the instruction for this work was that new public enums are, so a caller matches it with a last
  arm.
- `examples/sheet.rs` (the interactive specimen) was not written; the sheet specimen is the ignored
  test below.

## Verified

Tests in `overlay/sheet_tests.rs` (26 pass, 1 ignored; none draws text, so none depends on a font):
press on the card, scrim and elsewhere; the release rules; `cancel`; a 4000-step seeded random run of
press, release and cancel against a plain model; Escape and other keys; `hit`; non-finite points;
unplaced and nonsense placements; `sheet_card` equal to `dialog_card` at the origin and moved
elsewhere; with a real `Focus<u32>`: Tab cycles only inside the sheet, a named first widget, the
focus returns to the opener on close, with the opener gone, close does nothing while an inner scope
is open, two sheets with one scope id; the scrim's interior pixel is the page mixed at 0.80 or 0.85
(light, dark and both high-contrast palettes, scales 1 and 1.5, within 1); nothing outside the area
(a pixel round) changes; the round corner is left alone and the square one dimmed; an area past the
window is cut square there; presence 1, above 1, NaN and infinity equal `draw_scrim_with`; presence 0,
negative and negative infinity draw nothing; the dimming grows with presence and at 0.5 is half the
alpha; nonsense areas, alphas and radii; every changed pixel is inside `scrim_presence_bounds`
(areas on and off the pixel grid, scales 1 and 1.5, presence 0.3 and 1); the scrim on an `Animator`
and `ManualClock` with `document::DIALOG.enter` (0, between, 1; pixels within 3 of a plain mix, the
painter rounding the blend more); a footer that is pixel for pixel the same while a `ScrollArea` body
scrolls at offsets 0 and 30 and the body differs; the scrim and the `pop`ped card together leave the
card as drawn alone.

Specimens: the ignored `tk14_sheet_specimen` (`cargo test --release -p mdshared-ui --lib
tk14_sheet_specimen -- --ignored`) writes `sheet-{light,dark,hc-light,hc-dark}-{100,150}.png`.
Looked at by the agent that wrote this (light 150 %, dark 100 %, hc-dark 100 %): the top-left corner
of the content card is round and the other corners run off the window; the rail is not dimmed; the
rows behind the card are dimmed; a strip at presence 0.4 is a lighter wash than the full scrim. In
the high-contrast dark palette the page is black, so the scrim is black over black and shows only as
dimmer rows and accent.

Run on 2026-12-04, Windows: the checks listed in the commit.

## Not verified

No person has seen the sheet. The mockup is HTML and was not rendered beside it. Linux and macOS run
only in CI. Purge's side (using the API after its pin moves) was not done here, and neither was
the over-glass look (Purge stops frosting under a sheet).
