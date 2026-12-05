# InfoBar action rectangles

`InfoBar::action_rect(p, rect, id)` returns the button rectangle in logical pixels when the bar
is drawn in `rect`. An action keeps the same rectangle when disabled. The lookup returns
`None` for an unknown id or one that belongs only to hidden actions. If visible actions share
an id, it returns the first button in layout order.

`OVERFLOW_ID` selects the "..." button whenever that button is present, as it does for
`InfoBar::action_enabled`. Its rectangle is available even when every hidden action is
disabled. When there is no overflow button, `OVERFLOW_ID` can name an app's own action.
Use `parts` for interactive rectangles and `action_enabled` to check a saved target before
invoking it.

## Verification

On Windows with Rust 1.99.1, all three regressions failed with an enabled-only lookup and
passed with `action_rect`. The tests cover disabled buttons on the title row and on a bar
with overflow, hidden actions, and an app action that shares `OVERFLOW_ID` with the "..."
button. All ten repository Cargo checks, both repository scripts and the two-second host
smoke example passed on Windows.
Linux and macOS were not run locally. Purge integration was not run, and the result was not
seen by a person.
