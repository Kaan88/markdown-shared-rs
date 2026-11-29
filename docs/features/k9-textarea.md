# A multi-line plain text area with undo and find (`textarea`, 2026-11-29, `feat/k9-textarea`, roadmap K9)

`mdshared_ui::textarea::TextArea` is a multi-line plain text area for a mail body, notes, a
signature, a multi-line setting or a prompt. The owner chose the full form of K9: wrapping,
scrolling, selection, undo, input methods, and find with replace. One struct owns the text,
the caret and selection, the undo history, the scroll, the find model, its pointer and its
right-click menu. The application owns the focus, the frame, the find bar and the loop.

## Decisions

- **One engine, shared with the field.** A visual line is hit-tested and its caret placed by
  `textfield`'s shaped line (`textfield::line::Line`, now built for any line of a wrapped
  layout with `Line::of`), so carets sit on the same cluster edges and bidi sides as in a
  field. Ctrl+arrows and Ctrl+Backspace use the field's word rule (`textfield::prev_word` /
  `next_word`, now crate-internal free functions that the field's methods call). The menu is
  worded by `EditLabels` and the clipboard goes through the field's calls (its `Clipboard` trait
  is now `pub(crate)`). Clicks are counted by `clicks`, the menu is a `submenu::Cascade`, and the
  bars are `scroll`'s overlay bars. Paragraphs are shaped by the window's `Gfx` in its layout
  cache (`Gfx::area_layout`, a crate-internal wrapper of the cached `layout_wrapped`), shaped
  once in black and drawn in any colour (`Painter::draw_layout_tinted`, over
  `TextEngine::draw_layout_clipped_tinted`). No second text engine.
- **Paragraphs, visual lines, and a fixed line height.** The text keeps `\n` breaks: input turns
  `\r\n`, `\r`, U+2028, U+2029 and U+0085 into `\n` and drops control characters other than the
  tab. Each paragraph is shaped on its own with the paragraph line height (1.45 times the size),
  so a paragraph of `n` visual lines is `n` lines tall and an empty one is one line. Wrapping
  breaks words that do not fit between clusters (`Wrap::Anywhere`); without wrapping a very wide
  column gives the same line height and a horizontal scroll.
- **Tabs are columns.** A tab is drawn as spaces up to the next multiple of the tab width,
  columns counted in chars from the paragraph's start. That is exact in `Face::Mono` and close
  in a proportional face. Parley has no tab stops, so the expansion is in the shaped string, and
  each shaped paragraph maps text bytes to display bytes and back (a hit inside a tab goes to
  the nearer side).
- **Large texts.** A paragraph index (the start of each paragraph) is updated by every edit,
  in place, with a splice and a shift. Only the paragraphs a call needs are shaped: those it
  draws, and those it walks over to move a screen. Their heights and widths are kept per
  paragraph, keyed by the face, size, scale, wrap width and tab width, and paragraphs never
  shaped count with an estimate from their length. The scrollbar's thumb may move a little the
  first time the text is scrolled through; nothing jumps on screen. One paragraph is shaped
  whole, so a single paragraph of hundreds of kilobytes with no line break costs its shaping on
  each edit. That limit is written down, not solved.
- **The scroll is a byte.** The view's top is the byte at the start of its top visual line and
  how far into that line it starts. An edit moves the byte as it moves the text. A new width,
  face or scale reshapes the paragraph and finds the line holding that byte, so the text at the
  top stays at the top when the window is resized (tested at four widths).
- **Graphemes.** Left and Right, Backspace and Delete step whole grapheme clusters (an accent
  with its letter, a joined emoji, a flag), with `unicode-segmentation`'s `GraphemeCursor` over
  the paragraph. Backspace takes the whole cluster too, not one code point. A caret set from
  outside (`select_range`, `set_caret`) is moved back to a cluster boundary.
- **Keys.** Up and Down move by visual line and keep a goal x. Home and End go to the ends of the
  visual line, and End at a soft wrap stays on its line (the caret's side is kept as a parley
  affinity). Page Up and Page Down move the caret and the view by the view's height less a line.
  Ctrl+Up and Ctrl+Down scroll by one line. Enter inserts a break. Ctrl+Enter is the caller's
  ("send"). **Tab inserts a tab character by default**; `TabKey::Spaces` inserts spaces to the
  next stop, and `TabKey::MoveFocus` leaves Tab to the caller. Shift+Tab and Ctrl+Tab are always
  the caller's. Escape is always the caller's. While an input method composes, Enter and Escape
  are taken and do nothing, because they are the input method's.
