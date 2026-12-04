# A light-dismiss popover (mdmail 3d)

ROADMAP id K-pop; mdmail ask 3(d) of 2026-12-04 (the workflow's M3d). A popover of controls by a
button: it closes on a press outside, on Escape and when the window loses the keyboard, the press
that closes it does nothing else, Tab stays inside, and the keyboard goes back to the button. It
draws nothing of its own: the card is `flyout::draw_card_animated`, as before.

## API added

- `flyout::popover::Popover`, a wrapper of `Flyout` (public submodule `flyout::popover`, in
  `flyout/popover.rs`). `Popover::new(flyout)` is open. `pass_through_outside(bool)`, `flyout()`,
  `flyout_mut()`, `is_open()`, `open()`, `close()`, `press(x, y)`, `release()`,
  `key(&key, repeat, inner_open)`, `focus_lost()`, `child_focus()`, `cancel()` and
  `route_pointer(x, y)`. With `host`: `on_event(cx, &event, inner_open)`.
- `popover::Outcome` (`#[non_exhaustive]`): `Inside`, `Unused`, `Swallowed`,
  `Closed { why: Dismiss, pass_on: bool }` (the variant is `#[non_exhaustive]` too: match
  `Closed { why, pass_on, .. }`). `popover::Dismiss` (`#[non_exhaustive]`): `Outside`, `Anchor`,
  `Escape`, `FocusLost`, `ChildFocus`.
- `Flyout::align(RootAlign)`: `Left` (the default, as before, value for value) or `Right`, the
  card's right edge at the anchor's right, falling back to left edges level where there is no
  room on the left. It is the same `submenu::around_by` call the cascades use.
- `flyout::open_scope_returning(&mut focus, scope, anchor, first)`, beside `open_scope` and
  `close_scope`. Backed by `pub(crate)` additions to `Focus`; no public `Focus` method.
- `host::Cx::forget_click()`: the next press counts as a single click.

## Behaviour

- A press outside closes and is **consumed**; its release is `Swallowed`, once.
  `pass_through_outside(true)` gives `Closed { pass_on: true }` and keeps nothing back. A press on
  the anchor is always consumed (the WinUI rule `Flyout` already documents), with its release.
- Escape closes only when it is not a repeat and `inner_open` is false. The repeats of the Escape
  that closed it are `Swallowed` until another key, or a press, or `open()`, so a held Escape does
  not go on to close what is under the popover.
- `focus_lost` and `child_focus` (a click into a WebView2) close it. `cancel` (the host's
  `PressLost`) drops the release latch.
- Closed, every press and key is `Unused` and `route_pointer` is not `over`; only the two latches
  answer. The application keeps the `Popover` for the exit fade (about 167 ms) and for the latch.
- Tab and every other key are `Unused`: `Focus::tab` already wraps inside the open scope. F6 does
  nothing while a scope is open, so the application closes the popover before moving panes.
- `open_scope_returning`: on open nothing moves; at the next `end_frame` the focus goes to `first`
  if declared, else to the card's first Tab stop (a first widget that is no Tab stop is skipped).
  The ring is left as it was. On close, `close_scope` gives the focus to the anchor while it is a
  declared Tab stop, else to the stop that followed it when the popover opened, else the one
  before, else the first stop. If the anchor goes in the frame right after the close, the same two
  neighbours are used before the old place-in-the-closed-scope's-order fallback. A plain
  `push_scope` / `pop_scope` is unchanged (the old answer in that case is pinned by a test).

## `inner_open` must be computed before the content sees the key

A combo box's list, a text field's edit menu and an input method's composition close with Escape,
and the event is then reported as taken. If the application asks them first and computes
`inner_open` afterwards, the list is already closed, `inner_open` is false and the one Escape
closes the list and the popover. So either compute
`inner_open = combo.is_open() || input.menu_open() || composing` before routing the event to the
inner controls, or route the inner control first and do not pass an event it took to
`Popover::key`. With `inner_open` true the Escape is `Unused` and the popover stays open; the next
Escape closes it (tests: `escape_while_something_inside_is_open_is_unused_and_the_next_escape_closes`,
`host_a_key_escape_closes_and_the_first_escape_with_an_inner_list_does_not`). The same sentence is
in the module documentation of `flyout::popover`.

## `Cx::forget_click`

mdmail asked that a click that dismisses the popover and a quick second click are not read as a
double click on what is underneath. The host counts presses itself (`host::input::count_press`);
`forget_click` sets a flag that the next press consumes by starting its count again at 1, then
clears. It outlives nothing else. `Popover::on_event` calls it for a consumed dismiss press (not
for a pass-through press, which really did act on what was under it). The brief said the toolkit
should not add it; mdmail's later answer asked for it, so it is here. `Event::Press`'s `clicks`
for every other press is unchanged (a test compares `count_press` with a plain counter over a
sequence).

## Why there is no new module, no `Look`, no a11y code

- It extends `flyout` (NEW-MODULE.md): the model is a wrapper, the card and its animation are
  `draw_card_animated`, timed by `anim::document::MENU.transient()`. No colours or timings are
  added.
- `flyout::Outcome` and `Side` are plain public enums and did not change: the consume-by-default
  policy lives in the wrapper.
- For the screen reader, write in the application: the card is `a11y::dialog(.., modal = false, ..)`
  with the content as children (nothing behind it is hidden, since the window still works), and the
  anchor is `a11y::button(..)` with `set_expanded(open)` and `set_has_popup(HasPopup::Dialog)`
  through the re-exported `a11y::accesskit`. When TK-5's popup nodes land, `set_controls` links the
  anchor to the card. A test builds both nodes.

## How mdmail adopts it (sketch, not toolkit work)

- Keep `writing_pop: Popover` beside `writing: Option<Popup>` and drop only the popup on `Closed`.
- `Popover::new(Flyout::new(ai_rect, (342.0, h)).align(RootAlign::Right).gap(5.0).padding(13.0))`.
- Each frame `set_anchor`, then `place_in(window.inset(4.0))` (an 8 px margin, as `submenu::MARGIN`
  is 4).
- Open with `open_scope_returning(&mut focus, Fid::WritingCard, Fid::Comp(CPart::Ai), Some(first))`,
  which replaces `focus.focus(Ai)` (that hid a keyboard-open ring). Declare the controls with
  `add_in`.
- On `Closed`, call `close_scope`; for `pass_on`, call it before passing the press on.
- Forward `Focus`, `ChildFocus` and `PressLost` to `on_event` (today they are filtered out).
- Compute `inner_open` first (above).
- When there is no room below the AI button the card flips above it (the toolkit rule, accepted by
  mdmail). `Flyout::fit(RootFit::Slide)` was not added.

## Verified

Run on Windows (Rust 1.99.1, release): the popover model tests (open and close, an outside press
consumed with its release swallowed once, pass-through, the anchor press always consumed, the card
press, NaN presses, a press before the first placement, Escape and its repeats, `inner_open`,
focus loss, `cancel`, the closed popover, `route_pointer`, a 4000-step seeded sequence against a
plain model, with and without pass-through); the focus tests (first Tab stop, Tab wrapping both
ways, the anchor and not the editor getting the focus back, the ring unchanged, the anchor gone or
no Tab stop, the anchor vanishing a frame after the close, a pass-through click keeping its focus);
`Flyout::align` (right edge, fallback, above, the default against `submenu::around` over 3000
random cases, every corner and edge inside the area); drawing at scales 1 and 1.5 in the light,
dark and both high-contrast palettes; the entrance and exit on a hand-moved clock and under
reduced motion; the `a11y` nodes; `route` and `count_press` under `host::`. Every existing flyout,
focus and host test passes unchanged.

Specimens (`popover_sheet`, ignored) in light, dark, hc-light and hc-dark at 100 % and 150 %: the
card hangs from the button with its right edge level with the button's, the form (a field, a check
box, two buttons, the ring on the first) sits inside the padding in every palette.

Not run: Linux and macOS (the code is not OS specific; CI runs them); `Cx::forget_click` and
`Popover::on_event` in a real window (the host's example was not run); a screen reader on the
`a11y` nodes; Narrator. **Not seen by a person.**
