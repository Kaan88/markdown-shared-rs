# Rich toasts and a toast stack (`overlay::toast_with`, `toast_stack`, 2026-12-01, Barbican K-d)

Barbican's toasts carry an icon, an Undo link, a countdown ("8 s") and a close button, and pile
up at the bottom centre. `Bubble::toast` is text only; it is unchanged.

- **`Bubble::toast_with(p, page, glyph, text, action, countdown, closable) -> RichToast`**: placed
  where `Bubble::toast` stands (centred, 28 px above the page's bottom, `TOAST_H` 36 high; with
  text only, the same rectangle and pixels). The kit's `.toast`: 18 px at the sides, 14 px between parts,
  the glyph 16 px muted, the action semibold in the accent (underlined on hover), the countdown
  12 px muted, a 24 px close square. A long text is cut to the page less 32 px; when even the other parts do not
  fit, the card grows past it. A countdown keeps two digits of room, so 10 to 9 does not move
  the card. The toast returns
  `action` and `close` rectangles and `hit(x, y) -> ToastHit::{Action, Close, Body}`.
- **`Toast`**: the same as a model with builders, placed by `Toast::place(p, cx, bottom, max_w)`.
- **`toast_stack(p, pal, page, &mut Stack<Toast>, anim, id, hover)`** with **`toast_stack_new()`**:
  an `anim::Stack` of at most `STACK_MAX` (3), newest at the bottom, `STACK_GAP` (8) px apart, each
  rising `TOAST_RISE` (8) px and fading by the stack's enter and exit motions, the ones above
  moving down by `fluent::MOVE` when one goes; a new toast enters once the others have lifted,
  and the stack is drawn from the top down so no shadow falls on the toast below. It returns each drawn toast's key and placement
  for hits. The caller keeps times, ticks the stack and counts the countdown down.

Deliberately not here: a spinner in the glyph's place (draw one over `glyph_rect`), pausing
under the pointer (`Stack::keep`), wrapped text, keyboard focus on the action.

Run on Windows: `cargo test -p mdshared-ui --lib overlay::toast` (nine tests: a text-only rich
toast stands and draws where a plain one does, parts in order inside the card with hits, a long text cut
to the page, nonsense pages, presence 1 is the plain draw and 0 nothing with presence bounds
holding every pixel at 0.5, a stack of four showing three bottom centre 44 px apart on a manual
clock, the width against a plain sum of the parts and a steady countdown, parts on the card on a
narrow or nonsense page, hover by key and top-down drawing) and the sheet `cargo test -p mdshared-ui toast_stack_sheet -- --ignored` (light and dark,
scale 1 and 1.5; looked at by the agent, not seen by a person). The CI commands are in the
commit.
