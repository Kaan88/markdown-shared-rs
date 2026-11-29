# A WebView2 in a layout slot (`host` child windows, K3 follow-up, 2026-11-29, example `webview_child`)

K3's child windows had only been run with plain Win32 controls. Barbican will show HTML mail in a
WebView2, so the Windows example `webview_child` (feature `host`) builds one with wry 0.57's
`WebViewBuilder::build_as_child`, created hidden (`with_visible(false)`, `with_focused(false)`)
at an offscreen position. It registers `WebViewExtWindows::hwnd()`, wry's `WRY_WEBVIEW`
container, with `Cx::register_child_with_bounds`. The adapter's `set_device_bounds` calls wry's
`set_bounds` with a `PhysicalPosition` and a `PhysicalSize`, which moves both the container and
the controller; its `set_visible` calls wry's `set_visible`, which is also what turns the hidden
controller on at the first show. wry, webview2-com and windows are Windows dev-dependencies of
`mdshared-ui` for this example only (wry with `default-features = false`, since its defaults are
Linux's WebKitGTK); applications that pin the crates do not get them.

What was run, on Windows 11 at scale 1, three runs, every check passing:

- **Placement.** A flexible slot moved from (24, 96) 636×460 to (280, 144) 596×412. The
  container's window rectangle and the controller's `Bounds` matched the slot to the device
  pixel each time, the page re-wrapped to the new width, and an unchanged slot was not resent.
- **Capture.** `CaptureSource::Parent` and `CaptureSource::Child` both returned the page's real
  pixels, identical to a screen grab of the slot (mean difference 0), including a heading colour
  changed by script before the capture, so the image was not stale. The host's
  `PW_CLIENTONLY | PW_RENDERFULLCONTENT` is what makes this work: without `PW_RENDERFULLCONTENT`,
  `PrintWindow` gives black for the container and every window under it. `CaptureSource::Child`'s
  doc comment, which said the container can return black, now says so. WebView2's own
  `ICoreWebView2::CapturePreview` (an asynchronous PNG, through webview2-com) returned the same
  picture in about 400 ms; it is the fallback for a window that is covered or minimised, which
  was not tested. A capture taken right after a DOM change shows the previous frame, because
  WebView2 renders asynchronously.
- **Scrim.** The `Parent` capture drawn in the slot under `overlay::draw_backdrop` looked the same
  as the screen. `Hidden` hid the container and told the adapter `false`; showing it again told
  the adapter `true`, and the page repainted.
- **Focus.** wry's `focus()` puts the keyboard on the browser process's `Chrome_WidgetWin_1`.
  Child windows from another process share the host thread's input queue, so the host's
  `GetFocus`/`IsChild` test sees it and sends `Event::ChildFocus(Some(id))` while `cx.focused()`
  stays true. A press posted to the parent outside the slot gave the focus back to the parent,
  sent `ChildFocus(None)`, and the page received `blur`. Keys pressed while the page has focus go
  to the browser process: the host sees none of them (an application forwards its shortcuts
  with WebView2's `AcceleratorKeyPressed`).

`--shot PATH` saves the scrim frame at PATH and, beside it, screen grabs of each phase and every
capture. Written by a Claude worker; the lead looked at the shots.

**Not run:** a real click, Tab or typing by a person; Tab leaving the page; shortcuts while the
page has focus; other scales and two monitors; a covered or minimised window. Linux and macOS:
the example is a stub there, checked by clippy for Linux only (compiled, not run).
