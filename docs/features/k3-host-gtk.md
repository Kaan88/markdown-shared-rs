# GTK3 and the X11 host on one UI thread

Enable `mdshared-ui`'s `host-gtk` feature on Linux and call `host::run_gtk(config, app)` on the
main thread. The entry point selects winit's X11 backend and initializes GTK3 on X11 before
`App::start`. It also works with a Wayland desktop's XWayland display. A GTK callback can post a
message to the host through the `Proxy` from `Cx::proxy()`. The application owns its GTK and
WebKitGTK objects and callbacks. [X11 child registration](k3-x11-child-windows.md) gives
their native containers layout slots.
If `GDK_BACKEND` is set before startup, its list must include `x11` or `*`. `run_gtk` returns
an error before initializing GTK when the list excludes both.

Building this feature on Linux requires the GTK3 development libraries and `pkg-config`.
The `gtk` 0.18 dependency matches wry 0.57.2. The caller supplies wry and WebKitGTK if it needs a
web view. Plain `host` has no GTK or WebKitGTK dependency and `host::run` continues to use winit's
loop on each platform, including native Wayland.

The host pumps winit for startup, then runs the default GLib main context on the same
thread. A GLib source watches the event-loop file descriptor for X11 events, redraw requests
and proxy messages. A one-shot GLib timeout mirrors the host's next `WaitUntil` deadline. Each
source ends the wait so winit can be pumped with a zero timeout. The sources are removed before
the pump chooses the next deadline. After a pump delivers events or runs host work, the loop
pumps again before sleeping. Winit's X11 check flushes queued presents and sees events Xlib
already read off the socket. When children are registered, a second descriptor wakes
the host for native child events. An idle host waits on the descriptors and GLib can
still dispatch callbacks of its own. This allows a GTK completion that arrives after the host
has gone to sleep to be delivered. `Cx::exit` ends the winit pump and returns to the caller.

## Verification

The `linux-host-gtk` CI job uses X11 under Xvfb with `dbus-run-session`. It runs the deadline
rounding and backend-list unit tests and the `host_gtk_smoke` example. The example waits through
a 650 ms quiet period with no host timer, then sends a proxy message from a GLib callback. It
checks callback and message latency and samples UI thread context switches and CPU time. The
message changes the window's colour. The example reads the pixel from a second X11 connection
before sending any more messages or setting the host timer. The timer must fire on time and
return through `Cx::exit`. A separate run checks the error for `GDK_BACKEND=wayland`.

```sh
cargo build --release -p mdshared-ui --features host-gtk --example host_gtk_smoke
timeout 15s dbus-run-session -- xvfb-run -a target/release/examples/host_gtk_smoke
```

On Windows, Rust 1.99.1 passed all ten checks in `AGENTS.md`, the catalogue and unsafe
allow-list scripts, and the two-second host smoke run. The workspace ran 5,220 tests,
the combined UI features ran 532, `host` alone ran 348, and the preview server ran 22.

From Windows, Rust 1.99.1 passed release `cargo check` and Clippy with warnings denied for
`x86_64-unknown-linux-gnu`, including all UI targets with `host-gtk`. A `pkg-config` stub
allowed type-checking without linking the Linux system libraries. The Linux dependency tree
for plain `host` contained neither GTK3 nor GLib.

The [X11 child job](k3-x11-child-windows.md) exercises real WebKitGTK pages. A desktop
XWayland run and visual review remain pending.
