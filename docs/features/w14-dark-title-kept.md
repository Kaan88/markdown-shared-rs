# The dark title-bar mode kept through a settings change (`host::Config::dark`, `Cx::set_dark`)

Roadmap W14, from mdmail (b2ad6e18, which re-asserts the mode from a window subclass of its
own; that commit could not be read from this repository, so this was written from the roadmap
row, the host's code and winit 0.30.13's source).

## The fault

winit does not remember a mode set behind its back. For a window with no preferred theme
(the host sets none, so that winit goes on reporting the system's changes), winit's window
procedure answers every `WM_SETTINGCHANGE` by calling its `try_theme` again, which puts the
*system's* app mode on the window (the window theme and the dark-colours composition
attribute), whether or not the system's mode changed. `WM_SETTINGCHANGE` is broadcast for any
setting at all, so a host window that was given another mode than the system's with
`Config::dark` or `Cx::set_dark` lost it at the first one. When the system's mode did not
change winit sends no `ThemeChanged` either, so the application had no event to act on.

## What the host does now (Windows only; nothing changes elsewhere)

- `platform/title_theme.rs` (new, `pub(crate)`, in `.github/unsafe-allowed.txt`): `keep(hwnd,
  dark)` records the mode for the window and puts a window procedure in front of winit's,
  replaced with `SetWindowLongPtrW` and chained with `CallWindowProcW` as `platform/background`
  and `snap` do. It passes every message on unchanged and, after winit's procedure has
  returned from a `WM_SETTINGCHANGE`, sets the recorded mode again with
  `platform::style_window` (the DWM attribute the host set it with). winit still sees the
  message first and still sends `ThemeChanged`, so `Event::Theme` is unchanged.
- The mode is read *after* winit's procedure returns. An application that follows the system
  calls `cx.set_dark(dark)` from `Event::Theme`; when winit delivers that event inside the
  message, the mode set again is the new one, not the old.
- The host calls `keep` after it styles the new window when the config called `Config::dark`,
  and from every `Cx::set_dark`. A second call changes the mode kept and adds no second
  procedure. The entry goes with the window (`WM_NCDESTROY`).
- **Order (from the outside review of pull request 347, finding 9).** When the config did not
  call `Config::dark`, the host still puts the procedure in front of the window when it makes
  it (`title_theme::install`, no mode kept: every message passes through and nothing is set),
  before AccessKit's adapter subclasses the window. AccessKit's adapter, when it is dropped
  before the window is destroyed (which is how the host ends: winit only posts the
  destruction), puts back the procedure it replaced (read in `accesskit_windows` 0.35.2,
  `subclass.rs`, `SubclassImpl::uninstall`). Had the keeper first come in at a later
  `Cx::set_dark`, in front of AccessKit's, that would cut it out of the chain: no settings
  change would reach it after that, nor the window's `WM_NCDESTROY`, and the destroyed
  window's entry would stay in the thread's list (no use after free, but a later window given
  the same handle would be taken for kept). Installed first, it is what AccessKit puts back.
- **The first pin sets the mode (finding 11).** On a window not pinned yet, winit may already
  have put the system's mode on it at a settings change without the host knowing; a first
  `Cx::set_dark` with the value the host last set used to record the pin and skip setting the
  mode, leaving the system's on until the next settings change. `Cx::set_dark` now sets the
  mode whenever the window is not pinned yet, and when the mode changes, as before.
- When the procedure cannot be replaced, nothing is kept and the mode lasts until the next
  settings change, as before; the window still opens.

## The decision: kept once the application chose a mode

`Config::new` opens with the light mode and always has. A config that never calls
`Config::dark`, in an application that never calls `Cx::set_dark`, is **not** kept: its window
goes on taking the system's mode at the first settings change, exactly as before this change.
The host cannot tell "light, because I said so" from "light, because I said nothing" by the
value, so `Config::dark(..)` records that it was called (a private field); `Config::dark(false)`
pins light. This keeps the change off unless used. The other choice, keeping the default light
mode for every host window, would be more uniform and would change what an application that
does nothing gets on a dark system; that is the owner's to decide.

## API

No new public item. `Config::dark` and `Cx::set_dark` do what their docs already said, for
longer. [behaviour change] for an application that calls either: after a settings change its
window keeps the mode it chose instead of the system's.

## What was verified

- Tests, `platform/title_theme.rs`, on Windows (`cfg(windows)`), with a hidden window that is
  never shown and whose own procedure stands in for winit (it puts a "system" mode on the
  window at `WM_SETTINGCHANGE`), the message sent to that window only: without the keeper the
  system's mode is left on the window; with it the kept mode is set again, after winit's
  procedure and with winit's answer returned, at every message, for dark and for light; a
  second `keep` changes the mode and adds no second procedure; a mode set inside the message
  is the one kept; other messages set nothing; the entry goes with the window; a window of
  another thread, a destroyed one and a null handle are refused. Where DWM lets the attribute
  be read back (`DwmGetWindowAttribute`, here on Windows 11 build 26300) the tests also assert
  the value DWM has. One of them also runs from `host_tests.rs`, since CI's `host::` filter
  does not select `platform::` tests.
- Tests, `platform/title_theme.rs` (also run from `host_tests.rs`), with a second stand-in
  subclass that keeps and puts back the procedure it replaced as AccessKit's adapter does:
  installed first, the keeper is still called after that subclass is taken off, and the
  window's destruction removes its entry; put in front of it (the order the host avoids), it
  is no longer called and its entry outlives the window; installed with no mode it sets
  nothing at a settings change, `kept` stays `None`, a later `keep` needs no second
  procedure and a second `install` leaves a kept mode alone; a window destroyed by winit's
  procedure inside the settings change gets nothing set after it and leaves no entry.
- Test, `host_tests.rs`: a config is kept only once `Config::dark` was called, dark or light;
  `Cx::set_dark` sets the mode when it changes and at the first pin whatever the value.
- Not tested: a `SetWindowLongPtrW` that fails on a window of this thread (it cannot be made
  to fail here; the refusals that can be provoked, another thread's window, a destroyed one, a
  null handle, are tested), and the real AccessKit adapter together with the keeper (the
  stand-in follows its source).
- Seen happening by a program, not by a person, on Windows 11 with the system in dark mode,
  with real winit: `cargo run -p mdshared-ui --features host --example dark_title -- --seconds
  2`, in the background. The example sends its own window, and only it, a `WM_SETTINGCHANGE`
  ("ImmersiveColorSet") and reads the window's dark attribute from DWM before and after.
  Pinned light: light before, light after; then `set_dark(true)` and the message again: dark
  after (`kept: yes`). With `--dark` the same the other way round. The control, `--no-pin`
  (no `Config::dark`, no `set_dark`): light before the message and **dark after it**, which is
  the fault, still there for a window that chose nothing.
- Not done: no setting of the system was changed and nothing was broadcast, so a real
  settings change (the wallpaper, the accent, the app mode switched in Settings) was not
  tried; the title bar's pixels were not looked at by a person (a host window is undecorated:
  the mode shows in the system's own parts, the shadow's edge and the window menu); a light
  system; Windows 10; a window with the `a11y` adapter and a pinned mode together beyond the
  `app_skeleton` example's two-second run.
- Linux and macOS: the new code is under `cfg(windows)`; the two call sites compile to
  nothing there. Not compiled for those targets here.
