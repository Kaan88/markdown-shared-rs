# Wipe a secret field's released text

Purge uses `TextField::set_secret(true)` for the Assistant service editor and calls `clear`
when the editor closes. The same methods now overwrite the field's released storage. A shorter
edit moves the surviving text within the allocation and zeros the vacated bytes. An edit that
needs more room allocates a new buffer, copies the surviving text and the insertion, then zeros
the whole old buffer before freeing it. Replacing the whole value, clearing and dropping the
field also erase the whole allocation, including spare capacity.

The field wipes its IME composition when it releases it, and wipes the buffers it uses to clean
typing, IME commits and Paste. The clipboard decoder wipes its own temporary strings and, on
macOS, its UTF-16 input buffer. On Windows it borrows the UTF-16 data from the system clipboard.
The existing first-line paste limit, Unicode handling, masking, selection and undo rules still
apply. Normal fields keep their existing string editing and allocation behavior. There is no
public API change or new dependency.

Enable secret mode before supplying a credential. Turning it on wipes resident undo and redo
text and zeros spare space in the value and preedit allocations. Turning it off restores ordinary
display and export. The current value still uses wiping buffers for typing, IME and both Paste
routes, and undo records edits while the field is not secret. Re-enabling secret mode wipes
resident undo and redo text. While the field is not secret, history can hold copies of edits,
and ordinary history operations can release copies before it is cleared. Calling `clear` or
using `set_text` with a different value wipes
the old storage and resumes ordinary editing and cached shaping if secret mode is off.

A settings form also owns its row's current value. Both forms wipe released row bytes on edits,
value replacement, row or page replacement, and drop. A shown secret uses uncached shaping for
drawing, pointer hits and caret-stop measurement. The form saves the stop positions without
saving the displayed key as a cache key. Opening and choosing a field menu can detect a text
change without a snapshot of the key. Colour, combo and read-only value presentations wait
until a reused row has a new public value before taking copies for their own use.

Each `Outcome::Changed { value, .. }` hands the application a fresh owned copy of the new value,
including on each keystroke that edits a secret settings row. The application owns that `String`
and any values it obtains through `Form::value` or by copying `rows`, `pages`, `text` or
`selected_text`. It also owns raw `Row` values that it keeps outside a form. Typed and committed
source events remain with winit or the event caller. Other copies outside this wipe include
system clipboard and IME data, clipboard library buffers, and allocations freed before secret
mode started. A shown value can leave shaping scratch, glyph data and rendered pixels. Stack
and register values, swap and earlier process dumps are outside the owned heap wipe.

## Verification

Tests inspect bytes immediately after the volatile writes. A Windows test allocator also looks
for synthetic credentials in released allocations during caret-stop layout, field menus, and
settings row edits and teardown. Pixel comparisons cover a hidden secret against literal mask
characters and a shown composition against a plain field, using the repository's fixed font.
Eight review regressions failed on the original PR code and passed with the fixes.

All 13 Windows CI commands passed with Rust 1.99.1, including 5,159 workspace tests, 508
tests with the combined UI features and 327 with `host` alone. The preview server tests, the
minimal `mdshared-app` Clippy check, the DirectWrite and WebView example tests, and the
two-second host smoke run passed. The catalogue and unsafe checks passed in Git Bash.
Linux and macOS were not run locally. The clipboard and IME regressions use test input, and
the field was not seen by a person.

The follow-up restores undo when secret mode is off and checks that hiding again wipes resident
history. The empty-field and shown-field undo regressions failed before the fix. The Windows
release workspace and feature checks, formatting, catalogue and unsafe checks passed; Linux
and macOS were not run. The field was not seen by a person.

The review follow-up keeps protection when an empty field is revealed before typing; its wipe
regression failed before the correction. All ten Windows checks and the catalogue and unsafe
scripts passed. Linux and macOS were not run; the field was not seen by a person.
