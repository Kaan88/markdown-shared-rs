# A tooltip with a keyboard shortcut (`mdshared-ui::overlay`)

mdmail drew "Archive  E", "Reply  R", "Delete  Del" tooltips itself. Now:

```rust
let tip = Bubble::tip_shortcut(p, "Archive", "E", anchor, win_w, win_h);
tip.draw_presence(p, pal, t); // or tip.draw(p, pal)
```

## Behaviour

- The card, shadow, padding, 12 px font, 26 px height, placement (6 px under the anchor, above
  it when there is no room, centred, 8 px inside the window's sides) and fade are those of
  `Bubble::tip`. The label is in `pal.text`, then a 12 px gap, then the shortcut in `pal.muted`.
  One line.
- An empty shortcut is `Bubble::tip(label)`: the same rectangle and the same pixels, also faded.
- A label too long for the window is cut with an ellipsis; the shortcut stays whole and ends at
  the right padding. Only a shortcut wider than the whole frame is cut itself.
- An anchor that is not finite or lies beyond the layout limit, a window narrower than the
  padding, shorter than the tip or beyond the limit, give an empty tip that draws nothing
  (`Bubble::tip` itself overflows in the painter on such input; it is unchanged).

## Why a new type

`Bubble` has public fields and `Kind` is an exhaustive public enum, so a second text in either
would break applications that build or match them. `ShortcutTip` (private fields) wraps an
ordinary tip `Bubble` and draws it with `Bubble::draw`, then draws the shortcut, so the card
cannot drift from the plain tip. Nothing existing changed.

## Plain text, not keycaps

The shortcut is greyed text. Keycaps (`draw_keycaps`, 22 px caps) do not fit the 26 px tip
without enlarging it, and the request was plain greyed text; in the specimen the text reads
clearly in both themes. Not done: wrapping, placement beside an anchor (`tip_beside`), parsing
or localising a shortcut.

## API added

- `overlay::Bubble::tip_shortcut(p, label, shortcut, anchor, win_w, win_h) -> ShortcutTip`
- `overlay::ShortcutTip::{rect, label, shortcut, bounds, presence_bounds, draw, draw_presence}`

## Verified

Run on Windows, debug: tests in `overlay/shortcut_tests.rs` (empty shortcut equals the plain
tip pixel for pixel, light and dark, scale 1 and 1.5, drawn and faded; the shortcut ink is
exactly the muted colour and lies right of the label, the label ink left of it; width and
placement; long label; nonsense input; fade at 0, 0.5 and 1), and the ignored specimen
`tip_shortcut_specimen`, which writes `target/specimen/tip-shortcut-{light,dark}[-150].png`;
the four pictures were looked at by the agent that wrote this. Not seen by a person. Linux and
macOS were not run.
