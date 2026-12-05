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

Enable secret mode before supplying a credential. Turning it on clears any resident undo and
redo text and zeros the spare space in the value and preedit allocations. Turning it off restores
ordinary display, export and undo behavior. The field still wipes its storage when it is released.

The application owns any copies it makes through `text`, `selected_text` or settings values.
The field also borrows typed and committed text from events and leaves those source buffers to
their owners, including winit and hosted event callers. System clipboard and IME copies, copies
inside clipboard libraries, and allocations already released before secret mode started are
outside the field's control. Showing a secret through Settings uses a temporary shaping context
and skips the shared layout cache. The shaping library's scratch storage and glyph data, and
pixels from deliberately showing a secret, have their own lifetimes. Wiping owned heap storage
does not erase transient stack or register values, swap, or earlier dumps of process memory.

## Verification

The tests inspect the bytes immediately after the volatile writes, while the allocations are
still live. Pixel comparisons cover a hidden secret against literal mask characters and a shown
composition against a plain field. Both comparisons use the repository's fixed test font.

All 13 Windows CI commands passed with Rust 1.99.1, including 5,148 workspace tests, 508
tests with the combined UI features and 327 with `host` alone. The preview server tests, the
minimal `mdshared-app` Clippy check, the DirectWrite and WebView example tests, and the
two-second host smoke run passed. The catalogue and unsafe checks passed in Git Bash.
Linux and macOS were not run locally. The clipboard and IME regressions use test input, and
the field was not seen by a person.
