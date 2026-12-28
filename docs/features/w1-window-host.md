# The window host for one window (`mdshared_ui::host`, feature `host`, roadmap W1 at Purge's scope)

`host::run(Config, app)` owns the winit loop, the softbuffer surface, the bitmap, the `Gfx` and
the window's one `Animator`; the application implements `host::App` (`start`, `event`, `draw`,
`message`, and with `a11y` `accessibility`) and keeps its models. Nothing is called back into a
widget. The application asks for things through the `Cx` each call is given. The module is a
directory: `host.rs` (the events, the trait, the config, the proxy), `host/cx.rs`,
`host/input.rs` (winit's input reduced), `host/frame.rs` (damage, deadlines, the present) and
`host/run.rs` (the loop).

- **Events** are winit's reduced to logical px: pointer move and leave, press and release,
  wheel (a notch is `WHEEL_LINE` = 48 px; winit's sign, so a wheel turned away from the user is
  +dy; Shift turns it sideways by `viewport::wheel_delta`), key presses as `keys::KeyName` with
  the modifiers and the typed text, input-method text and composition, modifiers, focus, scale,
  resize, theme, `Contrast`, the close request, `Wake` for a timer, and `Action` for an
  assistive technology. `Event` is `non_exhaustive`. A press carries its click count: presses of
  one button within `platform::double_click_time` and inside the system's double-click
  rectangle (`platform::double_click_size`: `SM_CXDOUBLECLK` by `SM_CYDOUBLECLK` device px,
  half each way; 4 x 4 off Windows), stopping at 3.
- **Damage:** `Cx::request_redraw(rect)` rectangles are joined into one; the frame draws that
  rectangle (the painter is clipped to it) and presents only it with `present_with_damage`
  (the whole buffer when its age is not 1). Resize, scale, a change of the backdrop or its
  palette (`Cx::set_backdrop`), and the window being seen again repaint everything.
- **Hidden windows:** a window covered (`Occluded`) or minimized is not drawn, and the
  animator's deadline does not wake it; timers still do. winit 0.30.13 never sends `Occluded` on
  Windows, so a minimized window is known by a `Resized` of zero width or height, or
  `is_minimized() == Some(true)`, and `occluded || minimized` is what every check reads.
- **One wake-up:** the animator's `end_frame` deadline (a caret's `blink_caret`, anything in
  motion) and the application's `Cx::wake_at` timer fold into one `WaitUntil`; with neither the
  loop waits. At the animator's deadline the host redraws what the frame said was moving
  (`Cx::animating`), else the whole window; at the timer the application gets `Event::Wake`.
  `Cx::wake_at` works from any call; an `Animator::wake_at` asked outside a draw waits for the
  next frame, as `Cx::anim`'s doc says.
