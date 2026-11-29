# A host window kept in the background (`host::Config::background`)

Test, automation and screenshot runs open real windows. Barbican's automation and the toolkit's
own example runs should never take the keyboard from the person at the machine or come up over
what they are working in. Barbican did this behind winit's back: it set `WS_EX_NOACTIVATE`
again after every event, because winit writes the whole extended style again after many of its
calls, and it skipped maximize and minimize in automation mode. The host now does it itself, as
an opt-in on its `Config`.

## API added (all additive)

- `host::Config::background(self, bool) -> Config`: off by default. Off, nothing changes.
- `host::Config::background_from_env(self) -> Config`: `background(true)` when the
  environment variable `MDSHARED_BACKGROUND` is `1`, `true`, `yes` or `on` (any case, spaces
  around ignored). Any other value, or none, leaves the config as it was, so it never turns off
  an application's own `background(true)`.
- `host::BACKGROUND_ENV: &str = "MDSHARED_BACKGROUND"`.
- `host::Cx::restore(&mut self)`: brings a minimized window back to how it was before
  (maximized or not), else a maximized one to its normal size. Nothing for a window that is
  neither. On Wayland it does nothing at all, also for a maximized window: winit cannot tell
  whether a window is minimized there (`toggle_maximize` restores a maximized one). Background
  or not, this is new: before it, an application had no host call to undo
  `Cx::minimize`.
- `host::Cx::background(&self) -> bool`.

The host never reads the variable on its own. It would be the least code, but then every
application pinned to the toolkit would change behaviour when a variable it never asked for
was set. Instead each example calls `background_from_env()` (one line in its `Config`), and an
application that wants the same for its own automation calls it too.

Examples that honour it: `host`, `host_regions`, `child_windows`, `webview_child`, `dnd`,
`rename`, `field_input`, `scroll_dialog`, `settings_textfield`, `term_backdrop`, `textfield`,
`colour_picker`. `controls` was left alone because another branch is changing that example
now; it is a one-line change after that branch lands. `webview_child` skips its three checks that
need the window active (the child-focus events, `cx.focused()`) in the background and says so;
they would fail there by design.

`examples/host.rs` has a new `--cycle` flag. It runs the host's own state changes on named
timers, one every 400 ms from 0.5 s in: maximize, minimize, restore, restore, minimize and
restore at normal size, maximize and restore by `toggle_maximize`, the title row's double click twice, hide, show. Each step prints
the state it left behind.

## What holds, by system

**Windows** (`platform/background.rs`, new, in `.github/unsafe-allowed.txt`):

- The window is made with winit's `with_active(false)`. winit then shows it with
  `SW_SHOWNOACTIVATE` (its `MARKER_ACTIVATE` flag stays off, so every later show is
  `SW_SHOWNOACTIVATE` too), and the host draws the first frame unfocused (`attrs.active`).
- Before the first show, the window is put in the Z order just behind the foreground
  window. It is not put there when the foreground window is always on top, belongs to this
  process, or there is none.
- It gets `WS_EX_NOACTIVATE`, and a replaced window procedure, chained like `snap`'s, keeps the
  style through `WM_STYLECHANGING` when winit writes the extended style again. So a press, a
  move by the title row (`drag_window`) and a resize from the edge do not activate it, and the
  system does not activate it when the foreground window closes or is minimized. The same
  procedure answers `WM_MOUSEACTIVATE` with `MA_NOACTIVATE`, so the press still reaches the
  application and the window is not activated.
- Inside the host's own `show_window` / `hide_window` / first show, `toggle_maximize`,
  `title_double_click` and `restore`, the procedure adds `SWP_NOACTIVATE | SWP_NOZORDER` to
  every `WM_WINDOWPOSCHANGING` (a thread-local guard, `quietly`). winit's `SW_SHOW`,
  `SW_MAXIMIZE` and `SW_RESTORE` then neither activate nor raise the window. What the person does
  (taskbar button, Alt+Tab) is outside the guard and activates it as usual.
- `Cx::minimize` is `SW_SHOWMINNOACTIVE` (winit's `SW_MINIMIZE` activates the next window), with
  `WPF_RESTORETOMAXIMIZED` set when the window was maximized. Then winit's `set_minimized(true)`
  is called. It finds the window minimized already and only updates its own record.
- `Cx::restore` of a minimized window is done here as well, not by winit: `SW_MAXIMIZE`
  when the placement says the window was maximized, else `SW_SHOWNOACTIVATE`, both inside the
  guard (`SW_SHOWNOACTIVATE` does not activate, but on its own it can raise the window).
  winit's own `SW_RESTORE` is followed by a rewrite of the style from what winit last recorded,
  and the first run showed that this leaves a window minimized from maximized at its normal
  size.
- A hidden window stays hidden through `Cx::minimize` and `Cx::restore`. The commands that
  change its state also make it visible, so each is followed by `SW_HIDE`, as winit does for
  its own calls; the window can be on screen for the moment between the two. `cx.hidden()` is
  not touched, and `show_window` draws before it shows as before.
- The host makes no `SetForegroundWindow`, `focus_window` or `request_user_attention` call of
  its own. The only `SetForegroundWindow` in `mdshared-ui` is the tray's, for its own menu
  window. The press that hands the keyboard back from a native child (`focus_parent`) runs only
  when the child already has this thread's focus.

**macOS**: in the background the event loop is built with
`with_activate_ignoring_other_apps(false)`, so the application is not brought forward at
launch, and the window is made with `with_active(false)`. Showing it is still winit's
`makeKeyAndOrderFront`. It becomes the application's key window, which takes no keyboard from
another application while this one is not active. Maximize and minimize are winit's (`zoom`,
`miniaturize`). Compiled for `x86_64-apple-darwin` (see below); not run.

