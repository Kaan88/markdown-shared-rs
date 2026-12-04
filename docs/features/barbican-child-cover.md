# Cover a native child until it is ready

mdmail's WebView2 reader can show the wrong geometry for one or two composed frames when the
assistant panel opens or closes. In 44 trials per direction, opening showed the new width at
the old origin 8 times. Closing showed the old content extending past the new bottom 20 times.
Parking the reader blanked it for 35–42 ms. The host can now freeze the visible picture during
the move without hiding or parking the reader.

In mdmail's later measurements, the cover reduced CLOSE glitches from 21/44 to 0/44.
OPEN glitches rose from 5/44 to 43/44 because the cover holds the old scene at its old
origin. mdmail enables it for CLOSE only.

## Using it in mdmail

Enable `Config::native_children(true)` and register the reader as before with
`Cx::register_child_with_bounds`. Enable the cover on that id:

```rust
cx.set_child_cover(reader, Some(CoverUntilReady::default()))?;
```

`CoverUntilReady` is in `mdshared_ui::child_window`. Its default deadline is 50 ms.
`with_timeout(Duration)` configures it for future moves up to a maximum of one second.
Pass `None` or a zero duration to disable the cover. The application still places the
reader with `Cx::place_child` in its draw and keeps its existing `PresentOrder`.

For the last placement of a drag or animation, call
`cx.place_child_final(reader, slot, Visibility::Shown)?` in place of the ordinary
`place_child` call. If releasing a drag leaves the geometry unchanged, request a redraw
and submit the already applied slot through `place_child_final`. The final mark applies to
that submission only. If several placements are submitted for the same child in one draw,
the last submission wins. The method uses the ordinary placement path when the cover is off.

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
between two shown placements or a final submission of the same shown slot can start a
cover. Capture happens before the reveal writes or any bounds calls. The parent framebuffer
in memory has already been drawn into for the new
frame and has no WebView2 pixels. The host prints the parent for the surrounding pixels
and prints the reader separately for its old slot. Both calls use `PrintWindow` with
`PW_CLIENTONLY | PW_RENDERFULLCONTENT`. A parent surface can retain an earlier cover's
pixels underneath a native child. The host overwrites that part of the parent capture using
the reader print and requires at least one percent of the old slot's pixels to be nonblack,
rounded up to a whole pixel, before it shows a fresh cover.
The capture stays within the host and reader windows. [WebView2 example capture measurements](k3-webview2-layout-slot.md), [Microsoft PrintWindow documentation](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-printwindow).

The host paints the image into a non-activating child HWND directly above the reader.
`HTTRANSPARENT` passes hit testing to the sibling reader and `MA_NOACTIVATE` prevents
activation. The host temporarily supplies `WS_CLIPSIBLINGS` if the reader lacks it, so a
GDI redraw respects the cover above it. The host owns the bit it adds while covered.
Restoring the original style also clears an app's concurrent setting of the same bit.

The host flushes GDI and waits for DWM before the existing reveal, bounds adapter and
present proceed. A move whose union fits within the cover already on screen reuses its HWND
and picture and issues a new ticket and deadline. If the union extends past the existing
cover, the host captures the additional area and preserves the stored pixels in the overlap.
The timeout starts after capture, painting and the compositor flush. A burst can remain
covered for up to three times its initial timeout. Readiness or expiry releases the cover,
and the burst still blocks a fresh capture until the reader goes one initial timeout
without another move. This prevents per-frame captures during animation or a splitter drag
even when the reader responds before the next move.

An ordinary move in the same turn as expiry proceeds uncovered. An unmarked final move can
also proceed uncovered if it ends before the quiet interval has elapsed. A final submission
gets one fresh attempt during the quiet interval or on the expiry turn, even if the previous
cover still fits. On success it resets the burst and gets the full configured timeout or a
matching acknowledgement, whichever comes first. A failed final attempt starts the same
failure cooldown as an ordinary attempt.

