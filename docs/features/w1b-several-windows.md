# Several windows in one host loop (W1b, part)

`mdshared_ui::host` (feature `host`) opens any number of top-level windows in the one loop winit
allows a process. Asked for by Inbound (a progress window for each download, modal dialogs, an
application that lives on in the tray) and planned for mdfile, whose spike S6 lists what stood in
the way. Example: `examples/windows.rs`.

An application with one window changes nothing: `host::run(config, app)`, `App`, `Cx` and `Proxy`
are as they were, and the host tests that existed before are unchanged. One thing differs in a rare
case: when the system, and not the application, destroys the only window, the program now ends
(`App::last_window_closed`, which ends it by default). Before, its loop went on with no window.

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

- **`Cx`**: `open_window(Config) -> Result<WindowKey, OpenError>`, `close_window`, `bring_forward`,
  `window_key`, `windows`, `is_open`, `owner`, `blocked`, `with_window(key, |cx| ..)` (everything a
  call may ask of its own window, asked of another), `app_window`.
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
- **Size.** A least size that is not said is no larger than the size, so a window of 400 by 180
  opens at that. The first window of a program, when it can be resized, still opens at 520 by 360
  or more, as it always did.
- **What a later window takes over** when its config does not say it: the fonts, the app id, the
  background mode, and the dark mode as it is now with whether it is kept. While no window is open
  it is what the first window had, with the dark mode set last. No `Event::Theme` comes then, so an
  application that follows the system gives `Config::dark`.
- **Timers belong to a window** and go with it when it closes. For a time that must outlive every
  window a thread of the application's own sends a message.
- **The loop waits for the earliest deadline of all windows**, and a window with nothing to do does
  nothing.
- **An owned window** opens centred over its owner, is minimized, hidden and closed with it, and on
  Windows stays above it without a taskbar button. `Cx::minimize` in it minimizes its outermost
  owner. Nothing is drawn in it while an owner is out of sight. Off Windows the system leaves it on
  the screen when its owner is minimized, so there it goes on being drawn and taking input.
- **A modal window's owner** is disabled (Windows) and told nothing a person does, on every system.
  A press it held is reported lost. A press on it brings the modal window forward (off Windows; on
  Windows the system beeps or flashes, as for any disabled window). What only ends a thing begun
  before is told all the same: files that leave the window, a committed or emptied composition, the
  end of the input method.
