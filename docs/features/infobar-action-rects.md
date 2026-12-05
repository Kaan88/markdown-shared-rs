# InfoBar action rectangles

`InfoBar::action_rect(p, rect, id)` returns the button rectangle in logical pixels when the bar
is drawn in `rect`. The layout rectangle is not clipped to the bar: intersect it with `rect`
to obtain its visible area, especially when the bar is too short for its buttons. `parts`
returns unclipped rectangles too. An action keeps the same rectangle when disabled. The lookup returns
`None` for an unknown id or one that belongs only to hidden actions. If visible actions share
an id, it returns the first button in layout order.

`OVERFLOW_ID` selects the "..." button whenever that button is present, as it does for
`InfoBar::action_enabled`. Its rectangle is available even when every hidden action is
disabled. When there is no overflow button, `OVERFLOW_ID` can name an app's own action.
Use `parts` for interactive rectangles and `action_enabled` to check a saved target before
invoking it.

## Verification

The tests cover disabled inline, bottom-row, side, wrapped and overflow buttons; hidden and
unknown actions; `OVERFLOW_ID` with and without the overflow button; duplicate visible ids
and an id shared by a visible and hidden action; enabled and disabled rectangles at scale 1.5,
including the disabled frame's pixels; and a short bar's unclipped rectangle and clipped drawing.
On Windows, the focused tests, all ten repository Cargo checks and both repository scripts
passed. The earlier implementation also passed the two-second host smoke example on Windows.
Linux and macOS were not run locally. Purge integration was not run, and the result was not
seen by a person.