- **Keys on a Mac.** The area reads keys through `keys::text_key`, as the field does:
  Option+Left, Right, Backspace and Delete go by word, Command+Left and Right to the line's ends,
  Command+Up and Down to the text's ends. So the Mac has no Ctrl+Up/Down line scroll.
- **Undo.** A step is the edits of one action, with the caret and selection before and after.
  Typing in one place joins the last step until the caret moves, until a line break or another
  kind of edit, or until a word starts after a space (so undo takes a word at a time). Runs of
  Backspace and runs of Delete join the same way. Paste, cut, replace and replace all are one
  step each. A step of many edits (replace all) is applied in one pass over the text, so undoing
  24,000 replacements takes 4 ms, not 24,000 moves of a megabyte. The history is bounded: 500
  steps and 32 MiB of removed and inserted text. `textfield` has no undo, so this is new rather
  than shared.
- **Paste is bounded.** The area reads at most `MAX_PASTE_BYTES` (4 MiB) and refuses a longer
  clipboard text, as the field refuses one past its 64 KiB. It is plain text, cleaned as typed
  text is. The maximum length (in chars, kept as a running count) cuts typing and pasting on a
  cluster boundary. A text set longer than the maximum stays as it is and can only get shorter.
  What fits in part replaces the selection; when nothing fits, nothing changes and the
  selection stays. A clipboard with nothing to paste (none, empty, only control characters)
  changes nothing either, and Ctrl+V is then left to the caller (`Outcome::Unused`).
  On Linux a clipboard that holds no text at all cannot be told from one too long to read, so
  there Ctrl+V answers `Taken`; nothing changes either way.
  Replace and replace all are not cut: one that would make the text longer than the maximum is
  refused whole (replace all replaces all or none), because a cut one would leave a word half
  written. `replace_range` is not limited.
- **An empty commit is not a delete.** An input method may commit an empty string, and committed
  text of only control characters cleans to nothing. Both end the composition and leave the text
  and the selection alone, as `textfield` does. `insert("")` is the explicit call that deletes
  a selection.
- **A change of the text ends a held press**, and `set_text` also closes the edit menu: both
  held things that belong to the old text.
- **Composing over a selection.** The selection stays marked beside the preedit, so what a
  commit will replace shows. A paragraph measured with a preedit is measured again after the
  preedit goes or moves.
- **Find is a model; the bar is the application's.** No bar in this toolkit is laid out by its
  module, and Barbican will put the bar in its composer's header. So the area keeps the query,
  the options (match case, whole word), and every match as sorted byte ranges, one paragraph at
  most each (a query is cut at its first line break). An edit searches again only the
  paragraphs it touched and moves the later matches (tested against a whole new search after
  pseudo-random edits). Case-blind matching lowers each char (Unicode's lower-case mapping, char
  by char, so `İ` matches `i̇` and "straße" does not match "STRASSE"). An ASCII query over ASCII
  text compares bytes. The current match is not stored: it is the match the selection is
  exactly on, so it cannot go stale. Ctrl+F answers `Outcome::Find`, and the caller opens its
  bar with `find_seed()` (the selection, when it is on one line). F3 and Shift+F3 go to the
  next and previous match, wrapping at the ends. The example draws a bar from two
  `textfield::FieldInput`s and buttons.
- **The host route.** `on_event(cx, area, focused, event)` and `on_timer(cx, area, name)` use the
  window's `Gfx` (`Cx::gfx`). They ask for the area and the edit menu (before and after) to be
  drawn again, and the whole window only once, when a menu has just opened and is not yet
  placed, as `FramedField::on_event` does. With the host managing the input method, a preedit
  is dropped on `ImeDisabled`, when the area loses the keyboard and when the menu opens, and a
  key with text but no name (the emoji panel) is typed. `route(gfx, area, focused, mods, now,
  event)` is the same without a window. The application sets the IME focus from `draw`'s caret
  rectangle, as it does for a field.
- **Accessibility.** `a11y::text_area(label, author, r, value, read_only)` gives a
  `MultilineTextInput` with the text as its value, settable unless read-only, as
  `a11y::text_input` is a field's. The text ranges a reader walks by line and word (UIA's Text
  pattern) and the caret's place in them are left for K12.

