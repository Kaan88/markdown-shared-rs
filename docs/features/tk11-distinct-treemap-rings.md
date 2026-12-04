# Distinct treemap rings

`TileLook::distinct_high_contrast(true)` opts into an inner hover line and an inset inspected
ring in high contrast, so each differs from the tile outline and selection ring. Outside high
contrast it also substitutes the tile's contrast-picked ink when the accent has less than 3:1
contrast against the fill. It defaults to false and leaves existing drawing unchanged.

## What was run

On Windows, headless: the release treemap filter passed (82 passed, 2 ignored), including the
font-free default pins and the three ring tests. Each ring test also failed when the option was
temporarily disabled. Workspace and full-feature UI release clippy passed with warnings denied.
Linux and macOS were not run; the drawing has not been seen by a person.
