# Cascade root options: least width, right alignment, slide to fit, high contrast (`submenu::Cascade`, 2026-12-03, `feat/q7a-cascade-place`, asked by mdmail)

mdmail asked for four things of the cascade menu: a root that is at least N px wide, high-contrast
styling, right alignment, and an "at point, slide up to fit" placement. (Its other two requests,
filtered levels and submenus filled in after opening, are a later piece and nothing here blocks
them: the options are plain fields of `Cascade` read by `root()` and `menu_of()`.)

## What was found

- **Flipping existed.** `submenu::around` puts a root below its anchor, flips it above where it
  would cross the bottom and to the left (right edges level) where it would cross the right edge.
  `Cascade::place_in` already passes "the menu before it went left" to the next level, so submenus
  carry on leftward and flip back. Nothing new was needed for the leftward submenu.
- **Slide existed only for submenus** (`beside`). A root never slid: at the bottom it flipped above
  the point. `Menu` has the same behaviour (`Menu::around`).
- **Least width existed on `Menu`** (`Menu::min_width`, for drop-down lists) but `Cascade` had no
  way to reach its root menu.
- **High contrast existed on `Menu`** (`Menu::set_high_contrast`): the lit row is filled with the
  palette's `accent` and its label, mark, icon and hint are in `on_accent`, at once with no fade.
  That is all `Menu` does for it; the rest is the palette (`tokens::HIGH_CONTRAST_*` or the system
  colours). `Cascade` never called it, so its menus always drew the plain hover. This was the gap.

## Added

- `Cascade::min_width(px)`: the root is at least `px` wide. The widest row still widens it, the
  menu's 420 px limit and the area narrow it, NaN, negative and zero ask for nothing. Root only: a
  submenu keeps the width its rows give it (it is not under a control whose width it should match;
  sharing the number would also make every submenu as wide as the root).
- `Cascade::align_right()` and `Cascade::align(RootAlign)`: the root's right edge on the anchor's
  right edge (a button at the window's right), falling back to the left edge level where it does
  not fit that way. The root then counts as opened to the left, so its submenus open leftward
  first and flip right when there is no room on the left.
- `Cascade::slide_to_fit()` and `Cascade::fit(RootFit)`: at the bottom edge the root stays at the
  anchor's bottom and slides up just far enough to end inside the area (never above its top, a
  taller menu fills the area and scrolls), instead of flipping above. For an anchor with height
  it may cover the anchor.
- `Cascade::high_contrast(on)` and `Cascade::set_high_contrast(on)` (the second for a cascade
  that is open; nothing closes): every menu, including those opened later, gets
  `Menu::set_high_contrast`.
- `RootAlign::{Left, Right}` and `RootFit::{Flip, Slide}`: new enums, `#[non_exhaustive]`,
  default the old behaviour. `submenu::around_by(w, h, anchor, area, align, fit)`: `around` with
  those two choices. `around` is now `around_by(.., Left, Flip)`.
- Private: `menu::Around::By`, a variant of a `pub(crate)` enum, used by the root only when an
  option is on; with none on the root is made by `Menu::around(anchor)` as before.
- The options compose; each builder on an open cascade closes its submenus, as `with_look` does.

## Default unchanged

No public signature, field or enum changed. A cascade that sets none of the options is built by
the same call as before (`Menu::around`), and:

- `around_and_the_default_options_give_what_the_old_around_gave_for_random_input`: 20 000 random
  anchors, areas and sizes (with NaN, negative and infinite sizes now and then), `around` and
  `around_by(Left, Flip)` against a verbatim copy of the old `around`: the same rectangle, `left`
  and `above`.
- `a_cascade_with_no_option_places_and_draws_as_the_menu_hung_from_its_anchor`: at the four
  corners with a submenu open, the rectangles, the leftward and upward flags and every pixel
  equal the menus built by hand the way the cascade built them before.
- `options_that_say_the_default_change_nothing`: the explicit defaults (and `min_width` of 0,
  NaN, negative, `high_contrast(false)`) place and draw the same pixels as no call.
- All the existing `submenu`, `menu` tests pass unmodified.

## Tests of the options

Each alone and combined; the edges of small windows (400 random anchors, four option pairs, the
root and each submenu stay inside; a point at the bottom right corner); submenus near edges
(leftward, flipped to the right, a third level carrying on leftward); hit-testing, the hover
delay, the aim test towards a submenu on the left, the keys, `draw_in_presence` (nothing is drawn
outside `presence_bounds` at any `t`) and `draw_animated` at rest. High contrast: the cascade's
pixels equal the same menus drawn by hand with `Menu::set_high_contrast`, in the light, dark and
both high-contrast palettes; the lit row's fill is `accent` and not `hover` (solid fill, exact);
the label's ink changes, tested by a count of differing pixels inside the measured label extent,
never by an exact text colour (anti-aliased edges are softer on macOS) and never by a system
font width (Linux measures wider than Windows; only the menu's own 180 px floor and the area are
fixed numbers). Nonsense (NaN, infinite and huge anchors and widths, a 5 px area, an empty tree)
does not panic.

## Specimens

`#[ignore]`d `q7a_cascade_sheet` writes `target/specimen/q7a-{light,dark,hc}[-150].png`: a
right-aligned root of least width 260 under a button at the right with its submenu on the left; a
context menu near the bottom edge slid up beside the default's flip above its point. Copied to
`C:\Users\kaank\Desktop\toolkit-specimens-2026-12-03\q7a\`.

## Left out

Right-to-left layout (the arrow still points right), a least width for submenus, and the
filtered and loading levels (a later piece).

## Run, and not run

See the pull request for the commands and counts. Not seen by a person: the specimens. Linux and
macOS were not run.
