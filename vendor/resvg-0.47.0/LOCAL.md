Library sources and licences from the checksum-verified `resvg` 0.47.0 crate.
The CLI and examples are omitted. `iir_blur.rs` uses the recommended
`bytemuck` conversion instead of deprecated `rgb::ComponentSlice`.

`src/filter/box_blur.rs` processes tiles of adjacent columns with one sliding
sum per column. The old vertical pass remains under `cfg(test)` for comparison:
`cargo test --manifest-path vendor/resvg-0.47.0/Cargo.toml --lib vertical_matches_upstream`.
Recheck upstream at each upgrade and drop the local copy when an equivalent
fix is released. A direct path dependency keeps this change effective in
applications that depend on the engine through git.