## API added

- `textarea::{TextArea, Area, AreaColors, Outcome, MenuAction, TabKey, FindOptions,
  FindStatus}`, the constants `MAX_PASTE_BYTES`, `MAX_UNDO_STEPS`, `MAX_UNDO_BYTES`,
  `DEFAULT_TAB_WIDTH`, `GUTTER` and `TEXTAREA_TIMER`; the methods are listed in the catalogue's
  row.
- `a11y::text_area`.
- The example `textarea` (feature `host`): a compose window with a find bar (`-- --big` opens a
  megabyte).
- Crate-internal only (no public change): `textfield::{prev_word, next_word}`,
  `textfield::line` (`Line::of`, `Line::empty`), `textfield::context::{Clipboard,
  SystemClipboard}`, `Gfx::area_layout` and `Painter::draw_layout_tinted`.
- A dependency: `unicode-segmentation = "=1.13.3"`. It was already in `Cargo.lock` (the Markdown
  crates bring it in) and has no dependencies of its own.

No existing signature, public field or drawing changed. The field's word steps are the same
code, moved into free functions that the methods call.

## Performance (release, Windows, 1.1 MB in 20,001 paragraphs, an 800 by 600 view)

Two runs, on a desktop that was busy with other builds:

| What | Time |
|---|---|
| First draw (shapes one screen) | 5.3 to 14.3 ms |
| A keystroke in the middle of the text, then a draw | 0.37 to 0.39 ms |
| Backspace, then a draw | 0.36 to 0.40 ms |
| Page Down, then a draw | 0.38 to 0.40 ms |
| A wheel notch, then a draw | 0.29 to 0.30 ms |
| A step of a scrollbar thumb drag, then a draw | 1.0 ms |
| Ctrl+End, then a draw | 0.28 to 0.40 ms |
| Find, case-blind, ASCII ("dolor", 24,000 matches) | 1.7 to 3.2 ms |
| Find, match case (no match) | 0.15 to 0.20 ms |
| Find, a non-ASCII query ("çay") | 1.8 to 3.4 ms |
| A keystroke with find active, then a draw | 0.40 to 0.42 ms |
| Replace all (24,001), and its undo | 3.1 to 4.4 ms |

From `cargo test --release -p mdshared-ui --features host --lib textarea::perf_tests --
--ignored --nocapture`. The test that always runs checks the shaping itself: one screen shapes
fewer than 40 paragraphs, a keystroke at most 2, Ctrl+End fewer than 120 in all, and a find none.

## What was run and what was not

- Tests: 77 in `textarea` (buffer, edits and undo, find, keys, pointer, drawing by pixels, the
  host route and the shaping count), plus the `a11y` node's test. Pseudo-random checks: the
  paragraph index against a count, undo-all and redo-all after 300 random edits, and find's
  matches against a whole new search after 600 random edits, and 300 seeds of 60 mixed edits,
  replacements and finds over text that is awkward to fold and cut. Nonsense input: a NaN, infinite,
  zero or negative area and size, an empty text, a zero-width view.
- `cargo test -p mdshared-ui --features host --lib`: all passed. The release runs and clippy are
  listed in the commit messages.
- `textarea_sheet` (ignored) writes `target/specimen/textarea.png` and `textarea-150.png`. It
  was run and the agent looked at the image (tab stops, find marks, the current match); the owner
  has not.
- The example builds and ran for two seconds on Windows (`-- --seconds 2`, and with `--big`):
  the window opened and closed. On the line of Japanese text parley printed "ICU4X data error:
  No segmentation model for complex script: Chinese/Japanese" to stderr. Its bundled data has no
  dictionary for those scripts, so it breaks such a line without one. That is parley's, not this
  module's. It was not run interactively, and nobody has typed in it, used an input
  method in it (Japanese, Chinese, Korean, Win+., dead keys) or resized it by hand. Not seen by
  a person.
- Linux and macOS: the only platform part is the key mapping above. CI runs the tests there; two
  key tests failed on macOS because they sent Command where a Mac uses Option, and were fixed
  from the log. The fix was type-checked for `x86_64-apple-darwin` on Windows, not run on a Mac.
- Accessibility: the node was not tried with Narrator.
