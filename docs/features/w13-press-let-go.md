# One call that lets go of every held press (`press`)

Roadmap W13. Windows sends no release when Alt+Tab, a dialog or another window takes the mouse
in the middle of a press; the host says so with `Event::PressLost`. Every application wrote
one function that calls each press-holding widget's `cancel` on `PressLost`, `Focus(false)`
and `Scale` (Sözlük `cancel_pointers`, mdmail `Press<T>`, Claude Switch `pointer_lost`), seven
fixed the lost press separately first, and each list missed something.

## API added (all additive; no widget's `cancel` changed)

- `press::LetGo`: `fn let_go(&mut self) -> bool`. Drops a press without acting; true when
  something was held or closed (draw again); false, and nothing changed, when nothing was.
- `press::let_go_all(holders: &mut [&mut dyn LetGo]) -> bool`: every holder is called, also
  after one answered true.
- `press::is_lost(&host::Event) -> bool` (feature `host`): `PressLost`, `Focus(false)`,
  `Scale`.
- `press::Armed<K>`: `new`, `press(key) -> bool`, `release(over: Option<&K>) -> Option<K>`,
  `cancel() -> bool`, `held`, `is`, `is_armed`, `shows_pressed(key, over)`; it is a `LetGo`.
- `LetGo` for `Option<T>`, `[T]`, `Vec<T>`, `Box<T>` and `&mut T`.

## The choice: a trait and a list, plus the armed-button model

The roadmap row offered "a small registry or an armed-button model". Both halves of the
problem are real, so both are here, but the registry is not a stored one.

- A registry that widgets add themselves to must keep a reference or a closure to each widget
  between events. That is the retained tree and the callback AGENTS.md rules out ("No
  callbacks, no retained widget tree"): the application owns its models and passes them in on
  every call. So the "registry" is a trait and a list written where the models live:
  `press::let_go_all(&mut [&mut self.a, &mut self.b])`. The compiler checks every entry; a
  widget that is `Option`al or in a `Vec` goes in as it is.
- What the compiler cannot check is that the list is complete. Each press-holding widget's
  `cancel` doc now names the call, and PORTING rule 2 says to add a widget to the list when it
  is added to the application.
- `Armed<K>` is the other half: the press of buttons the application hit-tests by hand, which
  every application kept as `pressed: Option<Target>` and forgot on `PressLost` (the host's own
  example did). It fires only when the release lands on the button the press began on.

## Every press-holding widget, and what the one call covers

**Covered: a `LetGo`** (its `let_go` is the call named):

| Model | Call |
|---|---|
| `press::Armed<K>` | `cancel` |
| `colour_picker::Picker` | `let_go` (not `cancel`, which puts the opening colour back) |
| `combo::ComboBox` | `cancel` |
| `controls::checkbox::CheckBox`, `controls::chip::Chip`, `controls::radio::RadioGroup` | `cancel` |
| `controls::field::FramedField`, `controls::number::NumberField`, `tokenfield::TokenField` | `cancel_press` |
| `datepicker::DatePicker` | `cancel` |
| `dnd::Drag<S, T>` | `cancel` |
| `dropdown::Dropdown<T>` | `cancel` |
| `flyout::popover::Popover` | `cancel` |
| `overlay::Sheet<K>` | `cancel` |
| `palette::Palette`, `plan::PlanScreen`, `search::Search` | `cancel` |
| `rail::Rail` | `cancel` |
| `scroll::BarPointer`, `scrollarea::ScrollArea` | `cancel` |
| `seltext::RichView` | `cancel` |
| `settings::pages::Form` | `cancel` (true for `Outcome::Redraw`; it holds no value) |
| `textarea::TextArea`, `textfield::FieldInput`, `textfield::Pointer` | `cancel` |
| `timeline::Timeline<K>` | `cancel` |
| `toggle::Toggle` | `cancel` |

**Not covered, called by hand beside the list**, because the answer carries something to act
on, which a `bool` would throw away:

| Model | Call | Why by hand |
|---|---|---|
| `settings::Form` | `cancel() -> Outcome` | `Changed` when a slider or number row was in hand: apply and save it |
| `slider::Slider`, `knob::Knob`, `knob::Fader` | `release() -> bool` | the release is the letting go; true is the moment to seek or report |
| `splitter::Splitter`, `table::Table` | `release() -> bool` | true is the moment to save the cut or the widths |
| `seltext::SelectableText` | `release()` | ends the selection drag; answers nothing |
| `propgrid::PropGrid` | `release()`, then `take_link_click` and `take_button_press`, both dropped | it has no `cancel`: its release can make a click (left over, see the roadmap row) |
| `submenu_picker_host` | `cancel(cx)` | takes the host's `Cx` |

**Let go by themselves** when routed with the host's events (`on_event`): `FieldInput`,
`FramedField`, the hosted text area and rich view, `Popover`, and the `*_input` routers of the
drop-down, the combo box, the search box and the menu button. Give them every event and leave
them out of the list.

Not press holders, though their names suggest it: `anim::page`'s `cancel` (a transition),
`richtext::ime::Composer::cancel` (a composition), `submenu::Cascade::cancel_wait` (a delay),
`meter` and `spectrum`'s `release` (a fall rate). `settings::frozen` is a test-only copy.

## What was verified

- Tests, `press_tests.rs`: `Armed` against a plain model over 20,000 seeded pseudo-random
  presses, lost presses and releases, with the check that a press that was let go never fires
  whatever follows; a press that slid off fires nothing and shows the button at rest;
  `let_go_all` calls every holder also after one answered true; `Option`, `Vec`, slice, `Box`
  and `&mut`; a toggle, a check box, a radio group, a drop-down and a drag, pressed, let go by
  the one call, then released on the same spot: none acts; a toggle and a check box against a
  plain model over 10,000 seeded steps; `is_lost` for every button and for the events that are
  not it; a compile-time list of all 27 holders.
- Run on Windows 11, in the background, not seen by a person: `cargo run -p mdshared-ui
  --features host,a11y --example host -- --seconds 2 --lose-press`. The example arms Hello as
  a press would, then hands itself `Focus(false)`, `PressLost` and the late `Release`, and
  prints `press let go on Focus(false)` and `Hello fired 0 times after the lost press`.
- Not run: a real Alt+Tab in the middle of a press (no input was sent to the desktop; the
  events were the example's own), and the 21 covered widgets that the behaviour test does not
  construct, whose `let_go` is one line calling the `cancel` their own tests cover.
- `examples/app_skeleton.rs` and `examples/host.rs` use `Armed` and `is_lost` now.
