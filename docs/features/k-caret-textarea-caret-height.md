# K-caret: the text area's caret is as tall as the text under a tall line (2026-12-02)

mdmail reported that `TextArea::caret_rect` took its height from the whole line box. With
`line_height(1.6)` at 14 px that is a 22.4 px caret over about 13 px of letters.

- With a line height of the caller's (`TextArea::line_height` / `set_line_height` to anything
  but the default 1.45), the caret is 1.25 times the size, as `TextField` draws its caret,
  centred on the line, and never taller than the line. Selection bands, scrolling the caret
  into view and the line pitch still use the whole line box.
- An area that never sets a line height, or sets exactly 1.45, draws its caret as before:
  the whole line box. `line_height` promised that such an area draws as it always did, and it
  still does (the existing pixel test passes).
- `caret_rect` (used for `Cx::set_ime_focus` and the Shift+F10 menu) gives the same, smaller
  rectangle, so an input method's window sits by the letters.

Run on Windows: `cargo test -p mdshared-ui --lib textarea` (81 pass; one new test, and the
two line-pitch tests now read the line box around the centred caret). Not run: Linux and macOS
(CI), a real mdmail window. Not seen by a person.
