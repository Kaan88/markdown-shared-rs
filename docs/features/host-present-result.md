# Each frame's present result (`host`, mdmail, 2026-12-04)

mdmail's Copy-code preview shows a confirmation for a short time. The wait must start only when
the frame that shows the confirmation has really reached the screen, not when the code asked for
the redraw. The host presented every frame and threw the answer away
(`let _ = buffer.present_with_damage(..)`), so the application could not tell a frame on screen
from one the system refused. Now the host numbers its frames and says how each present went.

## API added (all in `host`, feature `host`)

- `Presented`, a `#[non_exhaustive]` struct (the application never builds one):
  `frame: u64` (first frame 1, every frame the host draws takes the next), `ok: bool` (pixels
  handed over and taken), `attempted: bool` (false: nothing to present), `error: Option<String>`
  (the step, `resize`, `buffer` or `present`, and softbuffer's message), `reveal_ok:
  Option<bool>`, `on_screen: bool`, `repeat: bool`, `at: Instant`.
- `App::presented(&mut self, cx, report: &Presented)`, default body empty. Called on the loop's
  thread after every frame, when the draw, the present and the tree are done.
- `Cx::last_present() -> Option<&Presented>`: the same value, polled. The host stores it just
  before the callback, so the two always agree.
- `Cx::next_frame() -> u64`: the number the next frame will have.

## How an application waits for "my change is on screen"

1. Where the change is made: `let want = cx.next_frame(); cx.request_redraw(rect);`
2. In `presented`: when `report.frame >= want && report.ok && report.on_screen`, start the
   wait. (`frame >= want` because a hidden or minimized window keeps the damage and draws later;
   any frame drawn after the request carries it.)
3. A report with `frame >= want` and `!ok` means the change is not shown: `error` says why when
   `attempted`; ask for the redraw again.

Frames that present nothing say so: a redraw asked for wholly outside the window draws and
presents nothing, but still takes a number, and its report has `attempted` false, `ok` false and
no error, so a waiter is answered and does not claim a present. No frame is numbered while the
window is hidden or minimized (nothing is drawn; the damage waits).
An expose with an empty damage queue reports only the repeat of the previous frame.

## Design choices

- **A trait method, not an `Event`.** `Event` is `non_exhaustive`, so a variant was allowed, but
  an application whose `_` arm reacts to unknown events (a redraw, a log) would then change
  behaviour on every frame. A default method changes nothing for an application that ignores it.
- **`ok` is about the present; the reveal is apart.** The Windows reveal (PR #215: `GetDCEx`,
  `BitBlt` per piece, `GdiFlush`, before a native child moves) already returned a `bool` that
  was dropped. It is now `reveal_ok`: `Some(true)`, `Some(false)` (a GDI call or a piece failed;
  the frame's own present still ran), or `None` (no reveal: every frame off Windows and every
  frame without a moving child). It carries no text: the platform calls give none.
- **`on_screen` and `repeat`.** The launch frame and the first frame after `show_window` are
  presented to a window that is still hidden, then shown and presented again. The first has
  `on_screen` false. The second, and the present of an expose (the system asked for the
  window's pixels), are reports with `repeat` true and the number of the last frame drawn; they
  take no new number.
- **`at`** is read just after the present returned. It is not the time the compositor showed it.

## What `ok` cannot see on Windows

softbuffer 0.4.8's win32 backend (`present_with_damage`) calls `BitBlt` on its own window DC and
its own memory DC once per damage rectangle and throws the result away, then validates the
window and returns `Ok(())`. Its only error is a damage rectangle that does not fit an `i32`.
So on Windows `ok` means "the present was called and no error was reported", not "the pixels
landed": a `BitBlt` that fails (a lost device context, a locked or switched
session) still gives `ok` true while the old pixels stay. On Windows, `ok` has no false
negatives. It is false only when there was nothing to present (`attempted` false and no
`error`) or softbuffer returned an error from `resize`, `buffer` or
`present_with_damage` (its win32 backend only fails for a damage rectangle that does not fit
an `i32`). On X11 and Wayland an error can follow a partial submit.

The toolkit cannot repeat or inspect that call (softbuffer's DCs are private), and no check
after it is reliable. Probed on Windows 11 with `BitBlt` on the screen DC:

| Case | `BitBlt` | `GetLastError` | `GdiFlush` afterwards |
|---|---|---|---|
| Good blit | TRUE | 0 | TRUE |
| Source DC already deleted | FALSE | 0 | TRUE |
| Destination DC invalid | FALSE | 6 | TRUE |

- `GdiFlush` reports only failures of calls still in the thread's GDI batch; it answered TRUE
  after both failed blits.
- `GetLastError` is set for some failures and not others, is not promised for `BitBlt`, and
  other calls between the present and the read can set it, so it would miss real failures and
  invent false ones.
- Reading a pixel back is slow and wrong for layered or frosted windows and under DWM.

The probe used the screen DC, not a softbuffer window DC. A truthful `ok` needs the host to own
the `BitBlt`, or an upstream softbuffer fix: roadmap row W11. An application that must be sure
should treat `ok` as "not refused" and, for a confirmation that matters, ask for the redraw
again.

## Not done: input timestamps

Native input-queue timestamps for key and mouse events were left out. winit 0.30 does not give
them (its events carry none), so the host would have to call `GetMessageTime` inside its own
handlers on Windows and invent a source elsewhere, and `GetMessageTime` is only right inside the
message that is being handled, which winit's batching does not promise. That is not cheap or
clean, so no `Event` field or variant was added.

## Tests

`host/presents_tests.rs`, no window: the counter (first number, `next`, `drawn`), success,
a failure injected through `draw_place_present`'s present closure (which now returns what the
present returned), the frame with nothing to present, the reveal's result kept apart, a repeat
taking no number, that `last` equals the value the callback is given, and that a damage
rectangle with no area gives no softbuffer rectangle.

## What was run, and what was not

Run on Windows: the checks of AGENTS.md named in the commit. Not verified: Linux and macOS (CI
only); a real window (the glue in `host/run.rs`, `Host::report`, is exercised by no test; a
failing softbuffer call was never produced, only injected in the seam); that a present that
returned `Ok` has reached the glass (the compositor may hold it a frame); the reveal's result on
a real moving WebView2 child. Not seen by a person.

The review follow-up ran the frame counter and expose regression on Windows. It covered an
empty damage queue and a redraw request that clips entirely outside the window. The follow-up
did not exercise a real expose or run either Linux window backend.
