# Native children in the layout (`mdshared-ui`, K3 / BT4)

`host::Config::native_children(true)` enables management on Windows. Winit already clips
the parent's software drawing around children by default. The application creates each child
hidden or offscreen and registers its raw Win32 handle with `Cx::register_child`. The child
must be a direct child on the host's thread; the application still owns it and unregisters it
before destroying or reparenting it. Unregistering does not hide the child or restore its old
bounds. Applications that do not opt in use the same host window and frame path as before.

In `App::draw`, give `Cx::place_child` a logical rectangle from the layout and say `Shown`,
`Hidden` or `Parked`. The host rounds both edges with the frame's scale and applies the last
submission per child after all the damage pieces are drawn, before presenting. A partly
outside child keeps its size and the parent clips it to its client area, not to a painter
clip or a scroll viewport. An empty, invalid or wholly outside `Shown` slot hides. `Parked`
moves a child outside the client area at the slot's size, keeping it shown for engines that stop rendering
when hidden. Use `Parked` instead of `Shown` if such a child's slot scrolls wholly out of
view. An omitted child keeps its last slot; a DPI change converts that slot again before
the next present, even if it is not submitted again. Invalidate the old and new slots when
they need repainting, and submit `Hidden` on leaving a page. A press in the parent returns
keyboard focus from a registered child or its descendants; parking and hiding do too.

For a toolkit overlay, lay out all field edit menus and popups before computing which
child slots they overlap. Compare their final rectangles, including any submenu that
flipped at a screen edge. An earlier test in mdmail missed a title-bar search field's
edit menu and WKWebView painted over it. On AppKit and GTK X11, a
[native context menu](k-native-menu.md) lets the child stay shown.

`Event::ChildFocus` tells the application which registered child has the keyboard.
The parent keeps its active look (`Cx::focused()` stays true), and a move into a child does
not send `Focus(false)`, `PressLost` or winit's empty modifier reset as toolkit events.
Leaving the whole window still clears modifiers, sends `Focus(false)` and cancels held presses,
even from a child. `App::raw` still gets all of winit's events; the host reconciles its own
events once native focus settles.

Before covering a live child, call `Cx::capture_child` once and draw the resulting RGBA image
in the slot below the scrim or transition. Capture reads the last applied placement, even
inside the draw that queues a hide. `Parent` (the default) prints the parent's composed
client and crops to the slot. Call it before the scrim is presented or it may be in the
capture. Use `Parent` for compositor-drawn children like WebView2: `Child` prints the child
client directly, and wry's container does not paint its web content. The call is synchronous
and Windows can return incomplete pixels. The application owns the fallback and when to
refresh the image. `PrintWindow` prints the whole client, so the 64 MiB cap applies to the
input bitmap, not only to the crop.

No new dependency: the `host` feature enables the existing `windows-sys` binding for
`PrintWindow`. For wry's `build_as_child`, register the container HWND returned by
`WebViewExtWindows::hwnd()` with `Cx::register_child_with_bounds`. An application adapter
implementing `SetBounds` calls wry's `set_bounds` with a physical position and size so both
the container and the WebView2 controller resize. Prefer a weak reference to the engine.
If the controller starts hidden, implement the optional `set_visible` method to update
the controller: native visibility alone does not turn it on. The adapter hears `false`
on a hide or a failed move; a parked child still counts as shown.
This does not forward browser input or make policy for showing mail. The raw Win32
registration methods return `Unsupported` on Linux and macOS. For macOS, use
[typed AppKit registration](k3-appkit-child-windows.md).

The self-closing Windows example `child_windows` moves one of two plain native controls,
captures both, parks one and hides the other under a scrim, and restores them. An adapter
checks the physical bounds and show/hide calls, then refuses a move and checks that the
previously visible child is hidden. Add
`-- --shot target/specimen/k3-child-windows.png` to save its scrim frame after creating
`target/specimen`. The Windows review run wrote `target/specimen/k3-child-windows-followup.png`
(820 × 360). Its live checks passed for placement, capture, parking, hiding, restoring and the
adapter's failed move. The host's headless tests
cover edge rounding against the painter, reapplying a slot on a scale change, focus transfer,
visibility, and applying placement once after all damage pieces and before present. The
`host::` tests also check the capture byte limit and pixel conversion.

In the initial Windows run (Rust 1.99.1), formatting, catalogue and all five release Clippy
checks passed, and the two-second `host,a11y` smoke example closed itself. Release tests passed
for combined UI features (181), `host` alone (64), capture (1), and the preview server (22).
The workspace release command did not pass with `host` disabled. The first run had
2,591 passes and one settings high-contrast motion failure, which passed in isolation from
the same test binary. The second had 2,588 passes and four different failures: two settings
motion pixel comparisons, a framed shadow pixel comparison, and the Windows PTY resize test.
The settings cases passed when run by name; the shadow and PTY failures reproduced. None of
those paths was changed here.

The Windows review follow-up passed formatting, the catalogue check, all five release Clippy
checks and both self-closing examples. Release tests passed for `host::` (70), combined UI
features (187), and the preview server (22). Both UI runs include the focus decisions,
damage-piece ordering, DPI reapplication and capture conversion. The workspace run had 2,591
passes, 46 ignored and one failure, the known `gfx::covered` framed-shadow comparison.

Not run: a live move across two monitors at different scales, interactive focus hand-back,
or a WebView2/parent-crop capture. Linux and macOS builds and the unsupported-registration
test branch are left to CI. Not seen by a person.
