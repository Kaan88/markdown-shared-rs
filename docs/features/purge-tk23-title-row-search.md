# TK-23, the title-row search: a field with a non-modal list of results under it (Purge's TK-23, 2026-12-04)

Roadmap item TK23. Module `search` (always built), a host route behind `host`, and the nodes
`a11y::{search_field, search_list, search_option_id, search_entry}` behind `a11y`. The text of the
API is in the module's documentation (`crates/mdshared-ui/src/search.rs`); this page says what was
built, how Purge uses it, where it departs from the request, and what was run.

## Why

Purge's title row holds a search that opens a list of results under it while the page stays alive:
programs, leftovers, history, pages and settings, commands, each result with actions of its own
("Uninstall...", "Scan leftovers"). The command palette has the ranking, the semibold match runs,
the group headers and the footer, but it is a modal card with no actions on a row; a combo box has
the anchored list but no groups, actions or footer. `search` is the anchored, non-modal sibling.

## What was added

Everything is new except four crate-internal lifts. No existing public function, type, variant or
field changed, and nothing the palette, a menu or `draw_keycaps` draws changed.

| Piece | What it is |
|---|---|
| `search::Search` | The model: `Search::new(FramedField)` holds the field's text, the results, groups, empty state, footer, which row and action is current, the scroll, and whether the list is open. `field`, `field_mut`, `text`, `clear`, `with_look(menu::Look)`, `with_width`, `open(field, area)`, `close`, `is_open`, `edited`, `set_groups`, `set_results`, `set_empty`, `set_footer`, `current`, `owns(field, x, y)`, `card`, `layout` and the read-only accessors the drawing and the nodes use (`row_rect`, `action_rect`, `keycap_rect`, `button_rect`, `list_rect`, `footer_rect`, `heading_rect`, `visible`) |
| `Found::new(id, group, title)` | `.detail() .lead(Lead) .mono_title() .action(Action) .disabled(reason) .marks(..)`; `Action::new(id, label).glyph(..)`; `Lead::{Glyph, Tile, Picture}` (non-exhaustive) |
| `Empty::new(text).button(id, label)`, `Footer::new().key(keys, what).note(text).note_glyph(..)` | The no-results state (at most 2 buttons) and the band of keys |
| `search::Outcome` (non-exhaustive, `taken()`, `redraw()`) | `Unused, Taken, Redraw, Focus, Edited, Opened, Closed, Leave, Outside, Run{found, action}, Button(id)` |
| `Search::{key, press, release, route_pointer, route_wheel, cancel, focus_lost}` | The events, without a window. `key` is the module's own keys only; the rest go to the caller's `FieldInput`, whose edit then goes to `edited()` |
| `search::rank(query, titles, limit) -> Vec<Ranked>` | A helper over `mdshared_app::fuzzy::score` as the palette ranks: best first, ties in order given, marks for `Found::marks`. The module itself ranks nothing |
| `draw_search`, `draw_search_list`, `draw_search_presence`, `Search::presence_bounds` | The field and the card; the card alone (for a pill the application draws); the card's open and close motion (`anim::pop`, as the palette's) |
| `Search::{input_event, on_timer}` (feature `host`) | One call per window event: the edit menu first while open, then the card, then the field's route. A held Enter runs once |
| `a11y::search_field`, `a11y::search_list`, `a11y::search_option_id`, `a11y::search_entry` (feature `a11y`) | The field as an editable combo box; the list as a `ListBox` of `ListBoxOption`s under labelled `Group`s, with a `Button` child for each action, described by the caller's `describe(&Found)` closure; no `hide_behind` (the list is not modal) |

