# A count on each option of a selector bar (Purge's TK-10, 2026-12-04)

Roadmap item TK10.

Purge's Programs tabs read "Apps 27", "Components 1,284". A count pasted into the label was drawn in
the label's weight and colour and was read by UI Automation as part of the tab's name. A selector
bar's options can now carry a count of their own.

## API added (`mdshared_ui::segments`, additions only)

- `Segment<'a>`: a label and an optional count, private fields. `Segment::new(label)`,
  `with_count(n: u64)`, `label()`, `count()`, `count_text()` (the exact string drawn, from
  `mdshared_app::fmt::count`: "27", "1,284"), and `From<&str>`. It is not called `Option` (that
  would hide std's), nor `Tab` (Purge has its own).
- `bar_width_with`, `selector_rects_with`, `draw_selector_with`, `draw_selector_animated_with`,
  taking `&[Segment]`.

The `&str` functions (`bar_width`, `switch_width`, `selector_rects`, `draw_segments`,
`draw_selector` and the two animated forms) are unchanged in signature and now map their labels
through `Segment::from` and call the same private code. The width map that was copied in four
places is one private `widths`. A test compares the `&str` drawings pixel for pixel with a frozen
copy of the old drawing, light, dark and both high-contrast palettes, at scales 1 and 1.5, at
full width and squeezed.

## How it draws

- The option is as wide as its semibold label plus `SEGMENT_PAD` twice, plus, with a count, a gap
  of 6 px and the count's slot.
- The slot is the count's text ("1,284") with every digit replaced by the widest digit of the
  interface face, measured by the painter. Figures are not tabular (the painter has no OpenType
  features; real tnum is Purge's TK-24): the slot keeps the width a function of the number of
  digits. 11 to 12 does not move the bar; 9 to 10 widens it by one digit's slot. The approved
  mockup's `.seg` count is proportional too.
- The count is drawn in the regular face in every state, at 80 % of the label's ink mixed toward
  the real backdrop (the accent under a chosen option, the hover fill, the popup fill). Where
  that would fall under 4.5:1 against the backdrop and the label itself reaches it, the ink moves
  back toward the label's by the least that reaches 4.5:1; a label under 4.5:1 gives its own ink.
  Under motion the backdrop and ink follow the fill and the hover fade, and at rest they are the
  plain ones.
- Label and count are centred as a pair. When they do not fit, the label is elided first and the
  count kept. When not even an ellipsis fits with the gap and the slot, the count goes and the
  label is drawn alone, as before.
- The count is never capped (no "99+" as `Badge::Count` has).
- An option without a count is drawn by exactly the old call.

For the application: give the tab the bare label as its name and `Segment::count_text()` as its
description (`Node::set_description`; see the line added to `a11y::tab`). No new accessibility
API.

## Verified

Tests in `segments_count_tests.rs` (none depends on a font's widths) and one in `a11y_tests.rs`.
The ignored `tk10_sheet` writes
`target/specimen/tk10-seg-{light,dark,hc-light,hc-dark}[-150].png`: the Programs tabs with
counts, Components chosen and Recent hovered, Recent at 10, Apps chosen, large counts, and bars
squeezed to 380, 300 and 200 px.

Run on Windows, headless: `cargo fmt --all --check`; `cargo clippy --release --workspace
--all-targets -- -D warnings`; `cargo clippy --release -p mdshared-ui --all-targets --features
recycle,media-session,notify,a11y,host,term -- -D warnings`; `cargo test --release -p mdshared-ui
--features recycle,media-session,notify,a11y,host,term segments` (38 pass, 2 ignored sheets);
`cargo test --release -p mdshared-ui --features a11y a_tab_with_a_count` (1 pass); `bash
.github/scripts/check-catalogue.sh`; the ignored `tk10_sheet`, its eight PNGs read by the agent
that wrote this (light, dark, both high-contrast palettes, at 100 % and 150 %).

## Not verified

Not seen by a person: only the agent that wrote this looked at the sheet. The rest of the ten
commands of AGENTS.md (the workspace test run, the host, preview-server and no-defaults checks)
were not run for this change, nor `check-unsafe.sh`; Linux and macOS only in CI. Not tried with
Narrator; the name and description are the `a11y::tab` node's, set by the application. Under
high contrast the count's ink is the label's at 80 % where that still reaches 4.5:1, so it is a
little quieter than the label there as elsewhere; the floor is 4.5:1, not 7:1. PURGE-MOCKUP.md
(Purge's repository) was not touched. Real tabular figures are not done (Purge's TK-24).
