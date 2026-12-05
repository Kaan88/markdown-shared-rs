# Focus registry index

For windows that declare thousands of controls per frame, construct `Focus` with
`Focus::new_indexed()` instead of `Focus::new()`. Its IDs must implement `Hash` as well as
`Copy + Eq`. The index is cleared and reused each frame. Hash collisions are resolved with
equality; the first declaration still wins. The original constructor and its ID bounds remain
unchanged. The accessibility tree indexes the last added slot for each node ID and keeps its
ordered list and last-duplicate behavior.

On this Windows machine, Rust 1.100.0 release, ten warm frames of registration averaged
863 µs with the original constructor and 67 µs indexed for 3,000 IDs; for 10,000 IDs the
figures were 9.402 ms and 249 µs. This measures registration only, not a complete Purge
frame. The ignored `registration_time_for_large_frames` test repeats the comparison.

Verification: on Windows with Rust 1.99.1, the repository's release workspace, feature,
host, preview and no-default-feature checks passed, as did the Windows example tests and host
smoke run. The catalogue and unsafe scripts, final collision-and-removal test, and full-feature
lint rerun passed. Linux and macOS have not been run. No person has tried this in Purge.
