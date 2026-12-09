# The Linux shadow and rounded corners in the window host (W1b, part)

Asked for by the Claude Switch work: Switch runs in `host::run`, and on KDE Wayland its window
had square corners and no shadow. `shadow` had every route, but only an application that owns
its window (mdview) could wire it; a host application gets no `Window` before it is made, no
buffer and no present.

## What was added

- Feature `host-shadow` (implies `host`). Off, the host is unchanged on every system.
- `host/margin.rs` (private): the host's route policy (`host_mode`: `MD_SHADOW`, KWin only with
  native children), `Inset` (content and surface sizes, the pointer moved back by the margin,
  rectangles moved out, the input rule), `copy_inset` (the content copied to the margin's offset,
  alpha forced to 0xFF on an ARGB surface) and `HostShadow` (the `Shadow` of the window, or nothing
  without the feature or off Linux).
- In the loop (`host/run.rs`): `prepare_corners` before `create_window`, `attach_corners` and
  `set_min_content_size` after, `set_premultiplied_alpha` on the surface with `client-margin`,
  `update` on `Resized`, `ScaleFactorChanged` and `Focused` with a whole redraw when it says so;
  the bitmap, damage, `Event::Resize`, `Cx::size`, the resize band and the accessibility bounds
  measured in content px; the pointer through `Inset::pointer`; presses and wheel turns on the
  margin outside the resize band ignored unless a button is held, and moving onto it a
  `PointerLeave`.
- In the present (`host/frame.rs`): with a margin or alpha, a surface-sized buffer, the content at
  `(m, m)`, `paint_frame` with the buffer's age (whole-surface damage when it painted, or when the
  buffer was not the last frame's) and `paint_corners` with the rectangles copied. Without either
  the present is the old copy, unchanged.
- `host/ime.rs`: the caret area sent moved out by the margin, and sent again when it changes.
- `MDSHARED_SHADOW_LOG=1` prints the route the host took.

## What an application turns on

- KDE shadow, square: `features = ["host-shadow"]`.
- The margin and rounded corners (KDE, GNOME, sway): `features = ["host-shadow",
  "client-margin"]` and, in its workspace root, `[patch.crates-io]` winit =
  `Kaan88/winit` rev `89ace86e65387b44cec55730e5691e894b451722`, softbuffer = `Kaan88/softbuffer`
  rev `dd18fec9d08e2f466c42d4c2cece62aa0ee1eba9` (docs/LINUX.md). Without the patches that build
  does not compile.

## Verified

- Tests (`host::margin::tests`, `host::ime::tests`): the route table for the host's config
  (default round corners: KWin without the feature, the margin with it; native children never get
  a margin; `MD_SHADOW=none`), content and surface sizes, pointer mapping, input rule, the copy
  (offset, alpha, the margin untouched, the no-margin copy pixel for pixel the old `copy_rect`),
  nonsense inputs, the IME offset.
- clippy `-D warnings` for `host`, `host-shadow`, `host,a11y`, `host-shadow,a11y,host-gtk` on
  Linux; and `host-shadow,client-margin,a11y` against the patched forks (a `--config` patch; the
  committed `Cargo.lock` is unchanged).
- Run headless on Linux (CachyOS), `examples/host --cycle --seconds 3` in `kwin_wayland --virtual`
  on its own session bus: route `kwin` with stock crates, route `client` with the patches; content
  720x420, maximize to 1280x800 (no margin), restore; no failed present.

Not done: seen by a person; a screenshot of the margin; the real desktop, GNOME, sway, X11,
fractional scales. Windows and macOS were not compiled here. The shadow itself is behind
`cfg(all(target_os = "linux", feature = "host-shadow"))`, but some changed code is shared by
every build and is neutral only because the margin is then 0: the `CursorMoved` mapping and
the margin guards, the restructured `present`, `InputMethod::changes_at`, and the content size
in `read_window` and `frame`. CI's Windows and macOS jobs are the first build of those there.

A Fable review of the branch (2026-12-08) found no severe defect. Fixed after it: the shadow's
focus look now follows every change of focus (the first frame and a refused activation too),
the route log is only in builds with the feature, a press ignored on the margin has its release
ignored, a second `PointerLeave` is not sent, a window made transparent with no shadow attached
is still written opaque, and these docs. `App::raw` and `Cx::window` stay in surface
coordinates, as documented; no accessor for the margin was added.
