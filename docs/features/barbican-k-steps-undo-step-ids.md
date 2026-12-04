# Stable undo step ids on the text area and the single-line fields (K-steps, 2026-12-04)

mdmail ask 4 of 2026-12-04. mdmail keeps a formatting-undo stack beside the composer's text
(formatting snapshots keyed by the editor's own undo steps). The toolkit's history had no ids and
dropped steps silently (the step cap, the byte cap, a new edit emptying redo), so the two stacks
could drift. This piece gives every undo step a stable id and, when asked, a polled list of what
happens to the steps. It draws nothing: pixels are unchanged and there is no specimen.

## API added

New types, in `textarea::history` and re-exported from `textarea` and from `textfield`:

- `StepId`: `Copy`, `Eq`, `Ord`, `Hash`; `get() -> u64`. Starts at 1, only grows, is never given
  to another step of the same history, not even after `set_text`, `clear`, `set_secret(true)` or
  `set_undo(false)` emptied it.
- `DropReason` (`#[non_exhaustive]`): `StepCap`, `ByteCap`, `NewEdit` (a new edit emptied redo),
  `Cleared`.
- `UndoEvent` (`#[non_exhaustive]`): `Started(id)`, `Sealed(id)`, `Undone(id)`, `Redone(id)`,
  `Dropped(id, reason)`.

On `TextArea`: `undo_reports(on)` (builder), `set_undo_reports(on)`, `reports_undo()`,
`take_undo_events() -> Vec<UndoEvent>`, `undo_head()`, `redo_head()`, `open_undo_step()`,
`end_undo_step()`. On `TextField` the same seven without the builder
(`set_undo_reports`, `reports_undo`, `take_undo_events`, `undo_head`, `redo_head`,
`open_undo_step`, `end_undo_step`). On `FramedField`: `with_undo_reports()`, beside `with_undo`
(it does not turn undo on). `undo()` and `redo()` still return `bool`; there is no `undo_step`
method: read `undo_head()` before the call, and the `Undone` event names the step anyway.
`FieldInput`, `FieldOutcome` and `controls::field::Outcome` did not change.

## Semantics

- **Ids and heads work with the reports off.** Reports only control the queue: off by default,
  `set_undo_reports(false)` empties it, turning it on does not backfill.
- **`undo_head` and `redo_head`** are the steps `undo` and `redo` act on next, and `None` exactly
  when `can_undo` or `can_redo` is false (a read-only area, undo off, a secret field).
- **Open step.** `open_undo_step` is the step the next typing, Backspace or Delete may still
  join: not sealed, last, a typing, Backspace or Delete step, one edit. A paste, Enter, a replace,
  a menu item and `TextArea::insert` are never open. `None` in a read-only area, with undo off
  and in a secret field.
- **`Started(id)`** when an edit pushes a new step; a joined edit keeps its step's id.
- **`Sealed(id)`**, once per step, when an open step stops being joinable while it is still the
  last step: a `seal` (caret move, `set_selection`, a press, `end_undo_step`) or the next edit
  starting a step of its own (a word after a space, another kind, another place). A second seal
  reports nothing. Undoing the open run reports `Undone` only. A redone step is never open.
- **`Undone` and `Redone`** come from the one place every path goes through: Ctrl+Z, Ctrl+Y,
  Ctrl+Shift+Z, the edit menu and direct `undo()` / `redo()` calls.
- **`Dropped`.** `NewEdit` for each redo id a new edit empties, smallest id first. `StepCap` or
  `ByteCap` for the oldest step trimmed: `StepCap` when the step count was over
  `MAX_UNDO_STEPS`, else `ByteCap`; a typing run that grows past `MAX_UNDO_BYTES` drops the
  oldest steps and keeps its own id. `Cleared` for every step when the history is emptied: the
  undo ids, then the redo ids, each smallest first. A `TextField` commit through `set_text`
  therefore reports `Dropped(Cleared)` for every id (an app whose old commit path was undo-off
  will see this once undo and reports are on).
- **Order** inside one call is the order things happened, for example
  `[Sealed(prev), Started(new), Dropped(old, ByteCap)]`.
- **`end_undo_step`** seals and returns the id of the run it closed, or `None` (then nothing is
  reported). It records nothing and changes no text.

## What still does not seal, and what the application does

Changing grouping would change undo in mdview and mdedit, so these keep today's behaviour:
opening the edit menu by Shift+F10 or the Menu key, `cancel()` (focus loss, `PressLost`, a scale
change, through `on_event` too) and a field's right or left press at its caret. After any event
that leaves `menu_open()` true, and on `Event::Focus(false)`, the application calls
`end_undo_step()` (before or after `on_event`: neither records anything). Tests pin that the
`TextArea` keyboard menu, `cancel()` and the host's focus loss, `PressLost` and scale change do
not seal. The field's caret press and keyboard menu are the code that was there before and are
not touched; no new test presses a `TextField` (it needs a graphics context).

In a read-only `TextArea`, `open_undo_step()` is `None`, but `end_undo_step()` still closes a run
that was open before `set_read_only(true)`, returns its id and reports `Sealed`, so the run is not
left open when the area is made editable again. A test pins it.

## Differences between the two widgets

`TextArea` seals on every press, on every key that moves the caret and on `set_selection`.
`TextField` seals only when the caret or anchor actually moved (and at the next edit when the
caret is not where the last step left it), so `Sealed` comes at different moments: End at the end
of a field seals nothing.

## Drain rule, clones, and what is left out

- The queue is not bounded while reports are on and nobody reads it. Drain it after every call
  into the widget, `set_text`, `clear`, `set_secret` and `set_undo` included.
- `TextArea` is not `Clone`. `TextField` and `FramedField` are: a clone continues the same id
  sequence and copies the waiting events, so ids belong to one value.
- Out of scope: the settings `Form` text rows (the suffix rows too), the `Palette` query box and
  the `Menu` filter field keep their `TextField`s private and do not report. A secret field,
  shown or not, has no head. A combo box's field reports through
  `field_mut().set_undo_reports(true)`.

## Open questions, answered

- Should the toolkit seal on the keyboard menu, on focus loss and at a field's caret by default?
  mdmail answered that it calls `end_undo_step()` itself, so the default stays.
- Ids from the toolkit's own fields? mdmail: not needed.

## Departures from the brief

- The roadmap id is `K-steps` in the Barbican K table and the file is named
  `barbican-k-steps-undo-step-ids.md`, as the cross-check corrected.
- The new tests are in their own files (`textarea/undo_history_tests.rs`,
  `textarea/undo_steps_tests.rs`, `textarea/undo_host_tests.rs` mounted as `mod host`,
  `textfield/undo_step_ids_tests.rs`, `controls/field_undo_tests.rs`), not in `edit_tests.rs`.
- Inside `Step` the id is an `Option<StepId>` (not a `u64` with 0 for none): same behaviour.

## Tests

History (a model rebuilt from the events alone against the history, fixed-seed LCG, runs across
the step cap), the 501st step, the byte cap with a joining run, new edit, seal once, undo of
the open run, reports off. `TextArea`: Ctrl+Z, Ctrl+Y and the menu, right presses (no selection:
once, wherever; inside a selection: none), caret keys, `end_undo_step`, never-open steps, the
keyboard menu and `cancel()`, read-only, `set_text`, the step cap; `host`: focus loss, `PressLost`
and scale do not seal. `TextField`: undo and redo keys, seals only on a move, `end_undo_step`,
`set_text`, `clear`, `set_secret`, `set_undo(false)`, clones. `FramedField::with_undo_reports`.
None depends on a font's widths.

## Run and not run

Run, on Windows:

- `cargo fmt --all --check`
- `cargo clippy --release --workspace --all-targets -- -D warnings`
- `cargo clippy --release -p mdshared-ui --all-targets --features recycle,media-session,notify,a11y,host,term -- -D warnings`
- `cargo clippy --release -p mdshared-ui --all-targets --features host -- -D warnings`
- `cargo test --release -p mdshared-ui --features recycle,media-session,notify,a11y,host,term undo`
  (81 passed), and `host::focus_loss`
- `cargo test --release --workspace` (no failures), after merging main
- `bash .github/scripts/check-catalogue.sh` and `bash .github/scripts/check-unsafe.sh`

Not run: Linux and macOS (CI), the host example, a press or menu test on a `TextField`. Nothing
was drawn, so nothing was looked at by a person.
