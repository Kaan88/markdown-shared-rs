# Rename in place (`rename`, 2026-11-29, `feat/l5-rename`, roadmap L5)

A text field laid over a row of a list or a cell of a grid to rename the item there, for Barbican's
mail folders and labels and for file panes. It is the toolkit's one editor (`TextField` with
`FieldInput`: clicks, drags, double and triple clicks, edge scrolling, the right-click edit menu,
input methods) with what a rename adds: what is selected first, what ends it, and the check of
the name.

**Model.** A `Rename` is one rename under way. The application makes it when the user asks (F2, a
double click, a menu item), keeps it in an `Option`, gives it every key and pointer event before
the list, and acts on the `Outcome`. `Commit`: rename the item to `Rename::name` and drop it, or
call `Rename::refuse(reason)` to keep the field open (a name already taken). `Cancel`: drop it.
`Refused(Refusal)`: the system's rules refuse the name; the field stays open and `Rename::reason`
holds the reason until the next edit. Enter with the name unchanged is a cancel, so an
application's duplicate check never fires against the item itself. A press outside cancels, or
commits with `Outside::Commit` (a refused name then keeps the field open, so typed text is not
lost); that press is not used, so the application may go on to select the row under it. A lost
window focus ends a drag and closes the edit menu and does not end the rename. Up, Down, Page Up
and Page Down are taken so the list does not move; Tab, function keys and Ctrl/Alt shortcuts come
back unused.

**Selection.** `Select::Stem` selects the text before the last dot (`notes.md` gives `notes`,
`archive.tar.gz` gives `archive.tar`; `.gitignore` and a name without a dot are selected whole);
`Select::All` is for folders and labels. `stem(name)` is the range.

**The name check.** `check_name(name, Platform)` is pure and takes the platform as an argument,
so both platforms' rules are tested everywhere. Everywhere: empty or all spaces, `.` and `..`,
`/`, NUL. On Windows also `<>:"\|?*`, characters below U+0020, a trailing dot or space, and the
device names `CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9` (also with ¹²³), `CONIN$`,
`CONOUT$`, with or without an extension, in any case. Length: 255 UTF-16 units on Windows, 255
bytes elsewhere. `Refusal::message()` is the reason in English; an application in another
language matches the `Refusal` and words it with `Rename::refuse`. The name is committed as
typed; nothing is trimmed.

**Place.** Every call takes a `Place`: the frame (from `Rows::rect` or `Grid::rect`, or the part
of it the name is drawn in), the view that clips it, and the scale. Computed each frame, a
scrolled list moves the field. Scrolled out of view the field stays open and keeps the keyboard,
draws nothing, and a press where the hidden frame would be is a press outside. A caller whose row
draws its label at `x` gives a frame starting at `x - rename::PAD`, so the name does not move
when the field opens.

**Host and input methods.** With `host`, `Rename::event` routes a window's events as
`FieldInput::event` does and `Rename::timer_fired` passes on its timer (`RENAME_TIMER`). The
application gives the caret rectangle `rename::draw` returns to `Cx::set_ime_focus` while the
rename is open. While composing, Enter is left to the input method and Escape drops the
composition, not the rename. A repeated Enter or Escape (a key held from before the field opened)
is ignored.

**Drawing.** `draw` / `draw_blinking` draw the frame (the palette's field colour, accent edge,
error ink while there is a reason) and the text, clipped to the view; `draw_reason` draws the
reason in a small box under the field (above when there is no room); `draw_menu` draws the edit
menu last.

**Added to `textfield`.** `TextField::select_range(range)` selects a chosen part of the text from
code (ends moved down to character boundaries).

**Run and not run.** Windows, Rust 1.99.1: 66 new tests (stem; every refusal on both platforms'
rules; commit; cancel by Escape and by a press outside; focus loss; the field following a moved
rectangle in events and pixel for pixel in the drawing; out of view; composition through the host
route; nonsense input; a seeded random run; `select_range`), the release `rename`, `textfield` and
`controls` tests with and without `host`, fmt, clippy for the workspace, the full feature set and
`host`, and `examples/rename.rs` run for two seconds. Written by a Claude worker, reviewed by the
lead. Not run: Linux and macOS (CI only); the example was not driven by hand, no real input method
was tried in the field, and its look has not been seen by a person.
