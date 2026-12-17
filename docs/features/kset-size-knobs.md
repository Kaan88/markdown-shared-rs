# K-set sizes: control height, switch size, least row height, label face, text box width

Five more opt-in knobs of `settings::Form` drawn inline (`Form::inline`), asked for by mdmail's
approved Settings mock-up. They are fields of `settings::Style`, all `None` in `Style::CLASSIC`.
A form that leaves them `None` lays out and draws as before; a dialog (single page or paged)
ignores them. `Style` is `non_exhaustive`, so the new fields break no application; no signature
changed.

| Field | What it sizes | `None` is | Held to |
|---|---|---|---|
| `control_h: Option<f32>` | The height of an inline row's control: drop-down, segmented track, text box, action button, stepper, trailing buttons and the "⋯" button, a text row's suffix button and Show word. The row's height follows it as it followed the 28. A slider row's control stays 28 | 28 | 20..=48 |
| `switch_size: Option<(f32, f32)>` | An inline toggle drawn as a switch: width and height. The knob and its room at the ends scale with the height (12 px knob and 4 px room at 20 px); the focus ring, the hit area, the disabled fade and the row's height follow. A check box keeps its size | 40 x 20 | 24..=64 x 12..=32 (each side; a side that is not a number is its default) |
| `row_min_h: Option<f32>` | The least height of an inline row with a control: a toggle, choice, number or text row that is not a note or a read-only value, and an action row with a button or trailing buttons (not one with a pill alone). Applies with or without a help line. Headings, notes, read-only values, theme cards, layout previews and other pictures keep their heights | no least | 0..=96 |
| `label_face: Option<(Face, f32)>` | The face and size an inline row's label is drawn and measured in: the label beside a control (cut short 12 px before the control in that face), a read-only value's label, and the label width a row of trailing controls places its pill after. A note's text, help lines and headings keep theirs | `Face::Ui` at 13.5 | size 8..=24 |
| `text_w: Option<f32>` | An inline text row's box width. With categories (`Form::category_pages`) the box is still at most 46 % of the row and at least 64 px | 230 | 64..=600 |

A value that is not a finite number is the default (for `row_min_h`, no least height).

The switch's drawing is `toggle::switch_scaled` / `switch_at_scaled` (crate-private), with the
knob and the room multiplied by `k` = height / 20; `toggle::switch` and the motion's switch call
them with `k = 1`, which is the old arithmetic exactly. The form passes a `k` other than 1 only
when `switch_size` is set on an inline page.

Deliberately not here: the dialog's geometry (these are the inline page's sizes, like the other
K-set fields), a slider row's height, the help line's and the headings' faces, and a size for the
check box.

Verified (Windows, release and debug): `settings::kset_size_tests`, 18 tests. With
`Style::CLASSIC`, the rectangles of a switch, a drop-down, a text box, an action button, the
trailing buttons and a suffix button are checked against the old placement computed a second way,
and the row heights against the old numbers; the defaults given as values (28, 40 x 20, 0, 13.5 px
UI, 230) give the same rectangles and the same pixels, light and dark; a dialog with every knob
set has the classic dialog's rectangles and pixels. Each knob: its rectangles and row heights, its
held and nonsense values, the larger switch's knob by pixels, its hit area, the switch in motion
at rest drawing what `draw` draws, the label's ink width against the face's measure and its cut
before the control. The K-set pin (`kset_tests`, a hash taken before the first K-set knobs) and
the frozen copies of the old forms still pass. Not looked at by a person; not run in an
application; Linux and macOS only by CI.
