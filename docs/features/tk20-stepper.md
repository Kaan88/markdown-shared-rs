# A stepper for Purge's TK-20 (2026-12-04)

Roadmap item TK20.

Purge's uninstall pipeline is a row of six steps (Recorded, Installer data, Uninstaller running,
Checked gone, Leftovers, Review). It drew them by hand in `pipeline.rs`, and the toolkit's
`purge_mockup` example draws them as a vertical list. The new module `stepper` is the
horizontal strip of Purge's mockup (`.stepper`, `.step`, `.dot`). Everything is new; nothing
existing draws differently.

## API

```rust
#[non_exhaustive] enum State { Done, Busy, Current, Pending, Warning, Failed, Skipped }
State::is_current()   // Busy | Current
State::reached()      // not Pending
Step::new(label, state).detail(d).glyph(g)       // non_exhaustive; no glyph shows the number
layout(area, &label_widths) -> Layout            // pure; label_widths(p, steps) measures
Layout::{len, is_empty, rows, height, column(i), mark(i), connector(i)}
damage(&layout, &steps) -> Option<Rect>          // the busy marks, 1 px out
draw / draw_at(.., phase: Option<f32>) / draw_animated(p, pal, anim, id, layout, steps, look)
Look::new(high_contrast)                         // non_exhaustive
Words::ENGLISH + done()/busy()/current()/pending()/warning()/failed()/skipped(), word(), sub_line()
item_label(step, words), status_text(steps, words)
accessibility(tree, label, author, area, layout, steps, words)   // feature a11y
a11y::live_text(value, author, rect) -> Node                     // feature a11y, its own commit
```

## Decisions

- **The gap of the busy ring is at three o'clock, not nine to twelve.** The settled brief used
  `slider::draw_spinner_at`'s still ring (gap at 9 to 12 o'clock). Purge's answer to Q1 asked
  for the mockup's gap (`border-right-color: transparent`, a quarter centred on 3 o'clock) for
  the stepper only, and the instruction for this work made that answer final. So the ring is an
  arc from 0.375 to 1.125 turn (clockwise from 12), turning clockwise, linear, once per
  `TURN` = 1.4 s, with the glyph upright. The spinner is untouched. It is `GAP_END` in
  `stepper.rs`, one constant to change if the owner overrules it.
- **Ring thickness.** 1.5 px, radius 15.25 (a 1.5 px border inside a 32 px circle), as the
  mockup. The brief had 2 px at radius 15. Current is the exception: a complete ring of 2 px,
  so that Current and Pending differ in shape and not in colour only (the "without colour" test
  below needs it).
- **High contrast.** Done, Failed and Warning are a 2 px ring and a glyph in the ink instead of
  a disc; the busy and current rings, the glyph inside them and the current label are in
  `pal.text` (Purge's answer: "the system text colour, as pipeline.rs does today"), not the
  accent.
- **The words.** `Words::ENGLISH` is Purge's list, not the brief's: done, in progress, your
  turn, pending, done, with a warning, failed, skipped. With the brief's "running" a step named
  "Uninstaller running" would read "Uninstaller running, running". Purge may still replace
  any of them.
- **Purge's two additive asks.** (a) A step's detail is the list item's description (UIA
  FullDescription), so the item's name stays the same while "00:18 elapsed" ticks. (b)
  `Words::sub_line(state)` is the capitalised state word ("Pending") for a caller to pass to
  `Step::detail` for a step with no detail. `draw` itself never invents text.
- **The connector rule** (as the mockup's `.done::before, .now::before`): the line into step `i`
  exists when step `i-1` is in the same row and the centres are more than `2 * LINE_INSET`
  apart; it is in the success ink when step `i` is reached (not Pending) and in `pal.line`
  otherwise, so it is coloured up to and including the current step.
- **Wrap.** One row while `area.w / n >= widest label + 2 * PAD`; otherwise two rows of
  `ceil(n / 2)`, row 2 left-aligned on the same grid; never three (longer labels are elided).
  Column `k` starts at `area.x + area.w * k / cols`, so the columns tile exactly.
- **Announcement.** `status_text` (the first current step, else the first failed, else the last
  reached) goes in an `a11y::live_text` node, polite. AccessKit's Windows adapter raises
  LiveRegionChanged when such a node is added and when its text changes, so it also speaks once
  when it first appears; an unchanged text raises nothing (`Tree::end` leaves the node out).
  A tick of the detail does not change `status_text`. The module doc of `a11y` now points to
  `live_text` where it said live regions were not needed.
- **Module order.** `pub mod stepper;` is after `stale` (alphabetical), not after `splitter`.

## Verified

Run on Windows (release):

- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term
  stepper`: 31 tests pass, 1 ignored (the sheet). They cover: wrap at 684 and 900, the exact
  threshold, 5 and 1 and 0 steps, tiling, connectors (none for the first step, the first of
  row 2 or narrow columns; colour sampled in light and dark), nonsense (NaN, infinite, negative
  areas and widths, short and long step lists, NaN phases), the seven shapes pairwise different
  in LIGHT, DARK and both high-contrast palettes at scale 1 and 1.5, numbers when there is no
  glyph, the still ring's gap at 3 o'clock, a turned ring, severity inks and the high-contrast
  rings, containment of a 300-character label and detail, reduced motion
  (`Policy::Never`, system reduced) equal to `draw` byte for byte and asking for no frame, no
  busy step asking for no frame, a busy ring moving only inside `damage` on a `ManualClock`,
  UIA (a list of 6, "3 of 6" by position, names with the state word, bounds, no actions,
  description from the detail, `live_text` polite, the status node present in frame 1, absent in
  frame 2, present in frame 3 with the new value), the words, `status_text`'s precedence.
- The sheet: `STEPPER_SPECIMEN_DIR=<dir> cargo test --release -p mdshared-ui --features a11y
  stepper_sheet -- --ignored` writes `stepper-{light,dark,hc-light,hc-dark}-{100,150}.png`.
  Looked at by the agent that wrote it (light 100, dark 100, hc-dark 150).

Not run: not seen by a person (the owner approves the look, and the gap position is his call
as the toolkit owner); not heard with Narrator, so the wording and the first-appearance
announcement are not confirmed by ear; Linux and macOS are compiled by CI only.
