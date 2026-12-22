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
- **Signs joined to an emoji.** In a shrugging man, a health worker or a pirate flag the part after
  the joiner is a symbol of one cell (the sign for man, for instance), made an emoji only by the
  `U+FE0F` after it. It joins when it arrives, without waiting for the selector, so the forms
  written without one take two cells as well. Only emoji join: letters with a joiner between them,
  as in Sinhala and Hindi, stay characters of their own.
- **The last column.** A mark joins the character the cursor stands on only while the cursor has
  not moved since writing it. A resize keeps that; any cursor move ends it.
- **What is dropped.** Direction marks, zero-width spaces, stray tags and repeated variation
  selectors, which a copy would carry along unseen. A character keeps at most 64 bytes of marks.
- **Drawing.** The cluster is shaped as a whole and kept like a single character. Joined emoji
  the fonts have no single picture for would run over the neighbours, so only the first is drawn.
  A mark that is in no font is left out. Any other cluster that its marks make wider than 1.6
  times its cells (a letter with a vowel sign beside it) is drawn smaller; a letter that is that
  wide by itself keeps its size.

Known limits:

- A program that adds up the widths of single characters counts more for a skin tone or a joined
  emoji than the terminal does, and its line is then off.
- Windows' ConPTY does so itself. Measured on build 26300: its own cursor is at 4 after a thumb
  with a skin tone, 8 after a family of three and 2 after `e` with a combining accent. It passes
  the text on unchanged, so a line written in one go is right. A program that asks the console
  where the cursor is gets the console's count, and one that places the cursor through the console
  can miss: after the family the console sends a move worked out from its own count, which lands
  six columns short here. The old widths were nearer to the console's for a family, decomposed
  Korean and some Bengali signs, and further off for a heart with `U+FE0F` and newer emoji.
- Some vowel signs (Bengali and Tamil `aa`) take no cell of their own in the Unicode data. They had
  one before, so such a syllable now has one cell and is drawn small.
- Marks cost memory: up to 64 bytes of text for each character, also in the scrollback. Output made
  for it could reach about 190 MB in 10,000 lines of 200 columns (worked out, not measured).
- The two letters of a flag stay two characters of one cell each.
- An emoji picture in a cell of one (a heart with no `U+FE0F`) is wider than the cell. 91 emoji
  written without `U+FE0F` (a desktop computer, a hot pepper) had two cells before and have one now,
  as the Unicode data says, so they are among these.

Run on Windows: the tests of `mdshared-term` and `termview`, and once, by hand, every line of
Unicode's `emoji-test.txt` 17.0: all 1,614 fully-qualified joined emoji take two cells and read back
unchanged. The sheet (`cluster_sheet`) was
looked at by the agent that wrote it, not by a person. Not run by hand on Linux or macOS, and not
seen in a window.
