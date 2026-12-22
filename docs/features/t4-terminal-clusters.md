# Joined characters and Unicode widths in the terminal (`mdshared_term`, `termview`, 2026-12-22, `feat/term-clusters`, roadmap T4)

A letter with a combining accent, a Thai or Bengali syllable, an emoji with a skin tone and a
family joined by zero-width joiners are now kept, drawn and copied as one character.

Decisions:

- **Widths from the `unicode-width` crate**, not from a table in the source as first planned (the
  owner agreed on 2026-12-22): a copied table goes stale. The crate has no dependencies of its own.
- **A cell stays small and `Copy`.** `Cell::ch` is the character's first `char`. The rest is kept
  beside the cells by the line, `Line::marks(col)`, so a line without any costs an empty list and
  no public type changed.
- **One character at a time.** The screen joins each `char` as it arrives, also across two feeds,
  to the character before the cursor on that row. `str_width` gives the same count for a whole
  string (tested on 4,000 random mixtures).
- **Growing to two cells.** A character of one cell followed by `U+FE0F` (a heart, a keycap) takes
  the next cell too. In the last column there is no room and it stays one cell wide.
- **What is dropped.** Direction marks, zero-width spaces, stray tags and repeated variation
  selectors, which a copy would carry along unseen. A character keeps at most 64 bytes of marks.
- **Drawing.** The cluster is shaped as a whole and kept like a single character. Joined emoji
  the fonts have no single picture for would run over the neighbours, so only the first is drawn.

Known limits:

- A program that adds up the widths of single characters counts more for a skin tone or a joined
  emoji than the terminal does, and its line is then off.
- Windows' ConPTY does so itself. Measured on build 26300: its own cursor is at 4 after a thumb
  with a skin tone, 8 after a family of three and 2 after `e` with a combining accent. It passes
  the text on unchanged, so output is right, but a program that asks the console where the cursor
  is gets its count.
- The two letters of a flag stay two characters of one cell each.
- An emoji picture in a cell of one (a heart with no `U+FE0F`) is wider than the cell, as before.

Run on Windows: the tests of `mdshared-term` and `termview`. The sheet (`cluster_sheet`) was
looked at by the agent that wrote it, not by a person. Not run by hand on Linux or macOS, and not
seen in a window.