**Linux**: winit 0.30.13 ignores `with_active` on X11 and Wayland. The window manager or
compositor decides whether a new window gets the keyboard, and the host adds no request of its
own. Not done: `_NET_WM_USER_TIME = 0` on X11, which asks most window managers not to focus a new
window. It is cheap, but it needs the X connection in the host and was not run anywhere. Compiled
for `x86_64-unknown-linux-gnu`; not run.

On X11, `Cx::restore` of a minimized window does nothing in the background: winit 0.30.13's
`set_minimized(false)` sends `_NET_ACTIVE_WINDOW`, which asks the window manager to activate the
window, and the background promise is that the host never does. The application sees a window
that stays minimized (`is_minimized()` stays `Some(true)`, no event, no frame) until a person
brings it back. A maximized window that is not minimized is still brought to its normal size.
XWayland counts as X11. Out of the background nothing changes.

**Not covered anywhere**: what the application asks for itself through `Cx::window()` (a
`focus_window`, a `set_maximized` of its own), windows it opens itself, and a native child it
gives the keyboard. In one of three `webview_child` runs the window was briefly raised above the
foreground window around wry's programmatic focus, though the foreground did not move. In the
other runs it stayed behind.

## What was run

On Windows 11 with Rust 1.99.1, the release builds of the examples, with a PowerShell watcher
(`GetForegroundWindow` sampled every 20 ms from before the start to after the exit, plus the host
window's `IsWindowVisible` / `IsZoomed` / `IsIconic` and whether the foreground window is above it
in the Z order):

- `host --seconds 3` with `MDSHARED_BACKGROUND=1`: foreground the same before and after, no
  change seen in between. The window stayed behind the foreground window the whole run.
- Control, `host --seconds 5 --cycle` without the variable: the window took the foreground
  91 ms after the start (61 ms in a second run), so the watcher does see a steal.
- `host --seconds 5 --cycle` with the variable: no change of the foreground, and the window
  stayed behind the foreground window through the whole cycle. The window states (zoomed,
  iconic, restored to maximized, normal, hidden, shown) matched the control run step for step.
- With the variable, `host_regions --seconds 2`, `dnd --seconds 2`, `rename --seconds 2`,
  `child_windows` and `webview_child` (two runs, exit 0, its keyboard checks skipped): no change
  of the foreground caused by the run. In one `webview_child` run the foreground moved to
  Explorer and then to another application 3.4 s in. A window of `explorer.exe` with no title
  coming first looks like the person switching windows; it was not seen again in the rerun.

Not shown, and the reason: the guard's own effect on a later maximize or restore. With the guard
turned off on purpose (a test build), the cycle also left the foreground and the Z order alone,
because Windows' foreground lock already refuses activation to a process that is not in the
foreground. The guard matters for a process that still holds the right to come forward, as the
control run did at launch. Neither run showed it doing harm. The same holds for `drag_window`
and a click: nobody pressed or dragged a background window, and the Windows guarantee for those
is `WS_EX_NOACTIVATE` plus `MA_NOACTIVATE`.

After the review of the first version, `host --seconds 7 --cycle` in the background was run
twice with the fix for the restore to normal size and twice without it. A watcher put the host
behind a window of its own while the host was minimized the second time, and sampled the Z order
every few ms. Without the fix the restore raised the host above that window; with it the host
stayed behind, through the rest of the cycle too. The host never became the foreground window in
the four runs, and the foreground window stayed above it in both builds.

Tests added after that review: in `host::tests`, the step `restore` takes (nothing where the
minimized state is unknown, or where un-minimizing would activate); in
`platform::background::tests`, a hidden window through minimize and restore, a restore to normal
size under another window (both fail without their fix; these two use windows of the test's own
placed off every screen, the second one shown there), and no entry left when the procedure is not
replaced.

Tests of the first version: `host::tests` gained two (the builder, and the variable's values: on only with
1/true/yes/on, never off, not Unicode is off). `platform::background::tests` has four, on
hidden windows of the test's own (`WM_MOUSEACTIVATE` answered `MA_NOACTIVATE`; the style survives a
rewrite of the whole extended style; the guard adds the flags only inside `quietly`, nested,
and ends after a panic; nothing for a handle that is no window).

Checks (Windows, Rust 1.99.1): the ten commands of AGENTS.md pass (workspace tests 2939
passed, 0 failed, 53 ignored; `host::` with `host` 93; the full-features filter 211;
`platform::background` with `host` 7), as do
`fmt --check`, `check-catalogue.sh` and `check-unsafe.sh`. `clippy -p mdshared-ui --all-targets
--features host -D warnings` passes for `x86_64-unknown-linux-gnu` (stub `pkg-config`) and
`x86_64-apple-darwin`. Those are type-checks: nothing was linked or run there.

Not run: Linux, macOS. Not seen by a person: no one has watched a background window open, or
clicked, dragged or Alt+Tabbed to one.
