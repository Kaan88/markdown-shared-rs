# An explicit Apply told apart from a dismissal (`colour_picker::Picker::applied_explicitly`, `settings::Form::take_colour_applied`, 2026-11-29, `feat/mdplay-apply-labels`)

An mdplay request. A settings form's confirming colour row answered `Outcome::Redraw` both when
the user applied the colour the row already had and when the picker was dismissed, so mdplay
could not tell a choice from a dismissal: it mirrored a press held on Apply and Enter and Space
itself. Now the toolkit says it. Both additions are new methods; no enum gained a variant
(`settings::Outcome` and `colour_picker::Confirmation` are matched exhaustively by
applications and are not `non_exhaustive`), and nothing that was answered before is answered
differently.

- `Picker::applied_explicitly(&self) -> bool`: whether the last `Confirmation::Applied` came
  from the Apply button, Enter or Space on Apply. A press outside the card answers `Applied`
  as before but gives false here; so do `Cancelled` and a picker that has not answered.
- `settings::Form::take_colour_applied(&mut self) -> Option<u32>`: the id of the colour row
  whose picker an explicit apply closed, once (reading clears it). On a confirming row that is
  Apply, Enter, or Space on Apply; on a live-preview row (`show_as_colour`), Enter. It comes
  with the colour unchanged (the event's answer `Redraw`) as with a changed one (`Changed`, as
  before). Escape, Cancel and a press outside give `None`; an outside press still saves a
  colour picked on a confirming row. Opening a picker forgets an answer not taken; `set_rows`
  does not, so an application may rebuild its rows on the change before it asks.

Tests: `colour_picker::confirmation::tests::an_explicit_apply_of_the_unchanged_colour_is_told_apart_from_every_dismissal`
and `settings::colour_tests::an_explicit_apply_of_the_same_colour_is_reported_and_a_dismissal_is_not`
(Apply, Enter and Space on the unchanged colour; a changed colour; Escape, Cancel and an outside
press with and without a colour picked; an answer not taken forgotten at the next opening; the
picker without confirmation).

**Run and not run.** Windows 11, Rust 1.99.1, `-j 8`: `cargo fmt --all --check`, the
workspace Clippy, the `mdshared-ui` Clippy with `recycle,media-session,notify,a11y,host,term`
and with `host` alone, all with `-D warnings`, the catalogue check, and the release
`mdshared-ui` library tests filtered to `colour_picker` and `settings` (176 passed) passed. Not
run: the whole workspace suite, the feature test runs, the preview server and no-defaults
`mdshared-app` checks, Linux and macOS (CI only), mdplay. Nothing drawn changed; not seen by a
person.
