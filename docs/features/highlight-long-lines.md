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
  characters. A cut is looked for in the second half of the piece, the last of the best kind:
  outside double quotes after a space before a letter; outside double quotes after a space or
  a closing `;` `,` `)` `}` `]`; the same two inside double quotes; else the plain character
  count. Double quotes are followed from the line's start, a backslash inside them escaping
  the next character. One double quote that opens no string (`'"'`, a quote in a comment or a
  regular expression, a line that starts inside a multi-line string) turns this around for
  the rest of the line. So a piece rarely starts with `#`, `-`, `>`, a digit or an indent that a
  grammar would read as the start of a block, and rarely inside a string. Every cut is on a
  char boundary, and every piece but the last holds more than half of the size, so the number
  of pieces is linear in the line's length.
- **State.** Each piece is run as a line of its own (syntect gets a `\n` after it), from the
  state the piece before it left; the first from a copy of the state at the line's start. A
  block comment or a Rust string that crosses a cut goes on into the next piece. Leaving the
  `\n` out of a cut piece was tried and changed nothing: syntect's `$` matches at the end of
  the text it is given, so a cut is a line end to the grammar either way. That is why cuts are
  kept outside double quotes: JSON, JavaScript, C and Python strings end at a line end, and a
  cut inside one would turn string and code colours inside out after it. The state after the
  whole line is the state before it, exactly as without the opt-in, so every other line, and
  `advance`, which passes over long lines as before, are unchanged.
- **Known limits.** A colour that runs to the end of a line, such as a `//` comment, stops at a
  cut, and so does a string longer than half a piece in a language whose strings end with the
  line. In TOML a piece starts as a line does: a value cut from its key is coloured as a key,
  and a piece starting with `[` as a table header. TOML lines over 1,000 characters are rare,
  so the TOML scanner's context is not carried across a cut. A stray double quote, as above,
  sends cuts into strings for the rest of its line.
- **Kept work.** The spans of each long line are kept by line and handed out again until
  `invalidate_from` reaches the line or `set_dark` changes the theme; `long_lines` forgets
  them. After each `spans` call the kept spans are cut back to about 262,000 (about 3 MiB),
  the line farthest from that call's range first; the lines of the last two different ranges
  asked for are never dropped, so an editor's view and its minimap, asked for in turn, do not
  drop each other's lines. A `spans` call that stops at its deadline also keeps the lines it
  made, and the next call for the same range goes on from there. A call for another range
  that runs drops it, and so do `invalidate_from`, `set_dark` and `long_lines`; a call that
  returns at once (past the frontier, for no lines, on a plain text) leaves it. mdedit's worker asks again with a doubled slice after each `None` (8 ms up to 2 s).
  Without this, each retry threw its work away: 8 + 16 + 32 + 64 + 128 ms for one 50,000
  character line, and a view whose long lines needed more than 2 s together was never
  answered. Now every call moves on by at least one line, and no long line is made twice. The
  resumption is part of the opt-in: without `long_lines`, `spans` behaves exactly as before.
- **Edits.** `invalidate_from` drops the kept spans of every long line at or after the edited
  line, since the state they were made from may have changed. So each long line below an edit
  that is shown again, in the view or the minimap, is made again at the cost below. While
  someone types above long lines, their colours below the caret settle a moment after typing
  pauses, the more so the more long lines are on screen.
- **Cost.** Paid only when `spans` are asked for the line, and once until an edit reaches it
  or the theme changes. Linear in the coloured length: about 2.5 to 4.5 µs a character for Rust
  and minified JavaScript, 0.1 to 1.6 µs for Markdown. Measured with the ignored test `long_line_timing` (release build, Windows, a busy
  machine, best of three, a fresh highlighter each time, so nothing kept):

  | line | 5,000 chars | 20,000 | 50,000 | 250,000 (50,000 coloured) |
  |---|---|---|---|---|
  | Markdown, dense inline markup | 15 ms | 37 ms | 67 ms | 71 ms |
  | Markdown, backticks left open | 22 ms | 39 ms | 71 ms | 71 ms |
  | Markdown, only `[` | 4.5 ms | 17 ms | 47 ms | 42 ms |
  | Markdown, only `*` | 0.6 ms | 2.2 ms | 5.3 ms | 5.4 ms |
  | Markdown, only `<` | 7.5 ms | 22 ms | 54 ms | 55 ms |
  | Markdown, only backticks | 1.5 ms | 7.2 ms | 19 ms | 17 ms |
  | Markdown, prose | 2.7 ms | 9.9 ms | 23 ms | 23 ms |
  | Rust statements | 12 ms | 47 ms | 124 ms | 121 ms |
  | Rust, a string left open | 6.3 ms | 13 ms | 13 ms | 13 ms |
  | minified JavaScript | 14 ms | 55 ms | 141 ms | 141 ms |

  On a busier run the same Rust and JavaScript rows came out up to about 1.5 times higher
  (JavaScript 219 ms at 50,000).

  The earlier figure of 15 to 20 ms for a 150 to 200 character Markdown line is a fixed cost of
  the first line of a paragraph (one of the grammar's lookaheads, about 10 to 20 ms once the
  line passes about 150 characters), not a cost that grows with the length: a 5,900 character
  line of the same markup parsed whole took 16 ms. A piece carried on from the one before it
  does not pay it again.

## Why not a field of `Limits`

`Limits` has public fields, so an application may build it with a literal; a new field would
break that. The opt-in is a builder method that defaults to off, as the toolkit's rule asks.

## Verified

`cargo test --release -p mdshared-highlight` on Windows:

- An over-limit Markdown and Rust line are plain by default, and coloured past the old cut and
  past two pieces with the opt-in.
- A line within one piece gets exactly the viewer's `tokens` colours. So does minified JSON and
  JavaScript cut into pieces, whose strings hold spaces: the cuts fall outside them.
- A Rust string and a Rust block comment across a cut keep their colour on both sides, as
  `tokens` gives them.
- The cap leaves the rest in the foreground.
- The lines after a long line are the same with and without the opt-in, from a checkpoint too.
  The long line, parsed whole, would leave a block comment open.
- Lines within the limit are the same with and without it.
- A range of mixed lines asked for again and again with a deadline already passed finishes,
  from the frontier and from a checkpoint, with each long line made once.
- Long lines are made once across ranges, made again from the edited line on after
  `invalidate_from`, and all made again in the new colours after `set_dark`.
- The kept spans are cut back farthest first, never inside the last two ranges asked for.
- The work of a stopped call is not used for a range with another start, nor after an edit of
  a line it had made; a resumed call leaves the frontier, the checkpoints and the frontier's
  state right, also with `advance` run between the stopped call and its retries.
- Turkish, CJK with emoji and mixed text cut on char boundaries in Markdown, Rust, Python,
  TOML, Kotlin and TypeScript.
- `cut_piece` against the cut rules, the quotes and the piece-count bound.

Each of these but the within-the-limit one (a guard of the default) was seen failing with its
part of the change undone. Linux and macOS: run by CI only. Not seen by a person in an
application: mdedit has not moved its pin to this commit.
