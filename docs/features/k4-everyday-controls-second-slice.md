# Everyday controls, second slice (K4/BT2 and L16): labelled choices and dashboard tiles

- `controls::checkbox::CheckBox` draws a label and an unchecked, checked or mixed mark. The
  label is part of the hit. Space or a completed click turns mixed into checked; only the
  application sets mixed again (for example, when only some children are checked).
- `controls::radio::RadioGroup` takes one `Focus` Tab stop. Arrows wrap and skip disabled
  choices; Home and End choose the first and last enabled choices. Only the same enabled row
  pressed and released selects with the pointer. The caller supplies the rows and rectangle.
- The review added label-width targets for check boxes and radio choices. `radio::Layout`
  arranges them down a column or left to right; use the same rectangles for draw, hit and
  `a11y::radio_group`. The example exposes the check box, radio group and recipient chip.
- `controls::chip::Chip` reserves its own remove rectangle. Tab can reach the remove button;
  Enter, Space, Delete or Backspace request removal, as does a completed click. The caller
  removes the entry and decides where focus goes next. A chip without remove is passive.
- `controls::display` draws text badges and exact counts, a dashboard tile with content padding,
  horizontal and vertical one-device-pixel dividers, and round avatars. `avatar_picture`
  centre-crops an image once and hands it to `picture::Picture` to cache the scaled pixels.
  The caller supplies the picture or the initials. These display pieces are not focus stops.
- L16: `FramedField::input_area` gives `textfield::FieldInput` the same text geometry as the
  painter, with the leading icon and padding in the hit area. With `host`, `input_event`
  lets the edit menu take events first and reserves the clear button for the frame. Text presses
  now follow the shaped pointer path in `examples/controls.rs`: drag selection, double/triple
  click, edge scroll and the edit menu. Clear still waits for release and keeps field focus.
  The original `press`, `release` and drawing API are unchanged; no host changes are needed.
- The default mark is now a one-device-pixel text-colour outline, separated from both the fill
  and the focus ring. Pressed Primary text reaches 4.5:1; the resting field edge and pressed
  unchecked-box and unselected-radio edges reach 3:1 against their fills. The focused chip's
  remove ring stays inside the pill. The independent review also added tests of L16's host
  routing without a window.

The tests use `Focus`, exact pixels in light/dark and both built-in high-contrast palettes, and
a manual clock for framed input. `examples/controls_specimen.rs` renders those four palettes
at 100% and 150% into `specimen/k4-controls.png` and `specimen/k4-controls-150.png` under
`CARGO_TARGET_DIR`. To regenerate both without opening a window:
`cargo test --release -p mdshared-ui --example controls_specimen k4_controls_specimen -- --ignored`.

Verified headlessly on Windows with Rust 1.99.1: formatting, catalogue, all five CI Clippy
configurations, 59 controls tests (one old specimen ignored), the new specimen test, and 176
passing tests (four ignored) in the combined UI feature run. The host-only filter passed 59
and the preview server passed 22.
The final parallel workspace run passed 2,649 tests, ignored 47 and failed two pixel
comparisons in unchanged code (`gfx::covered` and paged settings); related failures also
reproduced with `controls::` excluded. Isolated reruns were intermittent; one serial UI unit
run passed 1,285 tests with 37 ignored. The serial workspace rerun (`RUST_TEST_THREADS=1`)
passed all 2,651 tests with 47 ignored; it is not a substitute for the parallel CI run.
The owner has not yet seen the sheet. No real window or application was started. Linux and
macOS are left to CI; the new tests have no platform-specific exclusions.

The review rerun added five synthetic host-route cases, a radio accessibility-tree test,
and pixel and layout regressions. Windows passed 71 controls tests with the combined UI
features, 182 tests under the combined CI filter, 64 under the host-only filter, and 22 for
the preview server. Formatting, catalogue and the five CI Clippy configurations passed.
The headless specimen test passed and regenerated both sheets. The parallel workspace
rerun passed 2,656 tests with 47 ignored and only the two known shadow and settings pixel
failures.
