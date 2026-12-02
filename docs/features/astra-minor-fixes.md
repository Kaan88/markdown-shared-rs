# Minor findings from a review (C13 to C17, D10 to D25)

Stacked on the state fixes of [astra-d-state-fixes.md](astra-d-state-fixes.md). Each finding was
read in the code and given a test that failed before the fix; the rest of the behaviour, and
every default pixel, is as it was unless the line says so. No signature, public field or enum
variant changed (the hex field's flag is an internal helper, `Look` is untouched).

- **C13, an action with id `u32::MAX` drew as "..." (`infobar`).** Fixed. The layout now records
  that its last button is the synthetic overflow one and finds it by that, not by id. An app's
  action with that id draws its label and hits as a normal action; the overflow menu hangs from
  the real "..." button.
- **C15, the no-overflow test compared new code with new code (`infobar_tests`).** Fixed. It
  compares the drawing with a copy of the drawing from before the overflow button (`1b6cd82^1`),
  on bars that include an action with id `u32::MAX`, and hovered. (The old test drew into an 8 by
  8 bitmap, so it compared almost nothing.)
- **C16, a focused field's glow allocated a mask for the whole field (`gfx/shapes.rs`).**
  Fixed in the painter: a path whose bounds stick out of the clip is rasterized only inside the
  clip, in a mask of that size. Pixels inside the clip are those of the whole drawing (tested at
  scale 1 and 1.5, stroke and fill); a 32000 by 32000 path at 1.5 draws at once.
- **C17, the colour picker's hex glow ignored `high_contrast`.** Fixed through an internal
  `draw_picker_contrast`; `draw_picker` is it with false, `draw_picker_with_confirmation` passes
  its flag.
- **D10, held keys.** Fixed. An open `MenuButton` menu now repeats Up and Down (only Enter and
  Space are one-shot there); a closed `Dropdown` decides whether the key opens before it drops the
  repeat, so a held Ctrl+Enter stays `Unused`.
- **D11, a held press reopened the menu (`MenuButton`).** Fixed: opening by key drops the press
  held on the button.
- **D12, release on another row than the press (`MenuButton`, `Dropdown`).** Fixed: the
  highlight moved, so the answer is `Redraw`, not `Taken`. The existing `menu_button` test that
  asserted `Taken` for this case now asserts `Redraw`.
- **D15, "Add a time" in a rectangle with no room.** Fixed: the time is rolled back and the key
  is `Unused` when no list can open.
- **D16, Shift+F10 on macOS.** Fixed: the physical Control key (`mods.control`) now also stops
  `opens_context_menu`, and the palette, rename, text area and text field Shift+F10 checks.
- **D17, a queued link click survived `set_value` (`PropGrid`).** Fixed.
- **D18, Enter on an empty link value queued a click.** Fixed: a link with no text activates
  nothing, as a click on it does not.
- **D19, `more_items_full` with no items.** Fixed: it is "no controls", equal to `more(&[])`.
- **D20, a multi-check toggled in a submenu reverted (`Cascade`).** Fixed: the toggle is written
  to the cascade's own tree, so closing with Left and reopening shows it.
- **D21, a shortcut tip in a 24 px window.** Fixed: a shortcut whose ellipsis does not fit is
  left out, and what is drawn is clipped to the frame.
- **D22, Escape on a query of only spaces (`menu_kmail`).** Fixed: the raw query decides, so
  Escape clears it (`Cleared`) before it closes the menu.
- **D23, a custom dialog footer taller than the card.** Fixed: a footer of the caller's own
  height is held to the card's inside (the returned rectangle too); the standard 71 is as it was,
  so tiny cards draw what they drew. The existing extreme-height assertion (1000) now expects 198
  on its 200 px card.
- **D24, the `Style` doc.** Fixed (docs only): it named geometry as identical in every style;
  `row_pad_y`, `row_pad_y_help`, `heading_inset`, `dropdown_width` and `layout_label_h` change
  rectangles, and the doc now says so.
- **D25, the "lowercased once" test.** Fixed: a test-only counter counts the cache rebuilds; one
  for fifteen asks, another for a changed query.
- **D13 and D14, field undo (`TextField`; a separate commit).** Fixed. Typing `a`, Left, Right,
  typing `b` and undo now takes only the `b`: a move of the caret or anchor seals the typing step
  even when it comes back. Text a delete or a type-over removes is copied only while a step is
  recorded, not with undo off or a secret field.

**Run.** On Windows: the new tests (each failed before its fix where a test could show it; D24
is a doc), the library tests with and without `host`, clippy with plain, `host` and `host,a11y`,
the catalogue check. Not run on Linux or macOS. Not seen by a person. D16's `control` case runs
here only as a modifier set by hand, not on a Mac keyboard.
