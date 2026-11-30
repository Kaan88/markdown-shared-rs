# Undo on Unix refuses a link under a folder's name (review finding A1)

A review (GPT-6.2 Astra, 2026-12-01) found a race in `runs/confined/unix.rs`. Removing a folder
that `unlinkat(..., AT_REMOVEDIR)` refused with `ENOTDIR` asked `fstatat` whether the name was a
link, then removed it with `unlinkat(..., 0)`. Those are two calls, and the name could be
replaced by a plain file between them, so undo could delete that file. It never followed a
link, and the file had to be in the library folder.

Unix has no call that removes a name only while it is a link. So the fix is to fail closed: a
name asked for as a folder that is not one (a link or a file) is refused, and stays. Undo
reports it as a failed removal. Windows is unchanged: it removes a folder link by the handle
it checked, so it has no such gap.

Finding A2 from the same review (the library folder is reopened by its path) was refuted and
left unchanged. Every step after the library folder is opened from the folder before it, with
`O_NOFOLLOW`, so everything stays below the folder the library path names when it is opened.
Someone able to swap that path could swap it before any descriptor was held, so holding one
earlier would not move the trust boundary. The module already says it takes the library folder
"as the application gave it".

**Verified:** `cargo test --release -p mdshared-app --lib runs::` run on Windows. The Unix
branch of `a_folder_swapped_for_a_link_is_not_removed_through` checks that a link and a plain
file under a folder's name are refused and stay; it fails without the fix. On Linux it was only
checked with clippy (`--target x86_64-unknown-linux-gnu`); it runs in CI on Linux and macOS.
The race itself was not reproduced.