The lifts, all crate-internal and each tested pixel for pixel against a copy of the old code:
`palette::draw_marked` (the palette's `draw_label` is now a call to it), `menu::draw_card` (the
card's shadow and frame that `Menu::draw_in` drew inline, which now calls it),
`menu::draw_lead` raised from `pub(super)` to `pub(crate)`, `overlay::keycaps_width` (new;
`draw_keycaps` is unchanged), and `Gfx::measure_at` raised to `pub(crate)`.

## How Purge uses it

Keep a `Search` (built with `Search::new(FramedField::new().with_icon(glyph::SEARCH)...)`) and its
`FieldInput`. On Ctrl+K or a focus on the field, `open(field, window)` and `set_results` with what
it ranked. On `Outcome::Edited` rank again and `set_results`; on `Run{found, action}` do it (the
list stays open; `close()` and `clear()` if it should end); on `Closed` and `Leave` move the focus.
Draw `draw_search` last, then `FieldInput::draw_menu`. Skip `drag_window` when
`search.owns(field, x, y)`. Purge must move its pin from f70174e.

**The press outside** (Purge's answer, final): `Outside` closes the list and the module says no
more. Purge handles it by closing and clearing the search, then passing the press on only when it
lands on a control with an action under it (a button, a link, a page command); a press on the
empty title row, the brand or a list row is used up, so there is no window drag and no double-click
maximise on that press. Once the list is closed, the title row drags and double-clicks as usual,
and a press in the field never drags. The module doc has "press on the empty title row while open:
close, press used up; press on a button while open: close, then the button runs" as its example.

## Departures from the brief and the request, and why

- **No pill field (slice D).** `FramedField::with_round_ends` and `with_trailing_room` are not
  built. They are optional in the brief, touch shared field drawing, and need their own pixel
  tests; the field is drawn with the existing framed field, and the card is placed by whatever
  rectangle the application passes, so a pill the application draws itself can use
  `draw_search_list`. Left for a follow-up.
- **Escape.** While open, Escape closes the list *and* empties the text (`Closed`), and a second
  Escape is `Leave`: the brief and Purge's `closeSearch` both say so. The first instruction for
  this build said "keeps the text"; the brief is the later and more specific source.
- **Home and End.** They are never the search's (the brief): in a text field they move the caret.
  PageUp and PageDown move the current row by a page, stopping at the ends.
- **No `Outcome::Opened` from a press.** A press on the field is `Focus`; the application opens
  the list. `Opened` is only a key (Down or Up) opening a closed list.
- **The Enter keycap is the English word "Enter"**, drawn by `draw_keycaps`; the footer's keys and
  every label are the caller's strings.
- **A footer with no fill.** The mockup shades the footer's band; the card has only the line over
  it, as the palette's does.
- **Row sizes are the module's own** (40 px rows, 26 px headings, 30 px footer); `menu::Look`
  supplies the card's radius and shadow only.
- **No `anim` of the highlight** and no smooth scroll: a wheel turn moves the rows at once.

## Review fixes (slice E2)

An action accepts a release at its press-time or current button position when the press makes
its row current, and runs only if its row remains in the same place. This leaves row drawing
unchanged. A list with no results and no empty state closes without consuming an outside press,
and Escape leaves immediately when the text is empty. A list with content retains its usual
behavior before its first layout. A held field press receives pointer moves over the card.
Replacing the empty state remeasures its button labels. Applications can call
`set_high_contrast` or `with_high_contrast` for visible current and hover frames with system
colours; the default drawing is unchanged. A shaded footer also honors that flag.

On Windows, the combined headless release search and InfoBar tests passed (152 passed,
7 ignored), including the action-release and random-model cases. The new release-position test
failed before its fix. Linux and macOS were not run; these changes have not been seen by a person.

## What was run

On Windows, headless, release:

- `cargo fmt --all --check`; `cargo clippy --release --workspace --all-targets -- -D warnings`;
  `cargo clippy --release -p mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term -- -D warnings`;
  `cargo clippy --release -p mdshared-ui --all-targets --features host -- -D warnings`: all clean.
- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term`:
  the whole library, 3089 passed, 0 failed (100 ignored sheets). Of these, `search::tests` 54
  (ranking, groups and headings, every key, the pointer, the scroll bar, placement over 200 random
  fields, drawing in light, dark and both high-contrast palettes at 1 and 1.5, only the visible rows
  laid out, the footer's pixels unchanged by a scroll, a seeded random key sequence against a plain
  model, the wrap against a plain loop, the lifts pixel for pixel), `search::host` 18, and
  `a11y::search_nodes` 8. `cargo test --release -p mdshared-ui --features host host::` passes.
- The sheet: `search_sheet` (ignored) writes the idle, typing and no-results states in four
  palettes at 100 % and 150 % (24 PNGs); looked at by the builder, not by a person.
- `bash .github/scripts/check-catalogue.sh` and `bash .github/scripts/check-unsafe.sh`.

Not run: nothing was tried in a real window (the host example was not run, the UIA script was not
written for this list), **not tried with Narrator** or any screen reader, the input method was
tested only as a preedit event, Linux and macOS were not built or run here (CI does), and Purge
has not built against it. **Not seen by a person.**