- **The disabled owner on Windows.** winit writes a window's whole style anew after a show, a hide
  and a maximize, without the bit that says disabled; the host's window procedure keeps it. And the
  system ignores a restore command for a disabled window, so the host restores a minimized owner
  itself when the command comes (the taskbar button's menu, `SwitchToThisWindow`); its dialog comes
  up with it.
- **Who gets the keyboard.** When a modal window closes, is hidden or goes with its owner, the
  nearest owner that stays open is enabled first and then given the keyboard, if the modal window
  had it; with another modal window over that owner, this other one gets it. **An owner is only
  activated, never shown or restored:** a dialog that asks "keep running in the tray?" can hide its
  owner and close itself in one call. Of `hide_window`, `minimize` and `bring_forward` in one call
  the later counts.
- **A window made with `activate(false)`** is not activated by its first show, also when it opens
  maximized (`OpenAt::Saved`), nor by coming back with its owner. `Cx::show_window` after a hide
  gives it the keyboard, as any window. winit maximizes and shows a maximized window with
  `SW_MAXIMIZE`, which activates whatever the window's flags and style say, so the host refuses that
  activation by a hook of the thread for as long as its own call lasts. The same holds for every
  such call on a window in the background. A window put back maximized is on the screen for a moment
  before its first frame, as with `Cx::restore_place` before.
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
several windows at a time in `run_gtk` and `run_gtk_native`, where `open_window` answers
`OpenError::OneWindow` while one is open.

## Orders that were checked

Each is a test with real windows on Windows (`host/loop_tests/`). "Active" is the window that has
the keyboard.

| Asked, in this order | What is there afterwards |
|---|---|
| Close the dialog | The owner is enabled and active |
| Hide the owner, close its dialog | The owner stays hidden, is enabled and not active; shown later, it is active |
| Minimize the owner, close its dialog | The owner stays minimized and is enabled |
| A dialog C over a dialog B over the main window: close B from C | Both are gone, the main window is enabled and active |
| The same, the main window hidden first | It stays hidden |
| Close a dialog while the person works in another window | That other window stays active |
| Open a second dialog, close the first | The owner stays disabled, the second is active |
| Two dialogs over one owner, close the one in front | The other is active; the owner is never told it had the keyboard |
| Show a hidden dialog, close the other one | The one shown is active; the owner stays disabled |
| Hide the dialog | The owner is enabled and active |
| Hide the dialog, hide the owner | Both stay hidden |
| Hide the dialog, show it again in the same call (from its own call and from its owner's) | It is there and active, the owner is disabled |
| Hide the dialog, open an independent window | The new window is active |
| Hide a window that has an owner and a dialog over itself | The dialog goes too, the outer owner is active |
| Hide the owner, show it | Its owned windows are back; the owner is active, or its dialog |
| Hide or minimize the owner, `bring_forward` a window it owns | Both are seen, the owned window is active |
| Minimize the owner, open a window it owns or a dialog, `bring_forward` it | Both are seen, the new window is active |
| Minimize an owner with a dialog (opened before or after), restore the owner from outside | Both are seen, the owner is disabled, the dialog is active |
| With a dialog open: hide, show, maximize, un-maximize, minimize, restore the owner | It stays disabled after each; it is enabled when the dialog closes, is hidden or is destroyed by the system |
| `bring_forward` a window, hide it | It stays hidden |
| `minimize` in an owned window, `bring_forward` it | It is seen and active |
| `bring_forward` an owned window, `minimize` in it | The owner is minimized |
| Press on a blocked window | Its dialog is active |
| Press on a blocked window, hide it; or hide it while the press is on its way | It stays hidden, and so does its dialog |
| An open over an owner that fails | The owner is enabled and active |
| A window with `activate(false)` opens and closes | The active window stays the same |
| The same with a saved place, normal or maximized, or in the background | The active window stays the same |
| Hide a window with `activate(false)`, show it | It is active |
| Hide it before it was ever seen, show it | The active window stays the same: that show is its first |
| Hide and show the owner of a window with `activate(false)` | The owner is active the whole time |
| Maximize, hide, show, minimize, restore a window in the background | The active window stays the same |
| Ask to show or redraw a window and close it in one call; close it in its own first draw | It is never on the screen |

## Measured

Release, `host,a11y`, scale 1, on Windows, on a desktop that is not shown. Other builds were running
on the PC. Earlier numbers here were of windows of 520 by 360: the least size kept them from the 400
by 180 they asked for.

`examples/windows.rs --measure N` at `a7c7cf97`: windows of 400 by 180 beside a main one of 520 by
300, five runs each.

| Windows | Private bytes | Working set | Processor time in 4 idle seconds | Frames drawn while idle |
|---|---|---|---|---|
| 1 | 8.1 to 8.2 MiB | 37.7 to 37.8 MiB | 0 ms | 0 |
| 3 | 9.2 to 9.3 MiB | 39.0 to 39.1 MiB | 0 ms | 0 |
| 10 | 13.4 to 13.5 MiB | 43.2 to 43.4 MiB | 0 ms | 0 |

About 0.6 MiB for each further window of this size. From the request to its first frame on the
screen: 4.6 to 10.7 ms over 55 windows.

**Against the base** (`faaaef1b`), one plain window of 520 by 360 that draws a line of text, from
the start of `main` to the first frame on the screen, 40 runs each, taken in turns: 58.1 ms before
and 58.1 ms at `11712487` (medians; the middle half 56.8 to 59.1 and 57.2 to 59.1). That program is
3,599,360 bytes before and 3,694,592 after.

## Checked

- `host/loop_tests.rs` and `host/loop_tests/`: the real loop with real windows, on a desktop of its
  own that is never shown (`CreateDesktopW`), so a test run opens nothing in the person's way and
  reads no real keyboard. Besides the orders above: a failure at every step of a later open, the
  earliest deadline whichever window has it, timers of other windows while a frame is held, no frame
  asked for while an owner is minimized, input to a blocked window, late messages, a window the
  system destroys, a scale change of one window, a tree for each window. `desk_tests.rs` checks who
  closes and who is blocked against random input.
- Such a desktop has no foreground window. The tests read the active window of the loop's thread in
  its place, which showing and activating a window change in the same way. That the keyboard really
  goes from one window to the other on a visible desktop, and never to another program, has not been
  seen.
- The rules were broken one at a time: 21 for the feature, 44 for the corrections after its first
  review, 14 for those after the second. Every break of a rule that is in the code now is noticed by a test. Checks that could not
  be broken visibly because another one did the same were taken out.
- winit sends no focus events on that desktop either. Where the host answers one (a blocked owner
  that is given the keyboard passes it to its dialog) the test gives it the event.
- A monitor of another scale is not there in the tests: they send the change of scale in the middle
  of the call that places a window of a fixed size, as the system does.
- **Not seen by a person:** anything on a visible desktop. That covers the look, Mica, snap layouts,
  two monitors of different scale, the taskbar buttons and the keyboard.
- **Linux:** the host's tests that open no window were run (`host`, and `host-shadow`); `host-gtk`
  was only type-checked. The tests with real windows are for Windows only, and no window was opened
  on Linux.
- **macOS:** type-checked with Clippy only, not run.
- That owned windows go on there while their owner is minimized is tested as a rule only.
