# Cover a native child until it is ready

mdmail's WebView2 reader can show the wrong geometry for one or two composed frames when the
assistant panel opens or closes. In 44 trials per direction, opening showed the new width at
the old origin 8 times. Closing showed the old content extending past the new bottom 20 times.
Parking the reader blanked it for 35–42 ms. The host can now freeze the visible picture during
the move without hiding or parking the reader.

## Using it in mdmail

Enable `Config::native_children(true)` and register the reader as before with
`Cx::register_child_with_bounds`. Enable the cover on that id:

```rust
cx.set_child_cover(reader, Some(CoverUntilReady::default()))?;
```

`CoverUntilReady` is in `mdshared_ui::child_window`. Its default deadline is 50 ms.
`with_timeout(Duration)` configures it for future covers, and `None` or a zero duration
disables it. The application still places the reader with `Cx::place_child` in its draw
and keeps its existing `PresentOrder`.

In `App::presented`, read `cx.child_cover_target(reader)`. When it yields a new
`(ticket, bounds)`, keep the ticket with the request for a page frame at those device bounds.
Match mdmail's page message from `requestAnimationFrame` to that request and post it back
to the host with its existing application message proxy. In the message handler call
`cx.child_ready(reader, ticket)`. The ticket identifies the move, even if a later move
returns to the same bounds. The host ignores late tickets and duplicate messages. A missing
message leaves the host's own deadline in charge. The host restores the exposed area from
its bitmap in the same turn and schedules a redraw. The page can report CSS pixels, so use
the reader's scale when matching its viewport to the device bounds.

## How it draws

After the application draws and the host plans placements, the host captures the bounding
rectangle of the old and new placements clipped to the parent client area. Only a change
between two shown placements can start a cover. Capture happens before the reveal writes or
any bounds calls. The parent framebuffer in memory has already been drawn into for the new
frame and has no WebView2 pixels. The host uses the existing composed parent capture
(`PrintWindow` with `PW_CLIENTONLY | PW_RENDERFULLCONTENT`) for both the parent's previous
pixels and the reader's old pixels. The earlier WebView2 example compared this source
against the screen with identical results. The window-scoped source also avoids copying
unrelated desktop windows. [WebView2 example capture measurements](k3-webview2-layout-slot.md), [Microsoft PrintWindow documentation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-printwindow).

The host paints the image into a disabled, non-activating child HWND directly above the
reader and returns `HTTRANSPARENT` from its hit test. It temporarily supplies
`WS_CLIPSIBLINGS` if the reader lacks it, so a GDI redraw of the reader respects the cover above
it. It flushes GDI and waits for DWM before the existing reveal, bounds adapter and present
proceed. A second move captures the picture, keeps the previous cover's stored pixels where
the unions overlap, and restarts the deadline. This keeps the freeze even when
`PrintWindow` puts the reader's pixels over the cover's in its copy. Hidden and parked
placements, adapter failure, unregistering, and a parent resize,
DPI change or hide release the cover. When a child HWND disappears or hides independently of
the host, the next loop turn or cover deadline clears it. [Microsoft DwmFlush documentation](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmflush).

## Limits

The capture is synchronous and the compositor flush can cost a refresh interval on the host
thread. The existing 64 MiB limit applies to the full parent DIB. A failed capture, an
entirely black capture of the old slot, or failure to paint or flush the cover falls back to
the regular placement. A genuinely all-black reader falls back too. Windows can return
stale or partially missing pixels despite reporting capture success. The cover can include
other visible content inside the union. A new cover is skipped on the first frame after
a parent resize or DPI change, when the preceding present no longer matches the client.
The deadline wakes the event loop and can be serviced once the loop is free. Cover removal
and restoring the parent bitmap are separate Windows operations.

## Verification

Windows build 26300 with Rust 1.100.0. Formatting and the catalogue and unsafe scripts
passed. Release Clippy passed for the workspace, host only, the combined UI features, the
preview server, and `mdshared-app` without default features. The full release workspace
suite passed 4,905 tests with 126 ignored. The host suite passed 246 tests, the combined UI
suite passed 427 with five ignored, and the preview server passed 22. The two-second
`host,a11y` example completed. The headless cover tests use fake children and a manual clock.

The ignored Win32 test passed on the desktop. It replaces a cover, moves and repaints the
reader HWND, checks a displayed pixel where they overlap, and checks z-order, transparent hit
testing, unchanged focus and restoration of the original reader style. Run it with
`cargo test --release -p mdshared-ui --features host --lib a_cover_paints_its_pixels_above_the_reader_and_does_not_take_input -- --ignored`.

Seven negative controls ran on a standalone build of the same cover model and manual clock.
All seven tests passed on the original code. Each test failed on its own change below.

| Change to the model | Assertion that failed |
|---|---|
| Remove the opt-in check | A default child has no request |
| Use the old rectangle as the whole cover | The cover extends over both clipped placements |
| Ignore a matching readiness ticket | Readiness releases the cover and damages its rectangle |
| Ignore the elapsed time | The cover releases at 50 ms |
| Keep the earlier deadline on a repeat move | The new cover survives until its own deadline |
| Ignore native visibility | A dead or hidden child releases its cover immediately |
| Leave the active cover when disabling the option | Disabling releases the cover and returns its rectangle |

## Not verified

mdmail's 44-trial-per-direction compositor recording, a real WebView2 using this cover,
visual inspection by a person, and multiple monitors with different scales. Linux and macOS
were not run locally. A page's animation-frame message does not itself establish that
DWM has displayed that frame.
