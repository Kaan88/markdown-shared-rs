# Read-only selectable text (`mdshared_ui::seltext`, P7)
A paragraph that cannot be edited but can be selected, for the paths, command lines and registry
keys in Purge's details pane. It is one paragraph of the size such a pane shows, a few lines to a
few hundred: every press and drag is given the lines of the whole paragraph (`paragraph_lines`,
linear in the text, about 2 ms for 100,000 chars in release), `draw` builds them on every frame
that shows a selection, and nothing scrolls or is virtualised. It is not a log view; output that
grows without end belongs in a list of rows. `SelectableText` holds the text, an anchor and a caret as byte offsets on char
boundaries, and the drag in progress; `draw` paints the selection behind the paragraph it draws.
No editing, no caret, no clipboard and no clock: Ctrl+C answers `Action::Copy(text)` and the
caller puts it on the clipboard, and the context menu's items carry the same `Action`s.
The lines come from the new `Painter::paragraph_lines`, which reads the parley layout
`paragraph` already builds and returns each line's byte range, its y and height, and the x of
every char boundary from the same run advances. Hit testing and the highlight therefore use the
drawn glyph positions rather than a second shaping of the text. The model keeps the lines last
given to `press` or `drag` for the keys; the caller must give it fresh ones with `set_lines` after
a resize or a font change.
Two clicks select a word with the classes `textfield` uses; three select the whole logical line
between its newlines, not one wrapped piece (a whole path or registry value). Shift with the
arrows, Home, End and Up/Down extends the selection, and Up and Down keep the x they started
from. Alt is refused.
Run on Windows: `cargo test --release -p mdshared-ui` (seltext's tests, 28 then and 31 after the
audit's fixes below, its ignored sheet, the new gfx test and the rest of the crate), `cargo fmt --all --check` and the workspace's clippy
with warnings as errors. The pixel test draws a selection in both palettes at scale 1 and 1.5 and checks the
highlight under the selected space and the page under an unselected character.
Not verified: a real pointer and keyboard in a window; a person looking at
`target/specimen/seltext.png`; right-to-left paragraphs (their stops follow parley's runs but no
test exercises them; the keys move in logical order, and the one highlight rectangle per line is
wrong on a line that mixes directions); Linux and macOS (not run here). The UI Automation Text
pattern is not done.

A review against parley 0.12.0 found faults, fixed in a second commit (`paragraph_lines` and
`seltext` were not pinned by any application yet, so both changed):
- `paragraph_lines` takes the colour the paragraph is drawn in, so it reads the cached layout
  `paragraph` draws instead of shaping the text again in black. It is linear in the text: a
  table from byte offset to stop replaces counting chars from the line start for every cluster
  (a 100,000-char line went from 307 ms to 2 ms in release).
- `Line` gained `edges`, one flag per stop: the chars inside a parley cluster ("e" and its
  accent, a joined emoji, a flag) carry the cluster start's x and `false`. A click lands only on
  an edge, and Left and Right step one cluster.
- The caret remembers whether it is at the end of a wrapped line or the start of the next (the
  same byte offset). A click past the end of a line, End, and Up or Down landing at a line end
  keep it on that line; `caret_line` reports which line it is on.
- Two clicks take the char under the pointer rather than the char after the nearest boundary,
  and a line break is a word class of its own. A lone `\r`, U+2028 and U+2029 end a line for
  three clicks, Home and End, as `\n` does.
- Lines that do not fit the text are dropped where they come in, so lines of another text no
  longer panic in `press`, `drag` or the keys.
- Left and Right drop a selection at its left or right end; Shift+Up on the first line and
  Shift+Down on the last go to the ends of the text; Ctrl+Home and Ctrl+End were added; a
  Shift+click after two or three clicks extends from the far edge of the word or line.
- `draw` gives a selected empty line a highlight as wide as a space, and places the highlight
  from the rounded corner of the area as the glyphs are, so they agree at a fractional x.
  Select all is disabled on empty text.

The audit of the Purge fast track (2026-11-25) found more, fixed in a later commit:
- A path could not wrap. `Painter::paragraph` breaks between words only, so
  `C:\Program Files\Mozilla Firefox\...` or a registry key in a narrow card ran past the edge,
  where the clip cut it off out of reach of the pointer; that is P7's main use. `gfx` gained
  `Wrap::{Words, Anywhere}` and `Painter::paragraph_wrapped`, `paragraph_height_wrapped` and
  `paragraph_lines_wrapped` beside the old three, which now call them with `Wrap::Words` (a test
  checks their pixels, height, lines and cache entry against a copy of the old code; the layouts
  of the two modes are cached apart). `Anywhere` sets parley's `OverflowWrap::Anywhere`: a word
  that does not fit a line of its own breaks between two clusters. `SelectableText::with_wrap`,
  `set_wrap` and `wrap` choose it (the default is `Words`, as before), and the new
  `seltext::lines(p, pal, width, face, size, &model)` gives the lines `draw` draws, so a caller no
  longer has to repeat the colour and the wrap. Copy gives the text as it is, with no line break
  where it wrapped. A pixel test draws a registry key in a 130 px area, light and dark at scale 1
  and 1.5: it breaks into lines inside the area, the clip cuts nothing (the drawing equals the
  unclipped one, which has no ink right of the area, where breaking by words has), and a
  selection across the break copies the original text.
- On a line that is only a `\r\n`, Right and Left stood between the `\r` and the `\n` (parley
  marks both as edges there), and without lines the keys stepped into every `\r\n`. Both now
  step over it whole; a test walks Right and Left across three CRLFs, with lines and without,
  and checks End and triple clicks on them.
- The test of `paragraph_lines`' speed asserted 100 ms in release, which a slow runner may miss.
  It now takes the least of five timings at 20,000 and 100,000 chars and checks that five times
  the text takes at most twelve times as long (a quadratic pass takes 25 times), with 2 s as the
  bound for a hang.
- The module doc says what size of text it is for, and what right-to-left text does.
