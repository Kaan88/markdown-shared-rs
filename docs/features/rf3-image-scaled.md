# `Image::scaled` without a full-size buffer (`mdshared_text::image`, 2026-11-28, `fix/f3-scaled`, review finding F3)

`Image::scaled` (and so `scaled_to_fit`) built two buffers the size of the source: the picture
premultiplied in floats (16 bytes a pixel) and a horizontal pass of `source height x new width`
pixels. Shrinking a 3000 x 2000 photo to 120 x 80 held about 100 MB. The thumbnail cache had
copied the resampler into `thumbs.rs` (`shrink`, `taps`) only to avoid that; the tray icons
(`tray/sni.rs`, `tray/win.rs`) still paid it.

**What changed.** `scaled` now works out each new pixel on its own: for each old row it covers,
the weighted sum across that row's covered pixels, then those sums weighted down, with the
premultiplying done as each pixel is read. It allocates the result and two weight tables (a
few bytes per old column and row), nothing the size of the picture. The weights, the float
types and the order of every addition are the old ones, so the bytes are the same for every
input. `thumbs` calls `scaled_to_fit` and its copy is gone; its decoder limits are unchanged.
No signature changed.

**Tests.** `scaling_without_a_full_size_buffer_gives_the_same_bytes_as_before` holds the new
`scaled` to a copy of the old code over 121 source sizes (1 to 640 px a side) and 9 targets
each: 1 x 1, the same size, fractional shrinks, 1 px wide and tall, and growth on one or both
sides, with random colour under clear, opaque and partial alpha. The thumbs tests that compare a thumbnail with
`scaled_to_fit` and check a 24-megapixel source's output buffer pass unchanged. No test measures the memory: a
counting allocator needs `unsafe`, which this crate has none of. A one-off run with one (not
kept) held under 1 MiB shrinking 3000 x 2000 to 120 x 80, where the old code held 99,985,600
bytes.

**Cost.** Shrinking is faster than before. Growing a side sums each old row again for every new
row that covers it, about 1.3 to 3 times slower than before when enlarging. The thumbnails only
shrink.

**Run and not run.** Run on Windows: fmt, workspace clippy with `-D warnings`, the
`mdshared-text` and `mdshared-ui` tests, the catalogue check. Not run on Linux or macOS (CI
does). The tray callers (`tray/sni.rs`, `tray/win.rs`) were not run; they call the same
function. Nothing here is drawn differently, so there was nothing for a person to look at.
