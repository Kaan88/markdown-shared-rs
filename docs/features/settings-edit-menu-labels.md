# Edit menu words for a settings form (`settings::Form::set_edit_labels`, 2026-11-29, `feat/mdplay-apply-labels`)

An mdplay request: `Palette` and `PlanScreen` take `set_edit_labels(EditLabels)`, the
single-page settings form did not, and mdplay reworded the items of every menu
`Form::context_menu` gave it. `Form::set_edit_labels(&mut self, labels: EditLabels)` now words
every edit menu the form builds from the next `context_menu` on: each text row's field, an open
colour picker's hex field, and the fields of rows that come later with `set_rows` (the words are
kept by the form, not by a field, so a field made later has them too). The items, their order
and which are enabled are those of the field's own menu; only the words differ. A form never
told is English, as before. The paged form (`settings::pages::Form`) shares the routing code and
keeps the field's own (English) words; it has no such setter yet.

Test: `settings::text_edit::tests::set_edit_labels_words_every_text_field_menu_the_form_owns_including_later_ones`
(English before the call; both rows, by point and by focus; the open picker's hex field; a row
added after the call).

**Run and not run.** Windows 11, Rust 1.99.1, `-j 8`: `cargo fmt --all --check`, the
workspace Clippy, the `mdshared-ui` Clippy with `recycle,media-session,notify,a11y,host,term`
and with `host` alone, all with `-D warnings`, the catalogue check, and the release
`mdshared-ui` library tests filtered to `colour_picker` and `settings` (176 passed) passed. Not
run: the whole workspace suite, the feature test runs, the preview server and no-defaults
`mdshared-app` checks, Linux and macOS (CI only), mdplay. Nothing drawn changed; not seen by a
person.
