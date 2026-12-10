# The window's moves and its place, from the host (`host::Event::Moved`, `window_state::Saver`)

Roadmap W12. A survey of the applications (2026-12-08) found five copies of the same code
around `window_state`: mdmail, Sözlük and Claude Switch read winit's `WindowEvent::Moved` in
`App::raw` because the host reduced no move event, and Purge and mdhub wrote placement code of
their own. Each also wrote the same small state machine: note that the window changed, wait
until it stops, capture, write the settings value if it is a new one.

## API added (all additive)

- `host::Event::Moved { x: f32, y: f32 }`: the window's top-left corner on the desktop in
  logical px (winit's outer position in physical screen px, divided by the window's scale).
  Not sent while the window is minimized (Windows parks a minimized window at -32000, -32000
  and reports the move), and never on Wayland. Nothing is redrawn for it.
- `window_state::Saver`: `new()`, `with_delay(Duration)`, `with_saved(&str)`,
  `changed(now) -> Instant`, `deadline()`, `due(now)`, `settle(now, Option<&WindowState>)`,
  `flush(Option<&WindowState>)`, `capture(now, &Window)`, `capture_now(&Window)`, `saved()`,
  `delay()`; `window_state::SAVE_DELAY` (500 ms).
- `window_state::restore_setting(value, &monitors) -> Option<Placement>`: `from_setting` and
  `restore` in one call, pure.
- `window_state::place_saved(&window, value) -> Option<Placement>`: the same with the window's
  monitors, then `place::set`; the caller maximizes when the placement says so (not under KDE
  on Wayland, see the next line).
- `window_state::restore_place(&window, value) -> Option<Placement>`: `place_saved` and the
  maximizing in one call. Under KDE on Wayland the move is a KWin script run a moment later on
  a helper thread, and the script un-maximizes the window before it sets the rectangle, so a
  maximize made by the caller right after `place_saved` could come first and be undone (found
  by the outside review of pull request 347). Here the maximize is the script's own last step
  (`w.setMaximize(true, true)` after `w.frameGeometry`); elsewhere it is `place::set` and then
  `Window::set_maximized(true)`, as before.
- `host::Cx::restore_place(&mut self, saved: &str) -> bool`: `window_state::restore_place` for
  a host window, without activating or raising a window kept in the background.

## Compatibility of the new variant

AGENTS.md says a variant added to a public enum breaks applications that match it
exhaustively. `host::Event` is `#[non_exhaustive]`, and says so in its doc, for this case:
an application in another crate cannot match it without a `_` arm, so no pinned application
stops compiling. What an application sees does change: its `_` arm now also runs on every
move, so one whose `_` arm does work (a redraw, a log line) does it on each move too; this was
accepted as built (the decision on pull request 347), with no switch. `Event::PressLost`,
`MenuKey` and `FilesDropped` were added the same way. The host did nothing with winit's
`Moved` before (it fell through to "not told"), and still passes it to `App::raw` first, so an
application that reads it there keeps working unchanged.

## Design

- **The delay is a debounce, driven by time passed in.** `changed(now)` sets the capture to
  `now + delay` and answers that instant; every further change moves it later, so a drag is
  captured once, where it ended. The saver reads no clock and starts no timer: on the host the
  application gives the instant to `Cx::timer_at`, elsewhere to `ControlFlow::WaitUntil`. An
  idle window has no deadline and asks for no wake-up.
- **A value is handed out only when it changed.** The saver remembers the value it handed out
  last (or the one `with_saved` said is in the settings) and answers `None` for the same value
  again, so a second wake-up, or a window moved and put back, costs no write.
- **A window that cannot be measured keeps the last value.** `capture` answers nothing for a
  minimized window and on Wayland; the saver then ends the wait and keeps what was saved.
- **`settle` and `flush` are the pure halves** of `capture` and `capture_now`: they take the
  state instead of the window, and are what the tests drive.
- **The corner in `Moved` is the one `capture` measures from.** Under a client-drawn shadow on
  Linux that is the surface's corner, not the content's (`Cx::content_rect` gives the
  content's). The event is the moment to tell the saver; the numbers are for a log or a
  window of the application's own that follows the main one.
- **The key and the file stay the application's.** Nothing here writes settings.

## The recipe on the host

```rust
// App::start
cx.restore_place(&saved);
self.place = Saver::new().with_saved(&saved);
// App::event
Event::Moved { .. } | Event::Resize { .. } => {
    let at = self.place.changed(cx.now());
    cx.timer_at("place", at);
}
Event::CloseRequested => {
    if let Some(value) = self.place.capture_now(cx.window()) { /* write it */ }
    cx.exit();
}
// App::timer_fired, name "place"
if let Some(value) = self.place.capture(cx.now(), cx.window()) { /* write it */ }
```

`examples/host.rs` does exactly this and prints the value in place of writing it;
`--place "<value>"` restores from a value.

## What was verified

- Tests, `window_state/saver_tests.rs`, on `anim::ManualClock`: nothing is captured before the
  delay is over and the change goes on waiting; a drag of 125 moves is captured once; a value
  already saved is not handed out again; a window that cannot be measured keeps the last
  value; closing takes a waiting change; zero and `Duration::MAX` delays; the saver against a
  plain model over 4000 seeded pseudo-random changes, wake-ups and closes; a place saved on a
  monitor that is gone, and coordinates far off the only monitor, come back inside it; damaged
  values and no monitor give no placement; `restore_setting` of a value saved maximized
  answers the rectangle `restore` gives and `maximized`. `place.rs` (Linux only): the KWin
  script for a saved maximized window un-maximizes, sets the rectangle and then maximizes, in
  that order and inside the loop over the process's windows, and is otherwise the same text as
  the script that does not maximize.
- Not run on KDE: the KWin script was tested as text only (compiled for Linux in CI); no KDE
  session was available here, so that KWin maximizes after the move is read from the script,
  not seen.
- Tests, `host_tests.rs`: the reduction of a move to logical px against plain division, the
  minimized case, nonsense scales.
- Run on Windows 11, in the background (`MDSHARED_BACKGROUND=1`), not seen by a person:
  `cargo run -p mdshared-ui --features host,a11y --example host -- --seconds 7 --cycle --place
  "x=5000.00;y=-3000.00;w=700.00;h=400.00;max=0;scale=1.0000;mon=GONE;monx=9000;mony=0;monw=1920;monh=1080"`.
  The window was placed inside the one monitor (`place: restored true`), every maximize and
  restore of the cycle gave `moved to ...` and `resize ...`, no move was told for the two
  minimizes, and the saver printed one settings value once the window had been still.
- Not run: a drag by a person (no input was sent to the desktop); a second monitor; a monitor
  unplugged between runs with a real window; Linux and macOS, where the code is winit's same
  calls and was not compiled for this change beyond what CI will do. On Wayland `Moved` is
  never sent by winit, by its own documentation; not observed here.
