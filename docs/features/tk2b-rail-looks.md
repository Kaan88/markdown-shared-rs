# TK-2b and TK-2c, the rail's `Look` opt-ins and a tip on labelled rows (`rail`)

Purge's follow-ups to TK-2 (its `docs/TOOLKIT_REQUESTS.md`, "Follow-ups at `56dbab1`" and TK-2
"Closed at `56dbab1`", the five points), so that Purge can call `Rail::draw` instead of painting
the rows itself; and the mockup's `title` on a page button, "Programs (Ctrl+1)" (mockup rev 4,
line 677). Nothing existing changed: every new field of `rail::Look` defaults to today's drawing,
and `Look::default()` draws, lays out and answers tips exactly as before (proved by pixel, see
below). Not seen by a person; run headless on Windows.

## API added (all on `rail::Look`, off by default, each with a `with_*` builder)

| Field | Builder | Default | Does |
|---|---|---|---|
| `icon_inset: Option<f32>` | `with_icon_inset(12.0)` | `None` | An expanded row's icon starts this far in (centre = inset + icon / 2), the label 12 after it. `None` keeps the icon at the collapsed centre (24) in both states. A collapsed row, or a rail below half way, is not changed (the icon steps from the one place to the other where the labels appear, as Purge's own drawing does) |
| `pad_top: Option<f32>` | `with_pad_top(4.0)` | `None` (= `pad`) | The space above the first row; the sides and the foot keep `pad`. It moves `layout`, so `hit` and the accessibility bounds follow; Purge can drop its raised `rows_area` |
| `translucent_hover: bool` | `with_translucent_hover()` | `false` | Hover is the text colour at 6 % laid over what is beneath (the wash shows through), press 10 %. Under a contrast palette, or `Look::high_contrast`, a 1 DIP outline in the palette's accent (Highlight) and no fill, for hover and press |
| `muted_floor: Option<f32>` | `with_muted_floor(4.5)` | `None` | The muted count and the collapse row's ink keep this contrast against what they lie on (the background at the row's top and at its bottom, then the hover, press or selected fill): left as it is when it reads, else lifted toward `text` in twentieths only as far as needed. With `Background::None` the ground is taken to be `pal.title` |
| `rule_inset: Option<f32>` | `with_rule_inset(9.0)` | `None` (16 high, centred) | The accent rule stops this far short of the row's top and bottom (9 on a 36 row is the mockup's 18 high) |
| `pill_h: Option<f32>` | `with_pill_h(16.0)` | `None` (the toolkit's badge) | The accent count's pill is this high and round, `max(text + 12, h)` wide rounded to whole pixels, set 12 in from the right edge. Still inverted on a row selected in the accent |
| `count_text: Option<f32>` | `with_count_text(11.5)` | `None` (`text - 1.5`) | The size of a muted count and of that pill's text |
| `fold_icon: Option<f32>` | `with_fold_icon(15.0)` | `None` (`icon`) | The collapse row's glyph size; with `icon_inset: 12` its centre is 19.5 and its label starts at 39, the mockup's |
| `tips_expanded: bool` | `with_tips_expanded()` | `false` | TK-2c: `Rail::tip` and `tip_shown` also answer while expanded, for an item whose label is not empty: the label as it is (no count, the row shows it) and the shortcut, anchored as a collapsed row's is (the row stretched to the rail's right edge), so `Tip::place` puts it right of the rail. No tip for the collapse row (its words are on it; the mockup gives it no title), for an item with no label, or for an id that is not a row. The collapsed tip is unchanged |

Unusable numbers (NaN, infinite, negative; zero where a size) in any `Option` are `None`.

## The values for Purge to pass

```rust
Look {
    icon: 16.0,
    text: 13.5,
    high_contrast: hc, // cx.high_contrast(), as before
    background,        // Flat / Wash, as before
    ..Look::default()
}
.with_icon_inset(12.0)
.with_pad_top(4.0)
.with_translucent_hover()
.with_muted_floor(4.5)
.with_rule_inset(9.0)
.with_pill_h(16.0)
.with_count_text(11.5)
.with_fold_icon(15.0)
.with_tips_expanded()
```

Then lay the rail out in the sidebar itself (no raised area), call `Rail::draw`, and read
`tip_shown` for the card in both states.

## Departures from what Purge draws, and why

