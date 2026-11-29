# The colour picker's focus for the application, and an outside press that changes nothing (`colour_picker::PickerFocus`, `settings::Form::picker_focus`, 2026-11-28, `feat/mdplay-picker`)

Two requests from mdplay's settings form, both additive.

**Which stop has the keyboard.** mdplay mirrored the picker's five-step Tab order (square, hue,
hex, Apply, Cancel) to know when to blink the hex caret and whether Space means Apply or Cancel.
The mirror went out of step when an outside press closed the picker (a reopened picker always
starts on the square): the caret kept waking an idle window, and Space on Cancel applied. Now the
form says it:

- `colour_picker::PickerFocus { Square, Hue, Hex, Apply, Cancel }`, a new enum;
- `Picker::picker_focus(&self) -> PickerFocus`: the focused button if there is one, else the part;
- `settings::Form::picker_focus(&self) -> Option<PickerFocus>`: the open picker's, `None` when
  none is open (after an outside press, Enter, Escape, a button or `set_rows`).

Its doc says when to blink: the hex caret is the only caret in the form while a picker is open,
and it shows only on `Some(PickerFocus::Hex)`, so the application asks `Animator::blink` (with
`platform::caret_blink_time`) only then and passes the answer as `caret_on`. The paged form
(`settings::pages::Form`) has no colour row, so it has no such method.

**An outside press on an untouched picker.** A confirming colour row whose text was not a colour
(`#12`, say) opened its picker on the grey fallback, and a click outside applied `#808080`: the
form compared the colour applied with the row's text read as a colour, which was nothing. The
form now tells an outside press from an explicit Apply. An outside press applies only a colour
other than the one the picker opened on (fallback included), so dismissing an untouched picker
changes nothing. Apply, Enter and Space on Apply still write the colour shown into such a row,
as before. A row that held a colour already behaves exactly as it did: its opening colour is its
text's.

Tests: `settings::colour_tests::an_outside_press_on_an_untouched_picker_of_incomplete_text_changes_nothing`
(fails without the fix: it reported `Changed` to `#808080`),
`picker_focus_follows_the_tab_order_and_is_none_once_an_outside_press_closes_it`, and
`colour_picker::confirmation::tests::picker_focus_names_the_button_or_else_the_part`.

Run on Windows 11 with Rust 1.99.1: the commands of AGENTS.md (see the branch's report). Not run
on Linux or macOS (CI only), not in mdplay, not seen by a person.
