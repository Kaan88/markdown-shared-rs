# A fixed Information fill for status badges

Purge's Available chip needs the fixed Information blue independently of its state tone.
`StatusBadge::info_fill(InfoFill::Fixed)` selects that fill for any tone: `#EEF5FC` on light
palettes and `#1B2A33` on dark palettes. The line mixes the selected fill 45% towards the
tone's original ink; the ink is adjusted once for legibility on that fill. `InfoFill::Accent`
is the default and keeps the tone's usual colours. High contrast retains its existing colours.
Width and glyph placement do not change.
Neutral and Outline look identical with `Fixed`: both use the same muted ink with that fill.
`status_colors` describes the default colours, not those of a badge using `Fixed`.

## What was run and what was not

On Windows, all ten AGENTS.md Cargo checks passed, as did the catalogue and unsafe scripts.
The focused badge tests passed (20 passed, one ignored). Both regression tests failed before
the colour fixes: one on the adjusted ink, the other on the border. The drawing has not been
seen by a person. Linux, macOS and Purge with its pin moved were not run locally.

After strengthening the default-drawing comparison with the pre-#282 colour calculation,
the focused test, all ten AGENTS.md Cargo checks and both repository scripts passed on Windows.
Linux, macOS and Purge with its pin moved were not run; the drawing was not seen by a person.
