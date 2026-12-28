# Several windows in one host loop (W1b, part)

`mdshared_ui::host` (feature `host`) opens any number of top-level windows in the one loop winit
allows a process. Asked for by Inbound (a progress window for each download, modal dialogs, an
application that lives on in the tray) and planned for mdfile, whose spike S6 lists what stood in
the way. Example: `examples/windows.rs`.

An application with one window changes nothing: `host::run(config, app)`, `App`, `Cx` and `Proxy`
are as they were, and the host tests that existed before are unchanged.

## Use

```rust
// In an event, a message or a timer; not in `draw`.
let key = cx.open_window(
    Config::new("file.zip").size(400.0, 180.0).resizable(false).activate(false),
)?;                                              // independent, a taskbar button of its own
self.views.insert(key, View::progress());
worker_proxy.send_to(key, Msg::Progress(0.4));   // dropped when that window has closed

let dialog = cx.open_window(Config::new("Options").modal_to(cx.window_key()))?;

fn event(&mut self, cx: &mut Cx<Msg>, event: Event) {
    let view = self.views.get_mut(&cx.window_key()); // every call says which window it is about
    if event == Event::CloseRequested {              // the close button, Alt+F4, Escape in a dialog
        cx.close_window(cx.window_key());            // or `hide_window`; the host closes nothing
    }
}
fn window_closed(&mut self, _: &mut Cx<Msg>, key: WindowKey) { self.views.remove(&key); }
fn last_window_closed(&mut self, _: &mut Cx<Msg>) {} // goes on in the tray; the default ends it
```

## What was added

- **`Cx`**: `open_window(Config) -> Result<WindowKey, OpenError>`, `close_window`,
  `bring_forward`, `window_key`, `windows`, `is_open`, `owner`, `blocked`, `with_window(key, |cx| ..)`
  (everything a call may ask of its own window, asked of another), `app_window`.
- **`Config`**: `owned_by`, `modal_to`, `open_at(OpenAt)` (`System`, `Owner`, `Centre`, `At`,
  `Saved`), `resizable`, `activate`, `escape_closes`, `window_icon`.
- **`App`**: `window_closed`, `last_window_closed`, both with a default. **`Proxy`**: `send_to`.
- **`WindowKey`** (`FIRST`, `NONE`; never given twice) and **`OpenError`**.

## How it behaves

- **Each window has its own** size, scale, damage, animator, timers, focus, pointer, input method,
  cursor, backdrop, accessibility tree and hidden first frame. The font and drawing caches are
  kept once for all windows with the same fonts.
- **A window is made at once and shown after the call.** So a failure is the answer of the call that
  asked, nothing is left of the attempt, and the application can set the window up
  (`with_window`) before its first frame.
- **The loop waits for the earliest deadline of all windows**, and a window with nothing to do does
  nothing.
- **An owned window** opens centred over its owner, is minimized, hidden and closed with it, and on
  Windows stays above it without a taskbar button. `Cx::minimize` in it minimizes its outermost
  owner. Nothing is drawn in it while an owner is out of sight.
- **A modal window's owner** is disabled (Windows) and told nothing a person does, on every system.
  A press it held is reported lost. A press on it brings the modal window forward (off Windows; on
  Windows the system beeps or flashes, as for any disabled window). When the modal window closes, the owner is
  enabled first and then given the keyboard, if the modal window had it. A modal window the
  application hides frees its owner.
- **With no window open** the calls to the application come with `WindowKey::NONE`. Behind them is
  a hidden window that is made then and never shown; what is asked of it does nothing.
- **A second launch.** `handover::listen` belongs to a window, and that window may close. Listen on
  `cx.app_window()`, which lives until the loop ends, and answer with `bring_forward`.
- **While a person moves a window by its frame**, Windows runs a loop of its own in which winit's
  deadlines do not come. From two windows on the host keeps the others going by a system timer. A
  window alone waits, as before.
- `Cx::bring_forward` does not press Alt to get past the system's foreground rule, as winit's
  `focus_window` does. When the system refuses, it flashes the taskbar button.

Deliberately not here: tabs, and tabs torn into windows; staying above the owner on Linux and macOS;
several windows in `run_gtk` and `run_gtk_native`, where `open_window` answers
`OpenError::OneWindow`.

## Measured

`examples/windows.rs --measure N`, release, `host,a11y`, windows of 400 by 180 beside a main one
of 520 by 300 at scale 1, on a desktop that is not shown, five runs for three and ten windows
and three for one:

| Windows | Private bytes | Working set | Processor time in 4 idle seconds |
|---|---|---|---|
| 1 | 8.0 to 8.2 MiB | 37.7 MiB | 0 ms |
| 3 | 11.0 to 11.1 MiB | 40.8 MiB | 0 ms |
| 10 | 21.3 to 21.4 MiB | 51.1 MiB | 0 ms |

About 1.5 MiB for each further window of this size. From the request to the first frame on the
screen: 5.5 to 12 ms in most runs. In others single windows took up to 182 ms; other builds were
running on the PC then, which is the likely reason but was not proven.

## Checked

- `host/loop_tests.rs`: the real loop with real windows, on a desktop of its own that is never shown
  (`CreateDesktopW`), so a test run opens nothing in the person's way and reads no real keyboard.
  Among them: a failure at every step of a later open, the earliest deadline whichever window has
  it, timers of other windows while a frame is held, no frame asked for while an owner is minimized,
  input to a blocked window, late messages, a window the system destroys, a scale change of one
  window, a tree for each window. `desk_tests.rs` checks who closes and who is blocked against
  random input.
- 21 rules were broken one at a time. Tests noticed 20; the last was a check that could never act,
  and it was removed.
- **Not seen by a person:** anything on a visible desktop. That covers the look, Mica, snap layouts, two
  monitors of different scale, the taskbar buttons, and the keyboard going back to the owner: a
  desktop that is not shown has no foreground window, so no test can see that.
- **Linux and macOS:** type-checked with Clippy only (Linux also with `host-shadow` and `host-gtk`).
  No window was opened there.
