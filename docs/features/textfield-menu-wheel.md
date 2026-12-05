# Text field edit menu wheel direction

The owner approved this behaviour change for every application on 2026-12-05. When a
`FieldInput` edit menu is taller than its window, a downward wheel turn reveals later rows,
matching the text area's menu and dropdown fields. This applies to both the ordinary menu and
the menu with Undo and Redo rows; the hosted event route uses the same `FieldInput::wheel`.

On Windows, the regression test was observed failing before the fix and passing afterward.
The ten checks in AGENTS.md and the catalogue and unsafe scripts passed. The menu has not been
seen by a person; Linux and macOS have not been run locally.
