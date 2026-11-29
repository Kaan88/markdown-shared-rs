# A small badge for an icon's corner (`mdshared-ui::controls::display`)

A rail of icons shows a count (unread mail) on an icon's top right corner. The badge of
`controls::display` is 22 px high with 11 px text, a list row's badge, and too large for a
20 px icon. It now has a second size.

```rust
let badge = Badge::Count(unread);
let w = display::badge_width_sized(p, badge, BadgeSize::Small);
let r = display::badge_corner(icon_rect, w, BadgeSize::Small);
display::draw_badge_sized(p, pal, r, badge, true, BadgeSize::Small);
```

## API added

- `BadgeSize::{Normal, Small}` (default `Normal`) and `BadgeSize::height()`.
- `BADGE_SMALL_H` (14.0).
- `badge_width_sized(p, badge: Badge, size: BadgeSize) -> f32`.
- `draw_badge_sized(p, pal, r: Rect, badge: Badge, emphasized: bool, size: BadgeSize)`.
- `badge_corner(icon: Rect, width: f32, size: BadgeSize) -> Rect`.

`Badge` has no new variant, and `badge_width` and `draw_badge` keep their signatures. They now
call the sized functions with `Normal`; a test compares both with a copy of the old code,
pixel for pixel.

## The small size

14 px high, 10 px semibold text, 4 px of padding at each end where the normal badge has 8, and
never narrower than its height. A badge that says one character (a digit) is exactly as wide as
it is high, a circle, in every font: its width is not measured, since a digit and 8 px of padding
come to more than 14 px in the fonts of the Linux and macOS test machines. The normal size has no
such rule and is unchanged: it is the measured width, 22 px at least. The colours are the normal
badge's and come from the palette alone: accent and on-accent ink when emphasized, otherwise the field
with a line. A high-contrast palette therefore gives a high-contrast badge with no flag.

**A small count above 99 says "99+".** The normal badge does not cap: it shows the exact count
with thousands separators ("12,345"), and that is unchanged. The cap is the small size's own,
because an exact count would be wider than the icon. A `Badge::Label` is shown as given at
both sizes. The limit is one line in `BadgeSize::text`.

## The corner

`badge_corner` puts the badge over the icon's top right corner, standing out past the icon's
top and right edges by two fifths of the badge's height (6 px for the small one, so a round
badge covers 8 px of the icon each way). A wider badge keeps its top and its right edge and
grows to the left, over the icon: for a 20 px icon centred in a 48 px rail, "99+" ends at
40 px and stays inside the rail. The badge has no ring in the background's colour round it;
the caller's background is not known here.

## Nonsense

A rectangle that is empty or not of numbers draws nothing. `badge_corner` takes a width below
the height, or one that is NaN, infinite or negative, as the height; an icon of a negative size
as a point; and an icon that is not of numbers gives an empty rectangle.

## What was run and what was not

Seven tests in `controls/badge_tests.rs`, one of them an ignored sheet: the normal size
measured and drawn as before (four palettes, scale 1 and 1.5, seven badges); the small size's
widths and its "99+"; its pill in the palette's colours with nothing drawn outside its box
(four palettes, scale 1 and 1.5); its 10 px text centred in the pill and the normal badge's
11 px, each compared with the same drawn by hand; the corner's rectangle and a badge drawn on an icon; and rectangles out of reason.

`cargo test -p mdshared-ui small_badge_sheet -- --ignored` writes
`small-badge-{light,dark,hc-light,hc-dark}` at scale 1 and 1.5 under `target/specimen/`. The
agent that wrote this looked at two of the eight; no person has seen them, and the sizes (14 px,
the 6 px overhang, the cap at 99) are the agent's choices, not approved ones. The tests were run
on Windows. CI ran their first version on Linux and macOS, where the one-digit width failed; this
version has not been run there. `examples/controls_specimen.rs` does not show the small size. No application uses it yet.
