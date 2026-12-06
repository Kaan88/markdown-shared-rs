# Native context menus above a hosted child

`mdshared-ui`'s `Cx::show_native_context_menu(anchor, &nodes)` takes the same logical
`gfx::Rect` and `submenu::Node<T>` tree as a toolkit cascade. A point at the pointer
is a rectangle with zero width and height. Call it from an event, timer or message
in a visible host window. A child web view can remain shown throughout.

```rust
match cx.show_native_context_menu(anchor, &nodes) {
    Ok(Some(id)) => self.run_command(id),
    Ok(None) => {}
    Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {
        self.menu = Some(Cascade::new(nodes, anchor));
    }
    Err(e) => self.report_error(e),
}
```

Each leaf returns its own application id. A branch opens its children. Both backends
honour separator-before, disabled rows and ancestors, and checked state. The item's
shortcut hint appears beside its label as text. Icons are omitted. An empty menu
returns `Ok(None)` on a supported backend, as does dismissal.

On macOS an `NSMenu` tracks in AppKit's nested event loop. Its action stores a leaf
index in a target owned by that invocation. When the application callback returns,
the host sends `Event::PressLost` once for each held press. AppKit can consume the
mouse-up while it tracks the menu. A widget can cancel its pressed state immediately.
On Linux, `host::run_gtk` anchors a GTK3
menu to the host's X window after checking that GDK uses the same server. A nested
GLib loop handles GTK input until the root menu hides. A failed grab returns
`Unsupported`. On X11, open a pointer menu from the button release. During the
press, winit's implicit grab prevents GTK from acquiring the pointer. The host
checks X input focus even in a window without children, so the GTK keyboard grab
can end without sending a blur to a control opened by the selected command.
Neither backend pumps winit from inside the current host callback.
Pending damage, messages and due host timers are processed once the callback returns.
`cx.now()` still gives the time of that callback after the menu closes.
Normal parent presses continue to return keyboard focus from a child.

Windows, the ordinary Linux host, native Wayland and other unavailable backends
return `io::ErrorKind::Unsupported`. No child registration is required on the two
supported hosts. For a painted fallback, lay out its popup before deciding which
children to park.

## Verification

The mapping tests cover nested ids, disabled ancestors, check marks, shortcut text,
separators, dismissal, empty input and invalid anchors. The Apple Silicon CI smoke
opens a menu over a focused WKWebView, cancels it during native tracking, then
reopens it and triggers a submenu leaf. It checks the returned id, pending host
timer, redraw and focus hand-back. It also opens a menu from a right press and
checks that the widget receives `PressLost` before its next timer. With Quartz
event-posting permission a separate popup checks selection by clicking the displayed
row over the child.
The Xvfb GTK smoke activates a native item in a childless window and checks its
returned id, the next presented frame and a host timer. It checks that selection
keeps keyboard focus, then moves X input focus away and checks for a genuine blur.
The WebKitGTK child probe dismisses the popup with XTEST Escape while the pointer
is over a shown child, then types into the parent. Its Weston and mismatched-display
runs check the fallback error.

From Windows, release Clippy with warnings denied type-checked all UI targets with
`host` for Apple Silicon and `host-gtk` for Linux x86-64, and the separate WebKitGTK
example. These used Rust 1.100.0, the Objective-C helper's `DOCS_RS` path and a
pkg-config stub on the Linux route. Native linking and desktop execution are CI-only.
On Windows with Rust 1.99.1, formatting, all release Clippy configurations, the
combined features (534 tests), host alone (350), preview server (22), the DirectWrite
and webview example tests, and the two-second host run passed. Both host builds ran
the mapping tests. The catalogue and unsafe-list scripts passed. The full Windows
workspace passed with Rust 1.100.0 and on the review rerun with Rust 1.99.1,
including the clipboard round-trip tests. The native menus have not been seen by
a person.
