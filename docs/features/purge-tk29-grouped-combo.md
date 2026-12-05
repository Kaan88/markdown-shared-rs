# Named groups in an editable combo box

`mdshared-ui` adds `ComboBox::with_groups` and `ComboBox::set_suggestions_with_groups` for
Purge's TK-29. Both take ordered blocks of `(title, detail)` options.

```rust
let providers = ComboBox::default().with_groups([
    ("Local", vec![("Ollama", "ollama")]),
    ("Hosted", vec![("Anthropic", "anthropic"), ("OpenAI", "openai")]),
]);
```

Suggestion indices count the surviving options in caller order. Empty titles are dropped and
an empty detail makes the title the value. Repeated names label separate blocks. A whitespace-only
name leaves its block unlabelled. When the data set has no named block after empty titles are
dropped, the combo uses its flat behavior.
The existing setters replace grouped data with a flat list. Replacing an open list keeps its
mode and highlights the first displayed match for the old highlighted value, if present. The
replacement cancels any pending option press.

`matches` still searches title and detail case-insensitively, puts prefix matches first, and
applies the 200-option cap before grouping. `shown` returns those options in block order and
keeps their rank within each block. A heading appears whenever its block has a visible option.
Editing to zero matches closes the list. Explicitly opening on unmatched text offers the full
list up to the cap, and an exact value opens the existing option window that contains it.

A named heading takes 26 logical pixels and uses the menu's 11-pixel semibold muted text and
single-line elision. It pins at the top of the scroll viewport and the next block pushes it
off. An unlabelled block pushes the previous heading off at its first option. A viewport too
short for a heading and an option scrolls headings in normal flow. A heading takes pointer
events inside the popup and clears option hover. A click commits only when both ends of the
click are on the same exposed option.

| Key | While a grouped list is open |
| --- | --- |
| Up / Down | Move one option, clamped at either end. With no highlight, select the last or first option respectively. |
| Page Up / Page Down | Move by the number of fully exposed options, at least one. Before placement the step is one. With no highlight, select the last or first option respectively. |
| Home / End | Reveal the first or last option and preserve the field's caret and selection. |
| Enter | Commit the highlighted option, or enter the typed text when none is highlighted. |
| Escape / Tab / F4 / Alt+arrow | Use the existing dismissal, traversal, commit, and repeat rules. |

Home, End, and the moving page keys use plain key presses. With a closed list or modifiers,
Home and End go to the field. A grouped list keeps these navigation keys if filtering leaves
only unlabelled options. Flat combos route open Home and End to the field and take open Page Up
and Page Down without moving the highlight.

The accessibility tree continues to represent the popup as one flat list box. Its option IDs,
actions, selection rule and active descendant use the existing helper. Option bounds are
clipped to the exposed viewport. Group nodes and announcements are parked.

## Verification

The ignored `combo_groups_specimen` writes light and dark sheets at scales 1 and 1.5 to
`$CARGO_TARGET_DIR/specimen`. The sheets show an inline heading, a mid-push handoff and a
long elided heading.

All twelve acceptance tests passed on Windows with Rust 1.99.1. The pixel tests compare light,
dark and high-contrast heading bands at scales 1, 1.25 and 1.5, plus whole flat frames against
the drawing from the pinned revision. All twelve failed on the `487c9bf8` baseline with both
new methods forwarding flattened options to the flat setter.

The Windows checks in AGENTS.md, the catalogue and unsafe scripts, the DirectWrite and
webview example tests, and the two-second host smoke example all passed. The workspace
suite passed on rerun after adding Cargo's standard cache tag to the pre-created
`D:/cargo-target/combo-groups` directory.

All four specimen sheets rendered and were inspected by Codex. They have not been reviewed
by a person. Narrator, Linux and macOS were not run locally.
