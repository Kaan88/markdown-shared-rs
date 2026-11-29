# Drag and drop inside a window (`dnd`, host file events, 2026-11-29, `feat/k8-dnd`, roadmap K8 = L7)

For Barbican (messages dragged onto a folder, folders reordered, files from Explorer onto a
compose window) and the file panes.

**Design.** `dnd` is a model, like `rows`, `grid` and `splitter`. The application tells a
`Drag<S, T>` about a press on a source, each pointer move, the target it finds under the pointer
(`set_target`, which answers whether it changed, so the application knows when to redraw), and the
release. The model answers with the application's own values, `Release::{Nothing, Click(S),
Drop { source, target }, Cancel(S)}`, and never moves anything itself.

- A drag starts only once the pointer is more than 4 px across or down from the press: the
  system's rule (`SM_CXDRAG`), a square, not a circle. A release away from every target cancels;
  so do Escape and `PressLost`, through `cancel()`.
- The drag image is the source's rectangle from the press, moved with the pointer, at opacity 0.85
  over a target and 0.5 away from all targets (`image()`); the application draws it between
  `begin_image` and `end_image`.
- `place::in_rows`, `in_sections` and `in_grid` turn a point into a `Spot`: a `Place` (before
  entry *i*, or onto *i*) plus what to draw, the insert line or the rectangle to light. The middle
  half of an entry is "onto" when the target takes things into it; otherwise the entry splits into
  halves. In a grid the line stays on the cell's own row at the end of a row. In a sections list a
  heading counts as the start of its group, or onto the group, and the sticky heading counts where
  it is drawn. `Place::moves(from)` gives where a reordered entry ends up.
- `AutoScroll`'s speed grows with the square of the depth into a 40 px band along each edge, up to
  1600 px/s at the edge and past it. `tick` steps the offset by the time since the last step,
  capped at 50 ms, and answers `None` when nothing moves; while it answers, the application asks for
  `Cx::wake_at(now + FRAME)`, so a drag held still away from the edges costs nothing.
- The lit target's fade runs on the window's `Animator` (`lit`, `draw_lit`, `draw_spot`), instant
  under reduced motion. No clock is read inside the module.

**Files from the system.** The host turns winit's events into `Event::FileHovered(PathBuf)`,
`FileHoverCancelled` and `FileDropped(PathBuf)`, one per file; before this they reached an
application only through `App::raw`. There is no position: winit 0.30 gives none, and on Windows
no pointer moves arrive during a system drag, so the whole window is the target. That suits
dropping attachments on a compose window, not dropping onto one part of a window. No cancel follows
a drop. `dnd::FileHover` keeps the hover set. `host::Event` is `#[non_exhaustive]`, so the new
variants break no application.

**Not here, on purpose:** dragging out to other applications (L8); drawing the image itself; what
a drop does to the data (move or copy, modifier keys); rows that move aside; targets that are not
rectangles.

**API added.** `dnd::{Drag, Step, Release, Image, THRESHOLD, IMAGE_OPACITY,
IMAGE_OPACITY_NO_TARGET, AutoScroll, FRAME, MAX_STEP, FileHover, lit, draw_lit, draw_spot,
begin_image, end_image}`, `dnd::place::{Place, Spot, LINE, in_rows, in_sections, in_grid}`;
`host::Event::{FileHovered, FileHoverCancelled, FileDropped}`; `examples/dnd.rs`.

**Run and not run.** Windows, Rust 1.99.1: 45 `dnd` tests and 2 host tests, all with no window
(the drag against a plain model on random input, `moves` against `Vec` remove and insert, the
drawing by pixels, nonsense inputs); the whole `mdshared-ui` library tests in release (1389); fmt;
clippy for the workspace, the full feature set and `host`, and for `host` on the Linux (stub
`pkg-config`) and macOS targets, compiled only; the `host` and `dnd` examples run for two seconds.
Written by a Claude worker, reviewed by the lead. Not run: a drag by a person, a real drop from
Explorer. Not seen by a person.
