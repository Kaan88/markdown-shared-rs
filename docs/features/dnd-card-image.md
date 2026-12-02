# A drag image of the application's own (2026-12-02)

mdmail drags several messages at once and draws a card that says "3 messages" as the drag
image, placing it itself. `Drag::image` places the image as the pressed row moved with the
pointer, which suits dragging one row but not a card of another size.

- **`Drag::card_image(w, h, area) -> Option<Image>`**: while dragging, a `w` by `h` rectangle
  whose top left is `CARD_OFFSET` (12, 16) right of and below the pointer, so the pointer's tip
  stays visible. Near the right or bottom edge of `area` it flips to the left of or above the
  pointer, and it is held inside `area` when it fits. The opacity is `Drag::image`'s
  (`IMAGE_OPACITY` over a target, `IMAGE_OPACITY_NO_TARGET` away from one). `None` when not
  dragging. Nonsense sizes count as zero; an area that is not finite holds nothing.
- The application still draws the card, between `begin_image` and `end_image`, as before.
- New: `CARD_OFFSET`. Nothing existing changed.

Run on Windows: `cargo test -p mdshared-ui --lib dnd::` (48 pass, 3 new). Not run: Linux and
macOS (CI), a real mdmail window. Not seen by a person.
