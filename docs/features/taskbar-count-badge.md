# A count on the taskbar button (`mdshared-ui::taskbar`)

Barbican (U5) shows how many items are unread on its taskbar button, the way mail and chat
applications on Windows do. The toolkit had a tray icon but nothing for the taskbar button, and
an application that wanted to name a picture had to depend on `mdshared-text` for `Image`.

```rust
let mut overlay = taskbar::Overlay::new()?;
overlay.set_count(hwnd, unread, &pal, &format!("{unread} unread"))?; // 0 takes it away
```

## API added

- `taskbar::Overlay::new() -> io::Result<Overlay>`. On systems other than Windows it answers `Unsupported`.
- `Overlay::set(hwnd, Option<&Image>, label)` and `Overlay::set_count(hwnd, count, &Palette, label)`. Both are Windows only.
- `taskbar::count_badge(count, &Palette, px) -> Option<Image>`: a round accent badge on a transparent ground. Counts above 9 show as `9+`. It works on every system.
- `mdshared_ui::Image`, a re-export of `mdshared_text::image::Image`.

## Behaviour

- It uses `ITaskbarList3::SetOverlayIcon`. If COM is not yet set up on the calling thread, `new` sets it up (single-threaded) and undoes that on drop. `Overlay` is not `Send`.
- Before Windows has made the window's button (its `TaskbarButtonCreated` message), `set` shows nothing yet still answers success. It is an error only when the shell refuses outright, so the application sets the overlay again on that message.
- Windows drops the overlay when Explorer restarts. The application sets it again on `TaskbarButtonCreated` or at its next change.
- With small taskbar buttons (Windows 10), the shell accepts the call and shows nothing.
- Not covered: the taskbar's progress bar, thumbnail buttons and jump lists.

## Checks

- Tests: no badge for 0 or for an unusable size; the corners are transparent and the inside is the opaque accent, in the light and dark palettes; `9+` for every count above 9; `Overlay::new` answers `Unsupported` on systems other than Windows; and on Windows a call for a window that is not there does no harm. The shell answers success then, so the test cannot check the slot's result.
- `examples/taskbar_badge.rs --check` was run on Windows 11. The shell took the overlay, and a screenshot of the taskbar showed the "3" badge on the demo window's button.
- On Linux and macOS it was compiled with clippy only, not run.
