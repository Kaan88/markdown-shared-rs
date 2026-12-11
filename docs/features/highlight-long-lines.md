# Long lines coloured in pieces (`LineHighlighter::long_lines`)

`mdshared_highlight::incremental::LineHighlighter` leaves a line longer than its language's
`Limits::max_line_chars` plain: 200 characters for Markdown, 1,000 for code. In an editor a long
Markdown paragraph, written on one line, therefore loses all its colours (mdedit's "very long
lines lose their colours"). That stays the default.

## The opt-in

```rust
let h = LineHighlighter::new(language, dark, lines, bytes).long_lines(LONG_LINE_CHARS);
```

With `long_lines(max_chars)`, a line over the limit is coloured up to `max_chars` characters;
the rest of it is one span in `foreground`. `LONG_LINE_CHARS` (50,000) is the suggested cap, and
0, the default, keeps such lines plain. `long_line_chars()` reads it back. Call it when the
highlighter is made.

- **Pieces.** The coloured part is cut into pieces of at most `LONG_LINE_PIECE_CHARS` (10,000)
  characters. A cut is looked for in the second half of the piece, from its end: first after a
  space before a letter, so the next piece starts with a word and never with `#`, `-`, `>`, a
  digit or an indent that a grammar would read as the start of a block; then after a space or a
  closing `;` `,` `)` `}` `]`; else at the plain character count. Every cut is on a char
  boundary, and every piece but the last holds more than half of the size, so the number of
  pieces is linear in the line's length.
- **State.** Each piece is run as a line of its own (syntect gets a `\n` after it), from the
  state the piece before it left; the first from a copy of the state at the line's start. A
  block comment or a string that crosses a cut stays one. A colour that runs to the end of a
  line, such as a `//` comment, stops at a cut, which is why the pieces are long. The state
  after the whole line is the state before it, exactly as without the opt-in, so every other
  line, and `advance`, which passes over long lines as before, are unchanged.
- **Cost.** Paid only when `spans` are asked for the line. Linear in the coloured length.
  Measured with the ignored test `long_line_timing` (release build, Windows, a busy machine,
  best of three):

  | line | 5,000 chars | 20,000 | 50,000 | 250,000 (50,000 coloured) |
  |---|---|---|---|---|
  | Markdown, dense inline markup | 15 ms | 37 ms | 67 ms | 71 ms |
  | Markdown, backticks left open | 22 ms | 39 ms | 71 ms | 71 ms |
  | Markdown, prose | 2.7 ms | 9.9 ms | 23 ms | 23 ms |
  | Rust statements | 12 ms | 47 ms | 124 ms | 121 ms |
  | Rust, a string left open | 6.3 ms | 13 ms | 13 ms | 13 ms |
  | minified JavaScript | 14 ms | 55 ms | 141 ms | 141 ms |

  The earlier figure of 15 to 20 ms for a 150 to 200 character Markdown line is a fixed cost of
  the first line of a paragraph (one of the grammar's lookaheads, about 10 to 20 ms once the
  line passes about 150 characters), not a cost that grows with the length: a 5,900 character
  line of the same markup parsed whole took 16 ms. A piece carried on from the one before it
  does not pay it again.

## Why not a field of `Limits`

`Limits` has public fields, so an application may build it with a literal; a new field would
break that. The opt-in is a builder method that defaults to off, as the toolkit's rule asks.

## Verified

`cargo test --release -p mdshared-highlight` on Windows: an over-limit Markdown and Rust line
are plain by default and coloured past the old cut and past two pieces with the opt-in; a line
within one piece gets exactly the viewer's `tokens` colours; the cap leaves the rest in the
foreground; the lines after a long line (one that, parsed whole, would leave a block comment
open) are the same with and without the opt-in, from a checkpoint too; lines within the limit
are the same with and without it; Turkish, CJK with emoji and mixed text cut on char boundaries
in Markdown, Rust, Python, TOML, Kotlin and TypeScript; `piece_end` against the cut rules and
the piece-count bound. Each of these but the within-the-limit one (a guard of the default) was
seen failing with its part of the change undone. Linux and macOS: run by CI only. Not seen by a
person in an application: mdedit has not moved its pin to this commit.
