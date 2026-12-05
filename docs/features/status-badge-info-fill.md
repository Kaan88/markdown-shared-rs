# A fixed Information fill for status badges

Purge's Available chip needs the fixed Information blue independently of its state tone.
`StatusBadge::info_fill(InfoFill::Fixed)` selects that fill for any tone: `#EEF5FC` on light
palettes and `#1B2A33` on dark palettes. The tone still supplies the line and ink; the ink is
adjusted to be legible on the selected fill. `InfoFill::Accent` is the default and keeps the
tone's usual colours. High contrast retains its existing colours. Width and glyph placement do
not change.

## What was run and what was not

On Windows, all ten AGENTS.md Cargo checks passed, as did the catalogue and unsafe scripts.
The focused badge tests passed (18 passed, one ignored); the fixed-fill test failed to compile
before the option existed. The drawing has not been seen by a person. Linux, macOS and Purge
with its pin moved were not run locally.
