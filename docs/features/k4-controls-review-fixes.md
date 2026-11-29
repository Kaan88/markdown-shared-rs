# Review of the controls (0b64318): the fixes

A review found three blocking problems and a list of smaller ones; the second commit answers
every item.

- **A button whose menu is open is drawn pressed.** `button::Look::open` selects the press fill
  without the pointer having to be on the button, and `state` reads it for both buttons and
  split halves; the menu button and the split chevron each have a test, and the example uses it
  (the menu button and the chevron stay lit while their menu is open, from the keyboard or with
  the pointer inside the menu).
- **Contrast.** The destructive label is chosen per palette (see above), hover and press move
  the fill away from it, the default mark is the label's ink on filled kinds, and the field
  takes `infobar::DARK_ERROR_INK` on a dark palette that is not high contrast. Under high
  contrast (`Look::high_contrast`, or the two high-contrast palettes by identity) the
  destructive button is the outlined danger button and the field's edge is the palette's
  `line`; the old destructive default mark was under 2:1 in the dark palette. The contrast
  tests run over all four palettes and the hover and press fills.
- **The field's error** is `DARK_ERROR_INK` on a dark non-high-contrast palette (8:1 on the
  page rather than 2.9:1), `danger` elsewhere; its message, glyph and frame have a contrast
  test of their own. The message is drawn under the box in the `height()` band; the module doc
  says to lay out with `height()` each frame or to reserve `HEIGHT + ERROR_H` always.
- **Smaller library fixes:** the menu button's label sits 12 px from the left and 6 px from the
  chevron (it was 6 and 6 by centring); the field's focus line is placed with `p.px()`; the
  split's frame and the default mark are `frame` lines, one device pixel at 1.25 and 1.5 (a
  test scans the column); the clear button is *held* by a press (`Hit::Clear`, `clear_held`)
  and clears on a release over it (`release`), so a drag off it cancels; a preedit the clear or
  Escape drops is the application's to reset with its IME, as the module doc says; `key` takes
  the repeat flag (a repeated Escape clears once; a repeated Backspace still deletes); the keys
  check `mods.control` as `toggle` does; Space acts on the key-down because `host` has no
  key-release event, which `button::key` documents; the doc sketch checks a key on the focus,
  not the hit.
- **Accessibility:** `a11y::menu_button` (a button with UIA ExpandCollapse, its `open` state and
  a menu popup) for the menu button and the split chevron; the icon button's name is now
  required (`IconButton::new(icon, name)`), so a screen reader never gets an unnamed button.
- **Example:** a chevron press focuses the split's main half (one Tab stop, declared) instead
  of an id the focus model never saw; a menu button clicked while its menu is open closes it
  instead of reopening; `split_rect` takes the union to the chevron's right edge; the a11y
  tree's focus follows the real focus; a held Enter or Space activates once.

Not run for the fix: the rest of the CI matrix, release builds, Linux and macOS; the example
still has not been driven by a person, and the high-contrast panels of the sheet have not been
seen on a real contrast theme.
