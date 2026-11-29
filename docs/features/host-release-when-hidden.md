# Giving back buffers and caches while a window is minimized or hidden (`host`)

A window left on the taskbar or in the tray kept everything it was last drawn with: the frame's
bitmap, the window's buffer of the same size, and the laid-out labels, icon masks and glyphs in
its `Gfx`. Nothing is drawn then, so none of it is used until the window is seen again.

**Opt-in.** `host::Config::release_when_hidden(true)`, off by default. Without it nothing changes.

**When.** Once each time the window goes out of sight because it was minimized or the application
hid it (`Cx::hide_window`), decided after the call or the event that did so (`frame::Release`).
A window that is only covered (winit's `Occluded`) keeps everything: another window moving over
it and away would have it build again every time. Where a minimized window is told of by
`Occluded` alone, winit's `is_minimized` is asked at that moment.

**What.** The bitmap becomes one pixel, `softbuffer`'s surface is resized to one pixel, and the
`Gfx` empties its caches with the new `Gfx::release_caches` (labels, icons, parley's scratch
buffers and, through the new `TextEngine::clear_cache`, the glyphs). The fonts stay: the system's
are not enumerated or read again. The whole window is marked for redraw, so the next frame, which
comes only when the window is seen again, is complete whatever was due before.

**By system.** Read from softbuffer 0.4.8's source, not run except on Windows:

- Windows: the resize frees the old DIB section.
- macOS: the resize records the size; softbuffer allocates a buffer per frame there, and the layer
  keeps the last image until the next present.
- X11: the shared memory segment only grows, so it stays; the bitmap and the caches are what
  goes, and only if winit says the window was minimized.
- Wayland: winit does not say that a window is minimized and `hide_window` does nothing, so
  nothing is released.

**Not released.** What the application holds itself, such as a second `Gfx` for measuring.

## What was verified

Measured on Sözlük on Windows 11 at 100% scale before this was written, with a local patch that
did the same (bitmap, surface, `Gfx`), three runs, private bytes, after use in a 1120 x 740
window: 59.4 MB, 45.7 MB minimized, 46.0 MB hidden to the tray, 52.3 MB restored. Drawing and
presenting the first frame after a restore took 6 to 9 ms instead of about 3. The numbers for the
code as committed are in Sözlük, with the change that opts in.

The headless tests cover when to release, that a released window asks for the whole of a new
bitmap, and that a `Gfx` with emptied caches draws the same pixels. The window's own part
(`release_unseen` in `host/run.rs`) has no test. Linux and macOS were not run.
