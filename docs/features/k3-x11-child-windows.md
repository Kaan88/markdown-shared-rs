# X11 children in a host layout slot

mdmail can embed a WebKitGTK reader using `mdshared-ui` with `host-gtk` and
`Config::native_children(true)`. Use `host::run_gtk` and check
`cx.child_window_capabilities().embedding` in `App::start` before building the reader.
The backend needs an Xlib or Xcb host and GTK3 with GDK on X11. It checks that the winit
and GDK connections refer to the same X server.

| Linux backend | Embedding | Application route |
| --- | --- | --- |
| X11 | Supported | Use `host::run_gtk` |
| XWayland | Supported through X11 | mdmail starts in XWayland on a Wayland desktop |
| Native Wayland | `Error::Unsupported` | Use `host::run` and show the application's fallback |

wry 0.57.2 creates a private X window for WebKitGTK. Create an outer, hidden direct child
using `Cx::create_x11_child_container` or supply an equivalent app-owned window. Give
wry the outer container's Xlib handle through `build_as_child(&container)` and register
the outer handle with `Cx::register_x11_child`. Keep the webview and container in the
application. Unregister before destroying or reparenting the container, and drop wry
before dropping the container.

Draw the slot with `Cx::place_child` in logical pixels. Both edges snap separately to
device pixels. The host configures the outer X window to those bounds and calls the
optional `SetBounds` adapter with the physical width and height at container-local
(0, 0). wry's GTK allocation uses integer GTK pixels, so divide the physical dimensions
by the widget's GTK scale and round each dimension up. The outer X window clips the
surplus and gives an exact edge even when a slot is an odd number of device pixels wide.
A slot that cannot be represented by X11's signed 16-bit positions and unsigned 16-bit
dimensions is hidden without truncation. A later valid slot can show it again.

`Hidden` unmaps the outer window in place. `Parked` keeps it mapped with its far edges
at the parent's top-left corner. Use either when an overlay intersects the slot and
paint a placeholder under the overlay. An XID seen destroyed or reparented becomes
stale, even if an app moves it back. The host reports embedding and parking, and uses
move-then-present. Reveal, move covers and synchronous capture are unavailable.

Lay out field edit menus and other painted popups before testing which child slots they
overlap. A [native GTK context menu](k-native-menu.md) can open above a shown child.

X11 sends focus changes for a child subtree. The GTK host listens on an X connection
with checked requests and resolves the actual keyboard focus through the X window tree.
On a browser press, the application can call `X11ChildContainer::focus_gtk_window`
with the private GTK toplevel's GDK window and the button event's timestamp. This
focuses the embedded window directly while the host owns focus, including with
window managers that only activate desktop toplevels.
Moves between the host and a registered subtree produce `Event::ChildFocus`. A parent
press, hide, park, unregister, or container drop returns focus to winit when the child
subtree owns it. GTK focus changes wake the host even when a checked X request has
already read the notification off the socket.
The host filters keyboard and IME toolkit events while the child owns focus and still
delivers the underlying winit events through `App::raw`. When the parent owns X focus
but X delivers a key to GTK under the pointer, a GDK filter forwards that key to winit
and keeps it out of the page. X11 pointer motion over the parent uses winit's normal route.

## Verification

With GTK3, WebKitGTK 4.1, an X11 window manager and a session bus, run:

```sh
cargo run --locked --release --manifest-path crates/mdshared-ui/examples/webview_child_x11/Cargo.toml
```

The example keeps wry in its own Cargo workspace. It waits for two real pages to report
their viewports, checks the outer and inner X geometries, changes both slots, checks
CSS reflow and reads the page colour at the last pixel of each slot using X11 GetImage
on a separate connection. It checks registration, destroyed and reparented XIDs,
browser input, parent motion with the browser focused, parent click and key delivery,
hide, park, restore and recovery after an out-of-range placement. It types with the pointer
over a child while the parent owns focus, checks a child-to-child focus notification
without host timer polling, and verifies that keys reach the parent after a focused child
is unregistered or its container is destroyed. A timeout exits with a failure.
The `linux-child-x11` job runs the example at scales 1 and 2 under Xvfb and
Openbox, and runs its `--wayland` fallback case with Weston and `DISPLAY` unset.
It also runs winit and GDK on separate Xvfb servers and checks that embedding is refused.

Linux `cargo check` and Clippy passed from Windows with a pkg-config stub. Linux CI
passed both Xvfb scales, the separate X servers case and the headless Weston case.
[Native Linux results](https://github.com/Kaan88/markdown-shared-rs/actions/runs/47657361802/job/146106866191)

XWayland on a desktop, mixed-DPI monitors, and the mdmail integration have not been
exercised. The example has not been seen by a person.
