# `system_is_dark` off the UI thread on Linux (2026-11-26, roadmap X9)

`platform::system_is_dark` used to ask the settings portal on the calling thread with a 500 ms
limit and cache `false` when it did not answer. It now keeps the last good answer in
`platform::LastGood`, like `motion_reduced`, and only its first call waits (for the same 500 ms),
so an application that reads the theme once at start still gets the portal's answer.

- **The same state machine.** `platform::LastGood` (the last good answer, who is reading, who
  listens, the wake, and the stamp that drops a late answer) keeps the dark theme as it keeps
  the wish for less motion. `read_and_watch` is shared by the two: the caller passes the
  `LastGood` it fills, the portal namespaces whose `SettingChanged` signals concern it, and a
  function that reads the setting from an open bus. `motion_reduced` and `system_is_dark` differ
  only in those three arguments.
- **The first call is the old call's shape.** The first `system_is_dark` in the process starts
  the helper thread and waits on a condition variable for its first answer, up to 500 ms (the old
  limit): mdview and mdedit, which call it once at start, behave as before. If no answer comes,
  the call gives `false` and stores nothing, so a later answer still wins. `LastGood::take_first`
  marks the one waiting call and `wait_first` does the waiting; neither is public.
- **Every later call never blocks.** `start_reading` takes the lock, claims a reading when none is
  under way and none listens (at most once a second), and starts the helper thread;
  `ask_in_background` is that plus the last answer at once. A reading whose answer is `None` (no
  bus, an error, a method call that timed out) changes nothing, so a dark theme is never
  overwritten with `false` because a read failed.
- **A hung portal ends the reading.** The connection is built with
  `zbus::blocking::connection::Builder::session()` and `method_timeout(5 s)`, so a `ReadOne` or
  `Read` that never answers fails with `ErrorKind::TimedOut` after five seconds: `read_dark`
  returns `None`, the last answer stands, and a later call (at most once a second) starts
  another reading. Only method calls are limited: zbus puts the timeout around the reply future
  of `call_method`, while the `SettingChanged` signal comes from the connection's broadcast
  stream, so the listener is not cut off. `read_dark` has no deadline of its own; the
  connection's method timeout bounds the call.
- **The same listener.** The first reading stays subscribed to the portal's `SettingChanged`
  signal and reads `org.freedesktop.appearance` `color-scheme` again at each change; only that
  namespace's signals count. The last answer wakes the application.
- **New API:** `platform::watch_system_dark(wake)`, the counterpart of
  `watch_motion_reduced(wake)`. On Linux it stores the wake in the dark theme's `LastGood`, and a
  wake given after an answer is called once at once, on the caller's thread. On Windows and
  macOS it is dropped and never called, because winit's `ThemeChanged` already tells the window;
  those two systems read the theme directly, as before.
- No signature changed, no public enum or struct gained a variant or a field, and Windows and
  macOS behave exactly as they did. The old one-shot `imp::portal_prefers_dark` (500 ms limit)
  is now a test helper only and shares `read_dark` with the production path.

Tests, none of which needs a D-Bus (`platform::dark_tests`), five in all:
`a_fast_first_answer_is_returned_by_the_first_call`,
`a_slow_first_answer_gives_false_in_time_and_a_later_call_sees_it`,
`a_slow_or_absent_answer_does_not_block_and_returns_the_last_good_value`,
`a_timeout_does_not_overwrite_a_good_value_with_false` and
`a_later_answer_updates_the_value_and_wakes`.

Fail-before evidence: the tests are compile-level. Renaming `ask_in_background` (which did not
exist before the first commit) made the three non-blocking tests and the production call site
fail with E0425. The two first-call tests use `take_first`, `start_reading` and `wait_first`,
which are new too, so they also do not compile on the old code; on Windows the old entry point
reads the registry and would make any behavioural assertion pass, so a compile failure is the
honest evidence. The second-reading check counts on a channel with a 100 ms timeout, and making
`claim_reading` always return true made it fail.

Run on Windows: `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --features
mdshared-ui/host,mdshared-ui/a11y -- -D warnings`; `cargo test --workspace --features
mdshared-ui/host,mdshared-ui/a11y --no-fail-fast -- --skip explorer_tests` (mdshared-ui: 1120
passed, 33 ignored; doctests pass; exit 0), and the five dark tests on their own. Earlier, on the
first commit of this work, the release workspace clippy and test, and the release clippy and
tests of `recycle`, `media-session` and `notify` plus the `a11y` clippy, also passed; the second
and third commits have only had the debug commands above. Not run: the release host, host+a11y
and term clippy/test commands, the host example, the release `a11y` tests, and the rest of the
matrix after that point. Linux: `cargo check -p mdshared-ui --all-targets --target
x86_64-unknown-linux-gnu` type-checked with a stub `pkg-config` (exit 0); nothing was linked.
**Not run on a real Linux desktop**: the portal thread, the `SettingChanged` listener and the
wake are type-checked only, and Linux CI runs the rest. macOS was not compiled.
