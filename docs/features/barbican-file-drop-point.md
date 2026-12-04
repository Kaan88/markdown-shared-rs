# A file drop as one event, with the client point (mdmail ask 9)

mdmail drops images into a document at the place they land. The host used to send one
`Event::FileDropped(path)` per file and no position, and nothing marked the last file of a drop.

## API

- `host::Config::file_drop_points(bool)`, off by default. With it off nothing changes: one
  `FileDropped` per file, in the system's order, no `FilesDropped`.
- With it on the host sends **one** `Event::FilesDropped(FileDrop)` per drop **instead of** the
  per-file events. (`Event` is `non_exhaustive`, so the variant breaks nobody.)
- `host::FileDrop { paths: Vec<PathBuf>, at: Option<(f32, f32)> }`, `non_exhaustive`. `paths` is
  never empty and keeps the system's order. `at` is logical px from the top-left of the client
  area.

## How it works

- winit sends each file as its own `DroppedFile` inside one loop turn. With the option on, the
  host puts each into a batch (`host/file_drop.rs`) and returns nothing for it; `about_to_wait`,
  which comes after every event of the turn, sends the batch as one event. Two drops in separate
  turns are two events; the application's `raw` still sees every `DroppedFile` as before.
- The point is read when the **first** file of the batch arrives, not at the flush.
- No hover points: winit gives none while the system runs its drag loop on Windows, and polling
  would need a timer during the drag.

## Per OS

- **Windows:** `GetCursorPos`, `ScreenToClient` and `GetClientRect` in `platform/cursor.rs` (the
  new file is in `.github/unsafe-allowed.txt`). The pure `client_point` divides by the window's
  scale and gives `None` for a point outside the client area (negative, or at or past the size),
  an empty area or a scale that is not a positive number. `snap.rs` keeps its own `ScreenToClient`
  calls: it needs the window's rectangle test and a packed `lparam`, and sharing would have
  changed code that is not part of this piece.
- **macOS:** `at` is always `None` in this cut. `NSEvent::mouseLocation` is screen coordinates with
  the origin at the bottom left; turning that into the client area needs the window's frame and
  content view, which means more `objc2-app-kit` features than the crate enables now. The batch
  and the one event work.
- **Linux:** `None` (Wayland gives no global pointer).

## Left

- A person must drag a real file from Explorer onto the window and see the point.
- The cursor is read when winit delivers the first `DroppedFile`, a moment after the drop; a very
  fast mouse can have moved a few pixels. Acceptable for placing an image.

## Run and not run

Run on Windows: `cargo fmt --all --check`, the three clippy lines of the host builds,
`cargo test --release -p mdshared-ui --features host host::`, `check-catalogue.sh`,
`check-unsafe.sh`; the exact counts are in the commit. Tests: the batch (all files in order, one
point read for the first file, two turns give two drops), `client_point` with numbers (scale,
edges, outside, nonsense), the default per-file path in order, and the non-Windows `None`.

Not run: a real Explorer drag; any run on Linux or macOS (compiled by CI only); the host window
loop path itself (`reduce` and `about_to_wait`) has no headless test because it needs a window.
