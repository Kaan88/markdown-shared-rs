# Everyday controls (roadmap K4, first slice): `controls`

The [second slice](k4-everyday-controls-second-slice.md)
completes K4 and supersedes the default mark and contrast details recorded here.

Roadmap K4 is the everyday controls a settings page or a dashboard needs. It is large, so this
branch does its first slice and leaves the rest there: **not here** are the check box with a
label and a mixed state, the radio group, the chip with remove, the badge and count, the card,
the divider and the avatar. What is here is `mdshared_ui::controls`, a directory module with
three parts, all in the toolkit's immediate-mode shape: plain models and free `draw_*`
functions that change nothing.

- `button`: a push button in four kinds — primary (the accent fill), secondary (a quiet fill
  with an edge), subtle (no fill until the pointer is over it) and destructive (the danger
  fill) — and six states: rest, hovered, pressed (only while the pointer is still on it, as
  `overlay::draw_dialog_button` reads a press), focused (a ring through `focus`), disabled and
  default (the button Enter presses). The colours are one shared `Style` per kind, so the menu
  and split buttons in `menu_button` look the same. The filled kinds are drawn in
  `Face::Semibold`, as a dialog's primary button is, and the other two in `Face::Ui`.
- `icon_button`: a square subtle button with one glyph and a required name, which is its
  tooltip's text too; `IconButton::over(key, rect)` builds the `tooltip::Over` the caller hands
  to `Tooltip::hover`, and drawing stays `overlay::Bubble::tip`.
- `menu_button`: `MenuButton`, whose whole face opens a menu, and `SplitButton`, whose label
  acts and whose `CHEVRON_W`-wide chevron opens it. `menu_under(menu, button)` is
  `Menu::around(button)`; the menu itself, its items, its keys and its Escape stay the caller's.
  The keys are Windows' own: Space, Enter and Down open a menu button; Space and Enter run a
  split button's action while Down and Alt+Down open its menu.
- `field`: `FramedField` wraps a `TextField` with a frame, an optional leading icon, a clear
  button while there is text and an error message under the box. The field keeps no clock: the
  caller blinks the caret with `draw_blinking` and the animator, as it does for `TextField`.

Look decisions the owner should see:

- A disabled button of **any** kind is the one quiet `field` frame with a faint label, in
  semibold, whatever its kind — exactly `overlay::draw_dialog_button_disabled`'s behaviour,
  which ignores the role once a button cannot be pressed. The kind no longer shows.
- The destructive fill is `palette::danger`, and its label ink is **chosen per palette by
  contrast** (`destructive_ink`) out of the palette's own inks and the white `ON_DANGER`: white
  on the dark palette's red (5.6:1, where its `text` is 4.48:1), the palette's black on a light
  high-contrast red (8.9:1). Hover and press move the fill *away* from that ink (`shade`), so
  the label never reads worse than at rest; the old lightening of the light red on a press
  (4.0:1) is gone. Under high contrast the destructive button is an outlined danger button:
  the page as its fill, the window text as its label and `danger` as its frame, since the
  system's contrast palettes guarantee the text on the page, the hover and the press. The
  toolkit's two high-contrast palettes are recognised by identity, like `infobar`'s, and the
  `high_contrast` flag covers a system contrast theme on an ordinary palette.
- A default button is marked with a line just inside its edge, drawn with `frame` so it is one
  device pixel at any scale: the label's ink on the two filled kinds (white on the dark red,
  black on the light HC red — 3:1 or better on the fill by construction), the accent on the
  others.
- The framed field always reserves the clear button's room at the right, so the text does not
  shift when the first character is typed or the field is cleared. Focused, the frame is the accent
  with a 2 px inner glow of it (focus G, see `focus-g-inner-glow.md`; before it, a 2 px line along
  the bottom); with an error, both are `danger`.
- **Escape does not clear the field by default.** The brief asked for it "if that is the
  existing convention"; it is not — in this toolkit Escape closes dialogs (`settings`), popups
  (`dropdown`), the colour picker and the command palette. `set_escape_clears(true)` turns it
  on for a search box, and with an empty field Escape is still `Outcome::Unused`, so the
  caller's Escape still closes what it closes.

**New public API:** `controls::button::{Button, Kind, Look, draw, key, hit, cursor, width,
button_rect, HEIGHT, RADIUS, PAD, TEXT, ON_DANGER}` where `Look` also carries `open` (drawn as
pressed whatever the pointer does) and `high_contrast`; `controls::icon_button::{IconButton,
draw, rect, SIZE, ICON}` (`new(icon, name)`, and the name is required); `controls::menu_button::{
MenuButton, SplitButton, Half, Halves, SplitLook, Press, draw, draw_split, key, menu_under,
menu_button_w, split_button_w, chevron_rect, label_rect, halves, hit, CHEVRON, GAP, CHEVRON_W}`;
`controls::field::{FramedField, Look, Hit, Outcome, draw, draw_blinking, HEIGHT, ERROR_H,
ICON_W, CLEAR, CLEAR_PAD, PAD, RADIUS, TEXT, ERROR_TEXT}` with `press` holding the clear button,
`release` doing the clearing, `clear_held`, and `Look::high_contrast`; and `a11y::menu_button`
under the `a11y` feature. No existing signature, public field or drawing of an existing widget
changed; the new module is declared in `lib.rs` and the example in `Cargo.toml`. No dependency
was added.

Tests, 48 and one `#[ignore]`d sheet, all over the four palettes (light, dark, and both
high-contrast ones):