- **Every animated value on every frame.** A partial frame still ends the animator's frame, and
  `end_frame` forgets the names it was not asked for. The host keeps it so, because the
  deadline of the next frame comes only from `end_frame` and the commonest partial frame (a
  caret's blink, which draws only the field) needs it; `App::draw` and the module doc say that
  every animated value is asked for on every frame whatever the damage (or named with
  `Animator::keep`).
- **Workers** send with `Proxy::send` (from `Cx::proxy`), which is `EventLoopProxy` underneath.
  After `Cx::exit` what arrives is dropped.
- **The window:** undecorated, a minimum size, the system shadow on Windows, the dark title-bar
  mode and corners from the config; the 8 px edge band of a restored window resizes it
  (`window::edge_at`, `drag_resize_window`) with the resize cursors, except over the snap
  rectangle and the places the application gives `Cx::set_no_resize` (a scroll bar along the
  right edge), and not before the pointer has been seen (it starts at 0,0, the corner); the
  title row is the
  application's (`Cx::drag_window`, `title_double_click`, `toggle_maximize`, `minimize`);
  snap layouts by `Cx::set_maximize_button`, re-sent after a change of scale.
- **Backdrop, Windows only:** `Cx::set_backdrop(Backdrop::Mica, &pal)` runs `frost::Frost` (so
  `platform::set_backdrop`) with `tokens::allowed_backdrop(want, high_contrast)`, and Frost
  still refuses it when the system shows none; `Cx::frost(p, rect)` marks chrome for it within
  the damage. The host reads high contrast at start, on `ThemeChanged`, when the window gains
  the keyboard, and when `platform::watch_contrast` wakes it (the host takes that one wake; an
  application of the host does not call it), and sends `Event::Contrast` on a switch, and on
  every wake of the watch while high contrast is on (one contrast theme for another, or the
  theme's colours arriving after the switch, which the watch reports apart). Off
  Windows there is no backdrop: stock softbuffer presents Xrgb8888, so the keyed-out chrome
  showed black on KDE Wayland; the host reports none (`Cx::frosted` is false) until it presents
  with alpha, and does not read the contrast there (the portal read can wait half a second).
- **First frame:** created hidden, drawn and presented, shown, presented again. mdview's rules;
  no DWM cloak, as mdview uses none. It is drawn as focused (winit's `with_active`, true by
  default, activates a window when shown), so the chrome does not flip at launch; if the window
  has no keyboard once shown, it is drawn again unfocused and the application gets
  `Focus(false)`.
- **Accessibility** (`host,a11y`): the tree's types (`accesskit`) are in plain `[dependencies]`
  and build everywhere, so `App::accessibility`, `Event::Action` and `access_rect` exist on every
  system; the adapter (`accesskit_winit`) is Windows-only. The host owns an `a11y::Tree`: the
  application adds its nodes in `App::accessibility(cx, tree)` and answers the focus, and the
  host begins and ends the tree, so AccessKit gets only what changed and the activation handler
  is served the whole tree. On Windows `Adapter::with_mixed_handlers` is made before the window
  is shown. The nodes are asked for once after the first frame, before the window is shown, then
  only once an assistive technology has asked (Windows' adapter stays active after that, for
  the life of the window, so the cost is paid from then on): after a call that asked for a redraw or said
  `accessibility_changed`, after a resize or a change of scale, after the frame when the call is
  followed by one (so a layout made in `draw` is read), and after a frame whose `draw` said
  `accessibility_changed` (an animation that moved something). A redraw asked for inside `draw`
  does not count; a redraw wholly outside the window draws nothing and the nodes are asked for
  at once. Before anyone has asked, nothing is built: one who arrives is served the last tree
  and the nodes are asked for again at once; asked before the first build, the handler answers
  nothing and the loop builds the first tree. Elsewhere the tree is not asked for.
- **What is not reduced** (touch, pen, key releases, a dropped file) reaches `App::raw` as
  winit's own event before the host's work. Touch is not mapped to the pointer: whether Windows
  also sends a winit window the mouse messages it promotes from touch was not tried. A wheel's
  `precise` is true for pixel deltas and for line deltas that are not whole notches (a precision
  touchpad on Windows). Motion named wholly outside the window redraws the whole window, so the
  animation's deadline is not lost.
- **A UIA client** finds two top-level windows of the process: the window, and winit's
  `Winit Thread Event Target`, a hidden helper with no name. A rig that finds the window by
  process id leaves that class out, or finds it by name.
- **Checked by hand after the audit (2026-11-25):** a UIA probe on the example, three runs: the
  window, the button by AutomationId `Hello` and the field are found with bounds where they are
  drawn, and Invoke arrives as a Click, also when the probe connects after the tree went stale.
  At scale 1 only. CI's Windows job runs the example for two seconds. The probe is
  `tests/uia/host.ps1`; it is not run by CI (it needs a desktop). softbuffer 0.4.8, already in the lock, became an
  optional dependency.

Deliberately not here (row W1b; several windows came later, [w1b-several-windows.md](w1b-several-windows.md)): tabs, the Linux client-drawn shadow and
corners, a backdrop off Windows (it needs a present with alpha), macOS specifics, key releases.
(Regions with their own damage, named timers and a hidden-but-alive window came later; see the
K1 section below.)

Run: 34 unit tests of the pure parts with `host,a11y` (33 with `host`): the damage join
against a plain min and max over random rectangles, the outward device rounding against fine
sampling, the folding of an animation's or a blinking caret's deadline with a timer, the covered
and minimized window (a minimized window wakes for timers only and comes back drawn whole), the
click count with its cap and the double-click rectangle, the reduction of positions, buttons and
wheels, the copy into the buffer, nonsense input. The example `examples/host.rs` (a title row
over Mica, a button with a tooltip after 600 ms, a blinking field, a worker ticking every second)
was compiled and run headless on Windows with `--seconds N`, after the rebase onto `feat/anim`:
a full first frame, then frames of only the footer (24,180 600x24) on each tick and only the
field (24,128 320x32) on each caret change, and the close on the timer. In one run the window
did not get the keyboard at launch: it printed `focus false` and drew once more, whole. In
another a script minimized it for 2.5 s with `ShowWindow`: the ticks kept coming and no frame
was drawn until the restore, which drew one whole frame. With `host,a11y`, a UI Automation
script found the window (framework `mdshared-ui`), the button by AutomationId `Hello` and the
field as an Edit, and its Invoke reached the app as a Click. **Not seen by a person**: the look,
Mica and frost, the drag, resize and snap, the tooltip (no pointer rested on it), the
first-frame rules (no white flash, no flip). Linux (`host` and `host,a11y`) and macOS were only
type-checked; the KDE Wayland fix (no backdrop off Windows) was not run there.
