# A token field, chips that take the keyboard inside a text field (`tokenfield`)

Barbican's request K-h (its U6b ask 3): the To, Cc and Bcc rows of the composer, where each
recipient is a chip in the field and the person moves between the chips with the keyboard.

## Design

- **Where the keyboard is.** The field holds its tokens, a `TextField` for the text being
  typed, and which of the two has the keyboard: the caret, or one token. The whole field is one
  Tab stop for the application's `focus::Focus`; the moves inside it are the model's.
- **The keys.** In the text, with the caret at the very start and nothing selected, Left and
  Backspace put the keyboard on the last token; any other key edits the text. On a token, Left
  and Right move along the tokens (Right from the last returns to the caret at the start),
  Home and End go to the first token and to the end of the text, Backspace and Delete remove
  the token and return to the text, Escape returns to the text, and a key that types returns
  to the text with the caret at the end and types there. Tab, Enter, Up, Down and the page and
  function keys on a token are left to the caller. Only Ctrl and Alt stop an arrow from moving (Shift is ignored on a token); Ctrl+Backspace
  and Ctrl+Delete on a token remove it; an application shortcut on a token is `Unused` and
  changes nothing.
- **Input methods.** `commit_ime` and `set_preedit` take the input method's text: on a token
  they return the keyboard to the end of the text first. `draw` returns the caret rectangle
  for `Cx::set_ime_focus`. Keys go to `TokenField::key` only, except to `FieldInput::key`
  while its edit menu is open.
- **Committing is the caller's.** Enter with text that is not blank is `Outcome::Submit`: the
  caller checks it (an address, a known tag) and calls `commit`, or leaves it. The field never
  decides what a valid token is.
- **Reuse.** Tokens are `controls::chip::Chip`s, so a field built `removable()` has the chip's
  remove button, its press and release and its rectangle. The token's look is the kit's
  `.token` (24 px, the hover fill, a line edge, 12 px text), not the chip's 28 px field-filled
  pill, so the drawing is the field's own. The frame and its focus line are `controls::field`'s.
- **Layout** is `layout_widths`, a pure function of the widths and the rectangle: tokens wrap,
  the text takes the rest of the last row or one of its own below `MIN_TEXT`, and the height
  grows by a row at a time from `controls::field::HEIGHT`. `TokenField::layout` measures the
  labels with the painter and calls it.

## API

`TokenField::{new, removable, with_placeholder, push, remove, commit, tokens, focused_token,
focus_token, focus_text, text, field, field_mut, placeholder, commit_ime, set_preedit, layout, press, release,
cancel_press, remove_held, key}`; `Outcome`, `Hit`, `Layout { tokens, text, height }`,
`Layout::{hit, input_area}`, `layout_widths`, `Look`, `draw`; `TOKEN_H`, `GAP`, `PAD_X`,
`PAD_Y`, `MIN_TEXT`, `TOKEN_TEXT`, `TOKEN_PAD`. `controls::chip` gained two crate-private
helpers (`REMOVE_W`, `Chip::held`); nothing public changed.

## Deliberately not here

A suggestion list (`combo::ComboBox` owns its own text, so it cannot be the text here; open a
`dropdown` or `menu::Menu` under `Layout::text` and give it Up, Down and Enter first);
splitting typed or pasted text on commas; validating addresses; avatars, the kit's warning
look for an outside address, or other per-token looks; dragging tokens; selecting several
tokens; copying tokens; an error band; motion; accessibility nodes.

## Verified

Unit and pixel tests in `tokenfield_tests.rs`: the key sequences of the request (Backspace
twice, Left and Right through the tokens and back to the caret, Delete, typing on a token, a shortcut on a token, input-method text on a token),
pseudo-random keys that never leave the keyboard on a missing token, the layout against a second
count of the rows, nonsense sizes, pointer focus and removal by the remove button, and the
selected token's `on` fill and accent edge against the others' hover fill in the light, dark
and both high-contrast palettes. The sheet (`cargo test -p mdshared-ui tokenfield_sheet --
--ignored`) writes light and dark at scale 1 and 1.5; looked at by the agent, not seen by a
person. Run on Windows only; Linux and macOS by CI. Not yet used by an application.