- `button_tests.rs` (17): the rectangle, the hit, the keys (the Mac's Control included), the
  cursor, `every_kind_and_state_draws_differently_in_every_palette`,
  `the_four_kinds_differ_at_rest_in_every_palette`,
  `each_kind_and_state_is_filled_in_its_exact_colour` (the fill rules written out a second time
  and pinned at a pixel), `an_open_button_is_drawn_pressed_wherever_the_pointer_is`,
  `a_press_counts_only_while_the_pointer_is_on_the_button`, the ring outside, the quiet
  disabled frame, the default mark, `a_default_line_reads_against_its_fill_and_is_one_device_pixel_wide`
  (scales 1, 1.25 and 1.5), `the_destructive_label_reads_against_its_fill_in_every_state`
  (rest, hover, press), `the_four_palettes_are_told_apart_and_the_high_contrast_flag_is_honoured`,
  the empty rectangle, and the sheet.
- `icon_button_tests.rs` (5): the square and its required name, the hit and keys, the glyph and
  six states in the four palettes, the quiet disabled look, the empty rectangle, and the
  tooltip model's text and anchor.
- `menu_button_tests.rs` (13): the width and the chevron's room (12 px from the left, 6 px to
  the chevron), the keys, the split keys, the two halves and their hit,
  `the_menu_opens_around_the_button_below_and_above_near_an_edge`, the chevron and hover
  pixels, `a_menu_button_whose_menu_is_open_is_drawn_pressed`,
  `a_split_chevron_whose_menu_is_open_is_drawn_pressed`, the halves lighting on their own, the
  ring and default mark, `the_split_border_and_default_mark_are_one_device_pixel_wide` (scales
  1, 1.25, 1.5), the quiet disabled split, and an empty rectangle.
- `field_tests.rs` (14): the height and the error band, the clear button's place and when it
  shows, the icon's and the clear button's room, `the_clear_button_empties_the_field_on_release_over_it_not_on_press`
  (a drag off it clears nothing), `the_clear_button_keeps_the_fields_real_focus` (a `Focus`
  model: the field keeps the keyboard and Tab continues from it), the error's frame and
  message, `the_error_message_and_its_frame_read_on_every_palette`,
  `a_high_contrast_palette_takes_the_lines_own_colour_for_the_resting_edge`, the focused edge,
  Escape on, off and repeated, the editing keys (a repeated Backspace still deletes), the
  placeholder, the quiet disabled field, and an empty rectangle.
- `controls_sheet` (`#[ignore]`): four kinds in seven states, the icon, menu (open) and split
  (chevron open) buttons and three framed fields, in the four palettes, at scales 1, 1.25 and
  1.5, written to `target/specimen/controls.png`, `controls-125.png` and `controls-150.png`
  (`cargo test -p mdshared-ui controls_sheet -- --ignored`).

Fail-before evidence. Every test is new API, so it does not compile before the branch. The
first forty were shown to fail with their behaviour removed, as the commit before the review
records: every public model and drawing neutered failed 34 of them; the six that assert
"nothing is drawn" or "a disabled control takes no mark" failed with the `sane` guards and the
disabled branches removed; and the destructive contrast test failed with `ON_DANGER` set to
black.

The tests the review added or rewrote were shown to fail with the review's fixes reverted in
one mutation: `state` without `open`; the destructive ink and fills back to white and the
popup mixes; the default mark back to the mixed line drawn by `stroke_path`; the split's
border back to `stroke_path`; `error_ink` back to `danger` always; the field's resting edge
without the high-contrast branch; the clear button clearing on the press; and
`a11y::menu_button` without its expanded state. Fourteen controls tests failed —
`an_open_button_is_drawn_pressed_wherever_the_pointer_is`,
`each_kind_and_state_is_filled_in_its_exact_colour`,
`the_destructive_label_reads_against_its_fill_in_every_state`,
`a_default_line_reads_against_its_fill_and_is_one_device_pixel_wide`,
`the_four_palettes_are_told_apart_and_the_high_contrast_flag_is_honoured`,
`a_menu_button_whose_menu_is_open_is_drawn_pressed`,
`a_split_chevron_whose_menu_is_open_is_drawn_pressed`,
`the_split_border_and_default_mark_are_one_device_pixel_wide`,
`the_clear_button_empties_the_field_on_release_over_it_not_on_press`,
`the_clear_button_keeps_the_fields_real_focus`,
`the_error_message_and_its_frame_read_on_every_palette`,
`a_high_contrast_palette_takes_the_lines_own_colour_for_the_resting_edge`,
`the_field_shows_its_placeholder_while_empty_and_not_after` and
`the_focused_field_draws_the_accent_edge_and_a_line_along_the_bottom` — and the a11y node test
failed. Every new test is in that list.

Run on Windows (branch `feat/k4-controls`, `CARGO_TARGET_DIR=E:/mds-target/k4`):
`cargo fmt --all --check` (clean); `cargo clippy --workspace --all-targets --features
mdshared-ui/host,mdshared-ui/a11y -- -D warnings` (exit 0);
`cargo test --workspace --features mdshared-ui/host,mdshared-ui/a11y --no-fail-fast -- --skip
explorer_tests` (exit 0; mdshared-ui 1207 passed, 35 ignored; the other crates all passed);
`cargo run -p mdshared-ui --features host,a11y --example controls -- --seconds 2` (exit 0, the
timer woke it and it closed); the sheet test wrote the three PNGs.

Not run: the rest of the seventeen-command matrix (the `recycle`, `media-session`, `notify`,
`a11y`, `host`, `term` single-feature forms and the Linux type-check), release builds, and
everything on Linux and macOS (CI will). **Not seen by a person**: the example has opened once
for two seconds with no pointer or keyboard on it, and no application draws these controls yet;
the sheet PNGs were generated and looked at by the agent, which is not the owner's approval of
how they look.