Hidden and parked placements, adapter failure, unregistering, and a parent resize, DPI change,
occlusion or hide release the cover. When a child HWND disappears or hides independently of
the host, the next loop turn or cover deadline clears it. [Microsoft hit-test documentation](https://learn.microsoft.com/en-us/windows/win32/inputdev/wm-nchittest), [Microsoft DwmFlush documentation](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmflush).

## Limits

The capture is synchronous and the compositor flush can cost a refresh interval on the host
thread. The existing 64 MiB limit applies to each full print DIB. A failed capture, an
insufficiently populated capture of the old slot, or failure to paint or flush the cover
falls back to the regular placement. Such a failure starts a cooldown. Each subsequent
ordinary move places the reader without capturing and restarts the quiet interval, which
is the configured timeout when the attempt failed. A reader with a nearly all-black picture
can also fall back. Windows can return stale or partially missing pixels despite reporting
capture success. The cover can include
other visible content inside the union. GDI paints the cover opaquely, so any keyed-out
frosted chrome inside it takes on the flat captured colours until release. A new cover is
skipped on the first frame after a parent resize or DPI change, when the preceding present no
longer matches the client.
The deadline wakes the event loop and can be serviced once the loop is free. Cover removal
and restoring the parent bitmap are separate Windows operations.

## Verification

On Windows build 26300 with Rust 1.100.0, formatting, the catalogue and unsafe scripts,
and release Clippy all passed. Clippy covered the workspace, the separate UI feature sets
(`recycle`, `media-session`, `notify`, `a11y`, `host`, and `host,a11y`), the combined and all
UI features, the preview server, and `mdshared-app` without default features. The release
workspace suite passed 4,929 tests with 126 ignored. The separate feature suites passed,
including 268 tests for host only and 269 for host with accessibility. The combined UI
suite passed 449 with five ignored and the preview server suite passed 22. The two-second
`host,a11y` example closed on its timer. The headless cover tests use fake windows that
record their destruction and a manual clock.

The ignored Win32 test passed on the desktop. It replaces a cover, moves and repaints the
reader HWND, checks a displayed pixel where they overlap, and checks z-order, unchanged
focus, and restoration of the original reader style. `WindowFromPoint` at the overlap
returned the reader's HWND during the test. Run it with
`cargo test --release -p mdshared-ui --features host --lib a_cover_paints_its_pixels_above_the_reader_and_does_not_take_input -- --ignored`.

The real WebView2 example passed with
`cargo run --release -p mdshared-ui --features host --example webview_child -- --cover-check`.
The desktop readback matched the previous frame at a pixel the reader had vacated and
at a pixel above its new bounds. The cover expired through the idle host's 250 ms deadline
without a readiness message. A separate readback after expiry verified the exposed parent
and the moved reader. A headless regression also supplied an older, nonblack parent pixel
under a blank reader print and confirmed that the host rejected the capture.

A standalone build of the same host placement and cover code with native calls replaced
by test drivers passed all 25 baseline tests. Sixteen single changes produced the expected
assertion failures across all 15 new headless tests. Some tests caught more than one change.

| Code removed or changed | What the tests caught |
|---|---|
| Unregister damage, resize, occlusion, application hide or DPI cancellation | Each lifecycle path drops the cover and returns the exposed area |
| Expiry from loop maintenance or the cover deadline from wake selection | An otherwise idle loop wakes and drops the cover |
| Cleanup on failed apply or failed flush | Each failure drops the affected native cover and damages its area |
| Matching a capture to its child, or retiring a cover when capture or show fails or the child hides | A surviving capture stays with its own child and the old cover is released |
| Reusing a contained cover, or retaining the burst limit on reuse or growth | Contained moves issue tickets without capture or flush, and the reader is exposed after the burst limit |
| Overwriting stale parent pixels with the reader print | A blank reader cannot leave a nonblack earlier picture in its place |
| Clamping the timeout | An extreme duration still enables a one-second cover |

The burst follow-up added seven headless regressions. Six changes to the same standalone
build produced all seven expected failures. These tests cover a 200 ms sequence with an
early acknowledgement, retaining the quiet interval after expiry, the post-flush deadline,
the nonblack pixel threshold, the uncovered expiry turn, the parent-present gate, and
queuing released-cover damage. The gate and damage tests call the helpers used by the
live host. The desktop WebView2 probe exercises the host with an actual window and surface.

The failed-capture cooldown and final-placement follow-up added six headless regressions.
They cover capture, show and flush failures separately, capture after a quiet interval,
final placement after acknowledgement and at the burst limit, resubmission of an already
applied slot without another bounds call, acknowledgement and timeout, and equal plans for
children with the cover off. A standalone run with fake native calls passed 38 tests. Ten single
changes to the code produced the expected assertion failures in all six new tests.
The follow-up passed formatting, the catalogue and unsafe scripts, release Clippy for the
workspace and the required feature sets, 290 host tests, 291 host tests with accessibility,
471 combined UI tests and 22 preview-server tests. The host example and native HWND probe
also passed. The full release workspace suite passed 4,985 tests with 128 ignored when
rerun with two test threads. The first run exceeded the existing notes-index test's
one-second threshold by 0.08 seconds.

The WebView2 probe verified the cover's pixels and its timeout. Its post-release readback
of the moved reader failed the same assertion on this branch and on a fresh build from
the base commit, `ec0eed2`.

## Not verified

The cooldown and final-placement follow-up has no new mdmail compositor recording or
drag latency measurement. WebView2 mouse input in mdmail, visual inspection by a person,
and multiple monitors with different scales remain unverified. Linux and macOS were not
run locally. A page's animation-frame message does not itself establish that DWM has
displayed that frame.
