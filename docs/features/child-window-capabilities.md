# Native child window capabilities

With the `host` feature, `Cx::child_window_capabilities()` reports the operations the host
window's backend supports. The host reads the actual window handle before `App::start`, so an
application can query it before creating or registering a child. Registration still requires
`Config::native_children(true)`. Individual operations can fail on a window with backend support.

| Flag | Operation |
| --- | --- |
| `embedding` | Register and place a native child in a layout slot. |
| `parking` | Keep a child visible to its engine while outside the parent's client area. |
| `synchronous_capture` | Capture a shown child during the call for a scrim or transition. |
| `reveal` | Write frame pixels directly to the parent before a native move. |
| `move_cover` | Hold a still image over a moving child until it draws at the new size. |

Win32 reports all five flags. The [AppKit backend](k3-appkit-child-windows.md) reports
embedding and parking. X11 (including XWayland), native Wayland and unavailable handles
report false for every flag. The [GTK host loop](k3-host-gtk.md) runs on X11. Native child
registration for X11 is a separate follow-up.
Native Wayland embedding stays unsupported. Linux applications
that need embedding in a Wayland session will start with the X11 backend under XWayland.

The Windows backend owns the existing native operations. The host collects placements in
registration order and plans its reveal from the window's capabilities. A backend without
`reveal` uses move-then-present for every child, leaves out reveal rectangles and strips, and
reports `Presented::reveal_ok` as `None`.

## Verification

On Windows, Rust 1.99.1 passed the ten format, Clippy and test checks in `AGENTS.md`, the direct
backend tests, the two-second host smoke run, and the `text_sheet` and `webview_child` example
tests. The catalogue and unsafe allow-list scripts passed. The headless tests exercise Win32
capability values, unsupported handles, duplicate registration, stale and foreign IDs, movement
without a reveal, failed moves and retries, and unchanged placements.

The host and its test code passed `cargo check` for `x86_64-unknown-linux-gnu` with the repository's
cross-compilation `pkg-config` stub and for `aarch64-apple-darwin` with Rust 1.100.0. Both were
type-checked on Windows. Native Linux and macOS runtime testing and visual review remain open.
