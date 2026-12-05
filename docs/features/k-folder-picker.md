# A filtered folder picker in a cascade

K-folder-picker is mdmail ask 2, the Move to folder submenu. Build it with
`MarkedNode::folder_picker(item, FolderPicker::new(rows, current, placeholder))`
inside `Cascade::new_marked`. Give each `FolderRow::new(id, label, depth)` its
destination ID and optional `with_icon` glyph. Use preorder with each parent
before its children. The current folder's children take its place under its
parent. The picker starts expanded each time it opens. An empty input or a
query with zero matches shows one disabled row, “No folders” by default.
Use `when_empty` for other wording.

Search considers the visible rows of the tree. Folding a branch before typing
keeps its descendants out of the results. Clearing the query preserves the fold.
Matching is case-insensitive and uses the full trimmed query as one substring.
Internal spaces, punctuation and ampersands keep their meaning. Opt in to
`fold_diacritics(true)` to remove combining marks from both search keys after
canonical decomposition. Display labels keep their spelling and indentation,
including a matching child whose parent did not match. A committed text change
selects the first match and scrolls to the top, even if the match set is the
same. Caret movement and preedit keep the current result selected.

Plain Up, Down, Home, End, Page Up and Page Down walk the results. The field
keeps modified Home and End. Left and Right navigate the tree with an empty
trimmed query and move the caret with a query. Pressing Enter once chooses the
selected folder. A click on a row body also chooses it, including a branch
label. With an empty query, clicking a disclosure folds or opens that branch
in the same level and keeps the scroll offset within the new scroll limits.
Escape first clears the raw field, including spaces, then
a fresh Escape closes the picker and relights its opener. The card uses the
cascade's row height and fixed filter header. Its size is based on the full
tree, with up to 60 percent of the placement area's height and room for the
empty label. The result rows still determine the scroll limits. The card
stays where it opened while the query or tree changes, even near the bottom
of the window. It is placed again when the area or scale changes.

## Event wiring

Use the normal cascade placement, drawing, pointer, wheel, dwell, and key
methods. `folder_picker_level` reports the open level even before the first draw.
`matches(level)` excludes the disabled empty row. An application with its own
loop can use `picker_preedit` and `picker_commit` for input methods. Send key text
and the repeat flag through `key_typed` and send each committed text event once.
An input method's temporary text leaves the results alone. While composing,
candidate navigation, Enter, and Escape belong to the input method.
The picker leaves a fresh Tab or Shift+Tab to the application for one focus
move. Keep routing repeats to the cascade while it exists, including after
the picker level closes, so a held key cannot move focus twice.

In a `host` window, keep a `FolderPickerInput` for the cascade. The same
companion can serve a new cascade after dismissal, even while the new root is
open and its picker level is still closed. Give it
your `FieldInput` for the language of the edit menu and optional Undo and Redo
rows. Use distinct timer names for the field and the cascade. Route events and
named timers through `on_event` and `on_timer`. Draw the cascade, then call
`after_draw` to paint the edit menu on top and set the candidate area from the
drawn caret. The edit menu gets events first, then a held field gesture, then
the cascade. A result press must still name the same row and part on release.
Refiltering, folding, replacing the level, resizing, and lost capture invalidate
that press. The application moves the messages after `Outcome::Chosen(id)`.
If another cascade row returns `Chosen` with `Cascade::keeps_open()` true,
the cascade stays open and the companion still routes its input.
On outside dismissal, keep the companion through the paired release and pass
it to `take_dismiss_release` even if the cascade has already been dropped.

Call `sync_focus` after events and timers and during focus registration. With
a declared opener, the picker scope has one stop, the field, and returns to
that opener. Pass no opener when the app uses one scope for the whole
cascade. In that case the cascade itself returns keyboard ownership to the
parent level. On programmatic dismissal call `cancel` and drop the cascade.
When focus returns to an enclosing editor, give its caret to
`Cx::set_ime_focus` in the same event or the following draw.

## Verification

Run `cargo test --release -p mdshared-ui folder_picker_specimen -- --ignored`
for light and dark specimens at scales 1 and 1.5 in `target/specimen/`.

The five review regression tests failed on `a5abf9d5` and passed after the
fixes. Windows release checks passed with Rust 1.99.1. The workspace ran
5,117 tests, the combined UI feature run 499, the standalone host run 318,
and the preview server run 22. The focused picker run passed 34 checks
including specimen generation. The Windows text sheet and WebView example
tests and the two-second host smoke run passed, as did formatting, Clippy,
the catalogue check and the unsafe allowlist check. A background Windows
host also exercised fresh and repeated Tab and Shift+Tab through `on_event`
with and without an opener focus ID. Eight ordinary and ordinary-filtered
frames matched the fixed-font hashes from `28700687` at both scales and in
both palettes.

The post-merge tests for typing, scrolling the parent, and a keep-open
choice failed on `3beddd6` and passed after the fixes. The full Windows
matrix passed on Rust 1.99.1 with 5,135 workspace tests, 508 combined UI
feature tests, 327 standalone host tests, and 22 preview server tests.
The focused picker run passed 37 checks including the specimens, and the
eight base-commit menu hashes still matched. Both Windows example test runs
and the two-second host smoke run passed.

The four specimens were inspected by the agent. Human visual review, a live
mdmail run, native IME candidate interaction, and Linux and macOS runs are
unverified locally.
