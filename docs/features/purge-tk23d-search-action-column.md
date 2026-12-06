# Search action column

`Search::with_action_column(true)` opts into a common right edge for primary actions across
results and groups. It reserves the Enter keycap's space on every row, places additional actions
to the left, and aligns disabled reasons to the same edge. Drawing, pointer hits and accessibility
use the same action rectangles. The keycap itself is still shown only for the current row. The
default layout remains unchanged. Primary buttons share the widest primary's width.

Right from the query enters the leftmost extra action when the caret is at the end. Right then
moves toward the primary, and Left moves toward the leftmost extra. Accessibility action nodes
also follow left-to-right order while retaining their original action indices. The primary can
take keyboard focus independently of the query. Left moves back from it to an extra action
when there is one, and keeps focus on the primary when it is the only action.

Tab follows the actions from left to right, starting at the leftmost action and ending at the
primary. Tab from the primary returns `Outcome::Unused` so the caller can move focus on.
Shift+Tab walks the actions from right to left and returns focus to the query from the leftmost
action. When the primary is the only action, it is the row's only Tab stop.

Windows: formatting, both repository scripts, the release workspace and feature-specific lint
and test checks, and focused geometry, pointer and cut tests passed. The workspace tests were
rerun outside the sandbox after account-protection and process tests failed inside it. The
requested D: target directory was full, so checks used a target directory in the worktree. Linux
and macOS were not run. The layout has not been seen by a person.

Review follow-up: the focused keyboard, accessibility and cut regressions and all ten Windows
checks passed using `D:/cargo-target/search-action-column`. The keyboard and accessibility tests
failed before their fixes, and the cut test failed with the opt-in removed. Linux and macOS were
not run; the layout has not been seen by a person.

The four Tab regressions and the single-action Left regression each failed before their fixes
and passed afterward. All ten Windows Cargo checks and both repository scripts passed for
both fixes with Rust 1.99.1, using
`D:/cargo-target/action-column-tab` for Cargo. Linux and macOS were not run locally. The search
interaction was not inspected visually.
