# The tray and the notifications off the caller's thread on Linux (`tray`, `notify`, 2026-12-08, `claude/tray-bus-thread`)

Claude Switch's window froze for seconds, and KDE greyed it out, on a machine at full load with
its swap full. One cause was here: the Linux backends of `tray` and `notify` made blocking D-Bus
calls on the caller's thread (the UI thread), each with a five-second limit. The tray built its
connection and called the watcher's `RegisterStatusNotifierItem` (plasmashell) in `Tray::new`,
and emitted its change signals in the setters; the notifier asked `GetServerInformation` and
`GetCapabilities` in `Notifier::new`, `Notify` in `show` and `CloseNotification` in `close`.
When plasmashell or the notification server is starved, each of those held the window up to five
seconds, and a signal could block when the socket backed up.

## What changed

**One bus thread per object.** Each Linux `Tray` and each Linux `Notifier` now owns a thread that
makes every call on its connection, in the order asked. The caller's calls hand work to that
thread over a channel and return at once.

- **Tray.** `set_icon`, `set_tooltip` and `set_menu` change the state the bus reads from, queue
  the signal and return. The thread takes everything queued at once and sends each kind of
  signal once (ten tooltips while the socket is blocked become one `NewToolTip`). The thread
  also registers with the watcher and keeps the icon up:
  - when the watcher does not answer in time, it asks again after 5 s, 10 s, 20 s, ..., at most
    one minute apart;
  - when there is no watcher, it asks again when one comes on the bus (heard through
    `NameOwnerChanged` on a second thread). That covers plasmashell starting after an autostarted
    application and plasmashell restarting, which the old code did not follow;
  - any change the application makes while not registered asks again, unless a pause is still
    running.
  Dropping the tray closes the connection at once, on a short thread of its own so the drop
  never waits for the socket. That releases the bus name, so the icon goes away even while the
  watcher still holds the registration (the call then fails at once and the tray's thread ends),
  and ends the second thread. A connection the thread finishes making after the drop is closed
  as soon as it is made.
  The bus name of a process's first tray is the same as before (`…-<pid>-1`); later ones count up
  instead of clashing.
- **Notifier.** `show` hands the notification to the thread and answers its `Id` at once;
  `close` returns at once. The thread asks its first question (`GetServerInformation`, then
  `GetCapabilities`) when it starts, and asks again before the next notification if that failed.
  The server's numbers stay inside, so clicks, buttons and closes still come back as `Event`s
  with the `Id` that `show` gave. Since the calls are in order, a tagged replacement still finds
  the server's number of the one it replaces, and a close the number of the one it closes. The
  thread closes its connection when it ends, so the signals' thread ends at once instead of at
  the next signal.
  - Dropping the notifier ends the thread once the calls queued before the drop are made, and
    waits for that, at most five seconds (one call's limit). So a `show` or `close` just before
    the application quits (returns from `main`, or drops the notifier on its way out) is still
    made, as when the calls were made on the caller's thread. A server that does not answer
    holds the drop five seconds at most; the thread is then left to finish alone, or dies with
    the process. The drop does not wait when every `show` and `close` was made already (the
    notifier counts those not made yet), nor when the server did not answer its last question
    (`Unavailable`) and no `close` is queued: a queued notification would only ask it again. A
    queued `close` is waited for even then, since one failed show does not mean the server is
    gone, and a notification left on the screen would outlive the application.
  - A tagged replacement the server did not take (it failed or did not answer in time) leaves
    the notification it was to replace on the screen. The tag already points at the
    replacement's `Id`, so that `Id` becomes an alias of the server's number of the one still
    shown: the next notification with the tag replaces it instead of showing beside it, and
    closing the replacement's `Id` closes it. Its clicks, buttons and dismissal still come with
    the `Id` it was shown with, whose action keys they are. The alias is forgotten with the
    number (a replacement taken, a close, the server's close).

**Waiting constructors keep their contract.** `Tray::new` and `Notifier::new` still wait for the
first answer (the watcher's registration; the server's information) and answer the same error as
before when it fails, without calling `wake` (the application gets no object to read). Each call
there is still limited to five seconds. After that, nothing waits on the bus, except dropping a
notifier (above).

## API added (nothing removed, no signature changed)

| Before | Added |
|---|---|
| `Tray::new(&Identity, &Image, wake) -> io::Result<Tray>` (waits for the watcher) | `Tray::new_background(&Identity, &Image, wake) -> io::Result<Tray>`: answers at once on Linux; on Windows and macOS it is `Tray::new` |
| `Tray::is_shown() -> bool` (always true on Linux) | `Tray::presence() -> tray::Presence { Unknown, Shown, Hidden }`; `is_shown()` is `presence() == Shown` and now follows the watcher on Linux |
| `Notifier::new(&Identity, wake) -> io::Result<Notifier>` (waits for the server) | `Notifier::new_background(&Identity, wake) -> io::Result<Notifier>`: answers at once on Linux; on Windows it is `Notifier::new` |
| — | `Notifier::availability() -> notify::Availability { Unknown, Available, Unavailable }` |

`Presence` and `Availability` are new enums: they do not change `tray::Event` or `notify::Event`,
which applications match exhaustively. `wake` is called whenever the presence or the
availability changes. `Unknown` is only the state of a `*_background` object before its first
answer, so **the first answer may be "unknown"**; read it again after a wake.

## Behaviour that changed under the same signatures (Linux only)

- `Notifier::show` returns `Ok(Id)` even when the server will not take the notification. Before,
  it answered the server's error, after up to five seconds. A notification the server did not
  take is not shown, its events never come, and `availability()` turns `Unavailable` with a wake.
  `show` and `close` now fail only when the notifier's thread has ended.
- `Tray::set_icon`, `set_tooltip` and `set_menu` return `Ok` once the change is queued. A
  signal that fails on the thread is not reported (the next change sends again, and a new
  registration makes the tray read everything).
- `Tray::is_shown` can now be false on Linux: after the watcher leaves the bus, after a
  registration that failed, and while a `new_background` tray waits for its first answer.
- Dropping a `Tray` mutes its `wake` (as `new_within` already did on Windows).
- Dropping a `Notifier` waits for the calls queued before it, at most five seconds; before the
  bus thread they were made in `show` and `close` themselves.

Windows and macOS are unchanged: their backends were not touched. On Windows `Tray::is_shown`
and `presence` read the same flag as before, and `Notifier::availability` is `Available`.

## What Claude Switch changes (`bins/claude-switch/src/tray_linux.rs`)

1. Make the tray with `Tray::new_background` instead of `Tray::new`. Do not treat `Ok` as "the
   icon is up". On each wake, read `tray.presence()`: `Shown` means the icon is up, `Hidden`
   means show the window another way (or keep running and let the tray's thread retry), and
   `Unknown` means no answer yet. Remove any loop that remade the tray after a failure: the tray
   now retries by itself and follows plasmashell restarting.
2. Make the notifier with `Notifier::new_background` instead of `Notifier::new`. Where the app
   asked "is there a notification server", read `notifier.availability()` and treat `Unknown`
   as "not known yet" (for example, show the setting but do not grey it out). Where the app
   relied on `show` answering an error to fall back (to an in-window notice), use
   `availability() == Unavailable` after a wake instead.
3. Keep calling `tray.events()` and `notifier.events()` on each wake as before. Click targets
   (`Event::Clicked`, `Action`, `Dismissed` with the `Id` that `show` returned) are unchanged.

An app that changes nothing still compiles. Its windows still wait in `new` (up to five seconds,
as before), but no longer in the setters, `show` or `close`.

## Run and not run

Linux (container, Rust 1.99.1): `cargo fmt --all --check`, the five clippy runs of AGENTS.md
with warnings as errors, `check-catalogue.sh`, `check-unsafe.sh`, `cargo test --release
--workspace` and the feature test runs of AGENTS.md. New tests run against a private
`dbus-daemon` that each test starts with a configuration that activates no service, and kills
when it ends (`src/testbus.rs`). Where `dbus-daemon` cannot be run, they pass with a line on
stderr. They cover:

- a watcher that holds the registration: `new_background`, `set_tooltip`, `set_icon` and
  `set_menu` all return while the watcher still holds it, the presence is `Unknown`, and once
  the watcher answers it turns `Shown` with a wake. The tooltip the tray then reads is the one
  that was set;
- an absent watcher turns the presence `Hidden`, and a watcher coming onto the bus turns it
  `Shown`;
- waiting `Tray::new` with no watcher answers `Unsupported`, as before, and calls no `wake`;
- dropping the tray takes its name off the bus, and does so at once (well inside the call's
  five-second limit) while the watcher holds the registration at its gate;
- a notification server that holds every call, `GetServerInformation` included: the notifier
  is made and three `show`s and a `close` return while the server holds them, all with
  `Unknown`. Once the server answers, the notifications arrive in order, a replacement carries
  the replaced number, the body is escaped for `body-markup`, and `ActionInvoked` and
  `NotificationClosed` come back as `Action` and `Dismissed` for the replacement's `Id`;
- an absent server turns `Unavailable`, and the next `show` after a server appears finds it;
- waiting `Notifier::new` with no server answers an error without a wake, and with one answers
  `Ok` and `Available`;
- two `show`s and a `close` just before the notifier is dropped have all reached the server when
  the drop returns; with a server that holds every call, the drop gives up at its limit
  (shortened in the test);
- a tagged replacement the server refuses: the next one with the tag goes out with the number
  of the one still shown, and closing it closes that number; a button and a dismissal of the
  one still shown come with its own `Id`, not the refused replacement's;
- dropping a notifier with nothing queued returns at once while the server holds its first
  question, and dropping one whose server did not answer returns at once with two `show`s
  queued against a server that holds them.

The bus tests were run 15 times in a row with no failure, and no `dbus-daemon` was left running.

**Review fixes (2026-12-09).** Four findings of a review were checked against the code and fixed:
the notifier's detached thread (calls lost when an application quit), a failed tagged
replacement (duplicate notifications, a close that missed), a dropped tray keeping its name
while the registration waited (up to five seconds), and a failing waiting `Tray::new` that called
`wake`. Each has a test above that failed with its fix taken out and passes with it. Run on Linux
(CachyOS): `cargo fmt --all --check`, clippy on `mdshared-ui` with and without `notify` (warnings
as errors), `cargo test --release -p mdshared-ui --lib --features notify -- tray notify`,
`check-app-docs.sh` and `check-changes-entry.sh`. Not run: the rest of AGENTS.md's runs, a real
tray or notification server, Windows and macOS (their backends are not touched).
A second review found two problems in those fixes, also checked against the code and fixed.
The drop waited for the thread to end, not for what was queued, so a drop with nothing queued
(a `new_background` notifier whose server held its first question) held the window up to five
seconds, and shows queued for a server known absent each asked it again while the drop waited;
the notifier now counts the shows and closes not made yet, and the drop does not wait when
there are none or the server is `Unavailable`. And the refused replacement's `Id` took over the
shown notification's events, so a button press came with an `Id` whose notification declared no
such action; the `Id` is now only an alias for replacing and closing. Each has a test that
failed with its fix taken out. Run on Linux (CachyOS): `cargo fmt --all --check`, clippy on
`mdshared-ui` with and without `notify` (warnings as errors), `cargo test --release -p
mdshared-ui --lib --features notify -- tray notify` three times, `check-app-docs.sh`. Not run:
the rest of AGENTS.md's runs, a real notification server, Windows and macOS.
A third review found that the `Unavailable` shortcut also skipped queued closes, though one
refused show marks a server that is there `Unavailable`: a notification closed as the
application quit stayed on the screen. The closes are counted apart and waited for even then
(test `a_close_queued_after_one_failed_show_is_still_made_when_the_notifier_is_dropped`, which
failed without the fix). An alias replaced in turn is forgotten, so a chain of refused
replacements keeps one alias, not one per replacement.

Not run: a real KDE Plasma or GNOME tray or notification server, a starved plasmashell, Claude
Switch against this branch, the Windows and macOS test suites (their backends are unchanged;
nothing was compiled for them here). Not seen by a person.
