# A splitter pane that folds to a strip (`Splitter::collapses_to`, 2026-11-29, `feat/outline-tree`)

**Why.** Barbican's sidebar folds down to a strip of icons instead of vanishing.

**Design.** A builder beside `min` and `snaps`, 0 by default, so a splitter made without it is
unchanged (tested against a copy of the old rule under pseudo-random drags). A closed pane keeps
its strip; the cut, and the handle with it, lie at the strip's inner edge and are hit, pressed
and dragged there. Under a drag a pane that `snaps` closes half way between its least size and
the strip and stays closed while the pointer is inside the strip; dragging out reopens it at its
least size, as from 0 today. The settings line does not carry the strip (that is the
application's layout). `splitter::draw` draws the hairline for a pane closed to a strip, since
the pane is no longer empty.

**API added.** `Splitter::collapses_to(side, px)`, `Splitter::collapsed_size(side)`.

**Verified.** Windows: 8 unit tests (2 new: hits and drags on both sides and both axes, nonsense
sizes; a strip of nothing against the old rule), fmt, both clippy runs. Not run: Linux, macOS.
Not seen by a person.
