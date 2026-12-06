# AppKit children in a host layout slot (K3 follow-up)

mdmail can use a WKWebView in a toolkit window on macOS. Enable the `host` feature and
`Config::native_children(true)`. Check `cx.child_window_capabilities().embedding` before
calling wry's `build_as_child(cx.window())`. Create the web view hidden and unfocused,
then register it on the main thread.

```rust,ignore
use wry::{WebViewBuilder, WebViewExtMacOS};

let web = WebViewBuilder::new()
    .with_visible(false)
    .with_focused(false)
    .with_html(html)
    .build_as_child(cx.window())?;
let child = cx.register_appkit_child(&web.webview())?;
// Keep `web` and `child` in the application. In draw, submit the reader's slot.
cx.place_child(child, reader_slot, mdshared_ui::child_window::Visibility::Shown)?;
```

`Cx::register_appkit_child(&NSView)` borrows the view and checks its direct superview against
winit's view. The host holds a weak reference and checks the attachment again before use.
When the host finds that the view was detached or destroyed, the old id becomes stale.
The host manages the view's frame and suspends AppKit autoresizing. Unregister while the
view is attached to restore its autoresizing mask before reparenting it.

Both logical edges snap to backing pixels before the host converts them to AppKit points.
The conversion uses the parent's bounds and coordinate direction. At scale 2, an odd backing
coordinate lands on a half point. A partly outside slot keeps its size and the parent clips it
at the client bounds. The host enables clipping explicitly because the default depends on the
app's macOS SDK. [AppKit release notes](https://developer.apple.com/documentation/macos-release-notes/appkit-release-notes-for-macos-14)

`Hidden` hides the view in place.
`Parked` moves the view's far edges to the top-left of the client, preserving its size and
native visibility. Hide or park children that intersect a menu, scrim or modal, and paint a
placeholder in each affected slot beneath the overlay. Lay out every painted popup first,
including field edit menus, then test its final bounds against the child slots. In mdmail,
checking earlier let WKWebView paint over the title-bar search field's edit menu.
For a [native context menu](k-native-menu.md), leave the web view shown.

The key window's first responder can be the child or a WebKit descendant. The host reports
these transfers as `Event::ChildFocus`, keeping the host active. Pressing the parent, hiding
the child or parking it gives focus back to winit's view. A main-run-loop observer wakes the
host when the responder changes, including changes made in a WebKit callback.

While a child is registered, a tracking area on winit's view keeps pointer moves reaching
app chrome even when WebKit is first responder. The host removes the area with the last
child. AppKit can report a move twice when the tracking area and the ordinary window
route both deliver it. Keyboard input and input-method events forwarded up WebKit's
responder chain are filtered from toolkit events while a child owns focus. `App::raw`
continues to receive the original winit events.

AppKit reports embedding and parking. It uses move-then-present and
`Presented::reveal_ok` is `None`. Synchronous capture and move covers are unavailable.
The Core Foundation observer uses the bindings already in the lockfile. wry is a macOS
dev-dependency for the example.

## Verification

In a macOS desktop session, run:

```sh
cargo run --release -p mdshared-ui --features host --example webview_child_appkit
```

The example checks the native backing-pixel edges of two WKWebView slots against the
painter. It records softbuffer's layer before creating the children, then checks window
pixels in both slots after the pages are ready. At the first present, neither WKWebView's
layer had joined the host's Core Animation tree. Once the pages were ready, the runner showed
softbuffer at sibling index 0 and the two WKWebViews at indices 1 and 2, all with z position 0.
The window capture sampled the teal page through the display's color profile. When a window
capture is unavailable, the probe checks the sibling branches in the Core Animation tree.
A failed probe prints each layer's class, sibling index, z position and superlayer.
[Native diagnostic run](https://github.com/Kaan88/markdown-shared-rs/actions/runs/47638940891/job/146048718718)

The geometry probe converts the parent
bounds and the child frame through window coordinates to measure both from the same top
edge. The previous probe read a bottom-up backing rectangle as top-down. In the 380-pixel
CI client, the reported Y edges of 68 and 305 correspond to the expected 75 and 312.
AppKit converts view rectangles to window coordinates when the target view is omitted.
[AppKit coordinate conversion](https://developer.apple.com/documentation/appkit/nsview/convert%28_%3Ato%3A%29-3cqqt)

The example waits for the pages,
narrows a slot until its DOM reflows, then checks a pointer move over the parent with
WebKit focused. It posts a Quartz mouse move when the session allows event posting.
Otherwise it checks the registered tracking area and calls its owner's AppKit mouse-move
handler in the same process. It simulates a forwarded key and composition and checks
that both reach winit and are filtered from toolkit events. A Quartz right press exercises
the host's focus hand-back and the example checks that the host receives a key again afterward.
It also checks focus hand-back on hide and park. The parked frame ends at its parent's
top-left clipping boundary, and the page can still answer a script. The example checks
that both views restore and that a detached view leaves a stale id.
It checks that the tracking area persists for one child and is removed with the last one.
It catches check failures inside the host callbacks so the panic message reaches the output
and the event loop can exit with a failing status. A dedicated Apple Silicon CI job runs
the example in the runner's AppKit session.

All ten checks in `AGENTS.md` passed on Windows with Rust 1.99.1. The workspace ran
5,220 tests, the combined UI features ran 532, `host` alone ran 348, and the preview
server ran 22. The catalogue and unsafe allow-list scripts passed, as did the
two-second host smoke run and the `text_sheet` and `webview_child` example tests.

From Windows, Rust 1.100.0 passed release `cargo check` and Clippy with warnings denied for
`aarch64-apple-darwin`, with all UI targets under `host` and under the combined CI features.
These checks included the AppKit tests and the WKWebView example. They used the Objective-C
exception helper's `DOCS_RS=1` path for Rust type-checking without native linking. The native
diagnostic run above verified composition in both slots. Visual review is pending.
