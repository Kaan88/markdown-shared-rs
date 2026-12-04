# A timeline strip for Purge's History card, TK-22 (2026-12-04)

Roadmap item TK22.

Purge's History card shows a strip of dated points, one per cleanup, with an Earlier and a Later
button at its ends. Nothing like it existed; the parts did (`ScrollArea`, `dnd::Drag`, `rows::Rows`,
`IconButton`). The new module `timeline` puts them together. Nothing existing changed: the one
edit outside the new files is `pub mod timeline;` in `lib.rs`.

## API

```rust
let mut tl = Timeline::<SessionId>::new();                 // .button_names("Earlier", "Later")
tl.set_points(vec![Point::new(id, "1 Dec", "Zoom Workplace").spoken("1 December, Zoom Workplace, available")]); // -> true when the selected key went away
let layout = tl.layout(area);                              // Layout { strip, earlier, later, column_w, can_earlier, can_later, .. }
Timeline::<SessionId>::width_for(6)                        // 780 DIP
// events: press(&layout, x, y) -> Hit, move_to, release -> Outcome, cancel, key(&layout, KeyName, Mods), wheel(across, down), hover, leave
// paging: earlier(&layout), later(&layout); selection: select(i), select_key(&k), selected(), selected_key()
draw_timeline(p, pal, &tl, &layout, card, Look { focused, high_contrast }, |p, i, parts| { /* tile in parts.marker, chip in parts.chip */ });
tl.glided(layout, &mut anim, "history")                    // opt-in motion; draw and hit-test what it returns
// feature a11y: tl.a11y(&mut tree, &layout, "Cleanup points", "History"), tl.a11y_target("History", node)
```

`Point`, `Layout`, `Parts`, `Hit` and `Outcome` are `#[non_exhaustive]`. Constants: `MIN_COLUMN` 118,
`HEIGHT` 94, `MARKER` 22, `HALO` 3 and the others of the mockup.

## Decisions

- **Columns** are `max(118, strip / n)` wide. The strip is the area less the two buttons and their 4 px
  gaps, so `width_for(6)` is `6 * 118 + 2 * (32 + 4) = 780`. The buttons are outside the scroll, at the
  strip's two ends; in the mockup they are inside the scrolling flex box, which is its own limit.
- **A drag pans and never selects**, wherever it ends. The threshold is `dnd::THRESHOLD` (4 px, a square).
  A press and release on the same point select it; a press on one and a release on another select
  neither. A pan follows the pointer's x only.
- **Earlier and Later** move by whole columns, a viewful less one (at least one), to a column edge, and
  leave the selection alone. Each is disabled when its end column is wholly in view, which is
  `offset <= 0.5` and `offset >= max - 0.5`. With every point in view both are disabled; the mockup
  draws Earlier enabled in that state, which is a departure (Purge's answer asked to record it).
  A press on a disabled button is taken and does nothing; the button stays in the accessible tree.
- **Keys:** Left and Right move the selection one point, Home and End to the ends, Page Up and Down by a
  viewful (`Rows::page`), and the point is revealed. Up, Down, Alt, Ctrl and everything else are `Unused`.
  `ScrollArea::key` is not used: it moves 24 px and pages vertically.
- **The line** is one rectangle from the first marker's centre to the last one's, so no seam appears at
  fractional widths, drawn before the halos. A halo in `card` cuts it round each marker.
- **The selected column** is `pal.on` at radius 8, with an accent ring round the marker (2 px gap, 2 px
  line). Under high contrast it is a 2 px accent outline on the column with no fill, as the mockup's
  `outline: 2px solid Highlight`; the marker's ring stays accent.
- **Reveal:** the first layout with room after the points arrive scrolls to the newest point (then to the
  selection, if any), once; a layout whose width changed reveals the selection; keys and `select_key`
  reveal. A pan is never undone by a relayout at the same width.
- **`set_points`** keeps the selection by key; a selected key that is gone leaves no selection and returns
  `true`. A press on a point whose key moved is dropped.
- **Motion:** the model jumps. `glided` carries the offset on the animator (`fluent::MOVE_LARGE`) for the
  scrolls a button, a key or a reveal made, never for a drag or the wheel; under reduced motion the
  animator makes it the target at once. A caller that does not call it has no motion and an idle window.
- **Title width** is the column less 4 px each side, under `TITLE_MAX` (112): in a 118 column it is 110.
- **`move_to` is for a held button.** With no press it is `Unused`; the caller tracks the pointer with
  `hover`, which does not mark a disabled button or the bare strip as hovered.
- **Accessibility** is built in `timeline_a11y.rs`, not in `a11y.rs` (so `a11y::List` and the rest are
  untouched, unlike the roadmap brief's `list_across`): a group holding the Earlier button, a horizontal
  `ListBox` of `ListBoxOption`s (position in the set, selected, bounds cut to the strip for the columns in
  view) and the Later button. Option ids come from the hash of the point's key.

## Not here

The tile and the chip (the caller's closure), tooltips (`buttons()` gives the `IconButton`s for
`IconButton::over`), focus between the buttons and the strip, a scroll bar, a vertical timeline, and an
example window.

## Run and not run

Run on Windows, headless: `cargo test --release -p mdshared-ui --features
recycle,media-session,notify,a11y,host,term timeline` (68 tests: layout, hits, click against drag, paging,
disabled ends, keys, `set_points`, the wheel and pan limits, motion on a manual clock and under reduced
motion, pixels at scales 1, 1.25, 1.5 and 2 in light, dark and both high-contrast palettes, nonsense input,
100,000 points, a seeded random run of 40 seeds against a plain model, the accessible nodes), and the
`timeline_sheet` specimen (`cargo test -p mdshared-ui timeline_sheet -- --ignored`, 32 PNGs). The workspace
clippy runs, the feature clippy runs and `check-catalogue.sh` and `check-unsafe.sh` are in the commit message.

Not run: Linux and macOS (CI only); no UI Automation script and no Narrator; no example window, so the
module has not been driven by a real pointer or `host` events; the pixels of the stand-in tile and chip in
the sheet are mine, not Purge's. Not seen by a person: the sheet was looked at by the agent only.