- **`Look` fields, not only builders.** `Look` is not `#[non_exhaustive]` (Purge builds it with
  `Look { .., ..Look::default() }`, which a non-exhaustive struct would forbid outside the crate),
  so the opt-ins are public fields like the ones PR #218 added, plus builders. A caller that builds
  `Look` by a literal with every field and no `..Look::default()` would not compile after this
  change; none in the applications that pin this repository does (mdview and mdedit do not use
  the rail; Purge uses `..`). The one such literal in the crate's own tests got `..Look::default()`.
- **The floor is not Purge's `wash_muted` then `legible_muted`.** Purge first lifts `muted` half
  way to `text` over Bold's wash and then to 4.5 : 1. The toolkit lifts from `muted` only as far as
  4.5 : 1 needs, so it can be a shade fainter than Purge's on a wash while still reading at 4.5 : 1
  at both ends of the row. Tell the toolkit if the half-way lift is wanted as a design choice.
- **A count is written with the toolkit's separators** ("1,234"); the mockup writes the digits.
  Unchanged from Purge's own note in its request.
- **The wash under a row is its linear mix at the row's top and bottom**, which is what
  `Painter::gradient` paints to within a colour step; the floor checks both ends. Purge samples one
  point at the row's middle.
- **The outline under a contrast theme** is a stroke of 1 DIP inset half a DIP (Purge's is a
  1 device pixel frame filled with the ground first); it does not paint over the wash.
- **The expanded tip leaves out the collapse row.** The mockup's `title` is on the page buttons
  only. Say if the collapse row should have one.

## Verified

- The existing drawing is kept byte for byte: a copy of the old `draw`, `layout` and `tip` sits in
  `rail_looks_tests.rs`, and `without_the_opt_ins_the_rail_draws_pixel_for_pixel_as_it_did`
  compares the new `draw` with it over light, dark, high-contrast light and dark, scales 1 and
  1.5, expanded and collapsed, three backgrounds, the high-contrast flag on and off, and four
  states (selected; hovered; held with the keyboard elsewhere; selected hovered with the keyboard
  on the collapse row): 384 drawings. Layout and tips are compared with the old ones on five areas
  including degenerate ones.
- Each opt-in: the icon against the same glyph drawn alone at the expected centre (light, scales 1
  and 1.5); the rows' places with a top pad and the hits that follow; translucent hover against
  the mix of the unhovered pixel (flat, wash, 6 % and 10 %), the outline under both contrast
  palettes and under the flag; the floor as a function (minimal, 3, 4.5 and 7 : 1, all four
  palettes and a faint one, every ground), the grounds against the painted pixels, and the drawn
  ink against the unlifted ink; the rule's and the pill's extents by pixel; a count's size; the
  expanded tip (text, no count, shortcut, anchor, placement beside the rail, hover over keyboard,
  nothing for an unlabelled row, the collapse row, a blank label or an unknown id); nonsense
  numbers (NaN, infinities, negatives, 1e9) in every field; every opt-in at once stays inside its
  area. No test depends on a font's widths.
- Specimens: `cargo test --release -p mdshared-ui rail_looks_sheet -- --ignored` (folder from
  `RAIL_LOOKS_OUT`, else `target/specimen`): the default look above Purge's values, expanded flat,
  expanded on a wash and collapsed, in four palettes at 100 % and 150 %.

## Not verified

- Not seen by a person. The agent looked at the specimens (see the pull request) and compared them
  with the mockup's rail CSS by eye and by the numbers; the mockup was not rendered next to them.
- Purge was not built with this: `Rail::draw` was not compared against Purge's own row painter,
  and Purge's pin was not moved. The contrast floor differs from Purge's two-step lift (above).
- Not run on Linux or macOS (CI will). Not run: a screen reader on the tip.

## Run

On Windows, in release: `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets
-- -D warnings`; `cargo clippy --release -p mdshared-ui --all-targets --features
recycle,media-session,notify,a11y,host,term -- -D warnings`; `cargo test --release -p mdshared-ui
--features recycle,media-session,notify,a11y,host,term rail` (129 passed, 3 ignored; 29 of them
new in `rail_looks_tests.rs`); `bash .github/scripts/check-catalogue.sh`; `bash
.github/scripts/check-unsafe.sh`; the sheet test with `--ignored` (eight PNGs). Not run: the rest
of the ten CI commands in `AGENTS.md` (the whole-workspace test run, the `host`-only and
`mdshared-md-preview` and no-default `mdshared-app` clippy runs; this change touches only `rail`),
anything on Linux or macOS, Purge itself.
