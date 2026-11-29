# Independent review: updater, text fields, plan and task toggles

- `mdshared-app` (U1–U2): retire and clean up an owned regular `.old` by name, even when
  hard links elsewhere keep the inode alive. A `.new` still has to be singly linked.
  Take the update lock only after downloads and hash checks. When `flock` is unsupported,
  atomically publish a private owner record under the same claim name; recover a crashed
  owner from this machine without trusting file age or a PID alone. The
  [Linux notes](../LINUX.md#appimage-self-update) explain when recovery remains manual.
- `mdshared-ui` (U3, U5): keyboard Paste and secret menu Paste stop at CR or LF and accept
  the first line if it fits in 64 KiB, regardless of the length of the rest. Ordinary
  menu Paste still turns line breaks into spaces and caps the whole text. Windows and
  macOS read a bounded prefix; on Linux the clipboard backend supplies the whole text.
- `mdshared-md-core` (U4): editor text uses the parser's 48 MiB decoded-text limit
  for task toggles. Disk reads and lossy file input keep the 16 MiB limit, and
  UTF-16 task writeback remains refused.
- `mdshared-ui` (F1–F2): plan rename hits and the hover I-beam stay within the list
  even when a rename is partly scrolled behind the header. A press in a field's
  padding places the caret at the nearest text hit, but actual pointer coordinates
  determine the click count and when a drag starts. This also covers the settings
  colour picker's hex field.

On Windows with Rust 1.99.1, formatting, the catalogue check, release Clippy for
the workspace and CI feature sets, and the release tests passed: 2,552 workspace
on an unchanged rerun, 175 combined UI features, 58 host-only, and 22 preview server.
The first workspace run failed three existing pixel comparisons; all three passed
in isolation and on the full rerun. The follow-up Linux AppImage tests were
type-checked with Clippy, as was the macOS clipboard code. Native Linux and macOS
checks are left to CI; no real AppImage, network share, clipboard or interactive
window was used for these regressions. The pointer fixes were not seen by a person.
