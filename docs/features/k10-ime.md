# K10: input-method focus and preedit (`mdshared-ui`)

Call `Cx::set_ime_focus(Some(caret))` with the focused editor's caret in logical client
coordinates and `None` when no editor has text focus. Keep that editor selected across
window blur so a late commit still reaches it. The host remaps the rectangle at a new scale
and sends it again when the system starts a composition. A move between text surfaces does
not detach IME. To discard the old editor's composition explicitly, call
`Cx::cancel_ime_composition()` before switching and clear its local preedit. It asks Windows
to cancel through IMM and reports whether the request was accepted; other platforms return
false. The `host` feature adds only the IMM bindings to its existing Windows dependency.

The host sends preedit and commit as `Event::Preedit` and `Event::Text` whenever IME is allowed,
independent of whether winit sent `Event::ImeEnabled` or `Event::ImeDisabled`. A Windows key
handled by the IME comes through winit as `Process` without text; it cannot duplicate a commit.
Keys and shortcuts not taken by the IME still reach the editor during a composition. Route
reduced events, not both raw and reduced events. Apps that do not opt in keep their previous
defaults, events and field behavior.

`TextField::draw_with_caret` returns the caret from the field's own drawing, including
the preedit cursor and horizontal scroll. `FieldInput::event` with managed IME clears
preedit when the input method stops, text focus moves away, or the edit menu takes over.
The field still draws preedit beside an existing selection, at the caret, without a
selection highlight. Only `TextField::commit_ime` replaces that selection; an empty commit
does not delete it.
See `examples/field_input.rs` for two fields. A rich editor can shape its preedit in a
temporary copy of its document text and underline its byte range with `richtext::draw_preedit`.
It owns the real document, its caret and its commits. The framed field was not in this worktree.

The tests simulate the composition and keyboard routes, focus loss, cancellation and
device areas at 1x and 1.5x. Pixel tests check the field's underline and caret and the
rich-text underline at a clipped, offset origin, across wrapped lines, in a right-to-left
run and when a byte range cuts a cluster. `ime_specimen` writes light and dark PNGs at both
scales when run with `--ignored`.

**Run after review:** Windows, Rust 1.99.1: formatting, the catalogue check and all five
release Clippy configurations passed. The release test runs passed 66 host-only, 183 combined
UI feature, 22 preview server and 147 focused tests. The separate field and rich-text runs
passed 81 without `host` and 86 with the combined UI features. The workspace release tests
passed 2,655 with one unrelated `palette` shadow comparison failure; it was not changed.
The two-second `host` and `field_input` smoke runs and `ime_specimen` passed.

**Not run by hand:** Japanese, Chinese or Korean IME, Win+., a dead-key layout, blur, editor
switches or Win+Space mid-composition, or candidate placement when moving between monitors
of different scales on Windows. The drawing has not been seen by a person. Linux and macOS
are CI only.
