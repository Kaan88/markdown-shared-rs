# Let an application register its own Windows drop target

By default winit 0.30.13 calls `OleInitialize` and registers a file drop target when
it creates the host window, before `App::start` and the first frame. A file manager
that wants to wait until after the first frame to initialize OLE and register its
own target can pass this configuration to `host::run`.

```rust
let config = host::Config::new("Files").winit_drop_target(false);
```

On Windows the host passes the choice to winit's `with_drag_and_drop`. With the
target disabled, winit sends no file hover or drop events. `file_drop_points(true)`
only groups incoming files, so it cannot turn the target back on. The setting has
no effect outside Windows.

An application that registers its own target should know that winit still calls
`RevokeDragDrop` on the window when it handles `WM_DESTROY`, whether or not its own
target was enabled (`platform_impl/windows/event_loop.rs`, lines 1260–1263). So the
application's target is revoked at window destruction without the application doing it.

**COM still starts before the first frame.** In winit 0.30.13, window creation
also calls `set_skip_taskbar` even when the window belongs on the taskbar.
That path calls `CoInitializeEx` independently of the drop target
(`platform_impl/windows/window.rs`, lines 1249, 1498–1499 and 1439–1442).
An application that requires COM to stay uninitialized until after its first
frame needs a separate change to that path.

## Verification

The headless tests cover the default, switching back on, and the Windows window
attributes with and without the target.

On Windows a temporary probe in the release `host` example (feature `host` alone)
called `CoGetApartmentType` at the start of `App::start`, before drawing. It returned
`S_OK` with `APTTYPE_MAINSTA` in both one-second runs. The probe then called
`RevokeDragDrop` on its own window. With `winit_drop_target(false)` it returned
`DRAGDROP_E_NOTREGISTERED` (`0x80040100`). With the target enabled it returned
`S_OK`. The probe was removed after the check.

All ten repository checks passed on Windows. The first workspace run failed the
showcase golden because the test ran from Cargo's shared folder. The full rerun
passed with `MDV_ENGINE` pointing to this checkout's `target/release/mdview-engine.exe`.
The unmodified `host,a11y` example ran for two seconds. No person reviewed the
window. Linux and macOS were neither compiled nor run.
