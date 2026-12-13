# Picture decoding and drawing limits

The Markdown renderer checks a 12 MiB encoded size and a 24-million-pixel decoded size for
document pictures. PNG now shares the `mdshared-text` decoder with thumbnails, picture widgets
and window icons. It checks the IHDR before reading image data, keeps the PNG decoder's
allocation limit, and requests no text or colour profile data. JPEG checks the dimensions from
the decoder's headers and the required output byte count before requesting pixels. The decoder's
own progressive scan limit remains in effect. The legacy `decode_png_rgba` entry point retains
its 4096 px side limit. The generic PNG/JPEG API takes the caller's `Limits`.

GIF checks the screen and frame dimensions before allocating pixels, including the extent a
first frame supplies when the screen is zero. WebP checks the RIFF boundaries and the sizes in
both the container and its image bitstreams before opening the decoder. The animation worker
checks the encoded size too. The existing playback caps are 4 million pixels and 10,000 frames.
A delay of 10 ms or less plays as 100 ms. The longest delay fits in the format's field
(16-bit hundredths of a second for GIF or 24-bit milliseconds for WebP). Pictures that exceed
the playback limits can still display a first frame within the still-picture limits.
Playback uses the same overflow-safe size comparison when requesting and preparing a
small frame. The renderer checks source bytes and clips the fitted frame before copying.
JPEG and WebP channel expansion and GIF and WebP frame copies reserve their output
fallibly. An allocation failure leaves a still image on screen or ends the animation.
Starting a player shares the original encoded allocation with its decoder and later
loops. A preview picture reply moves the pixels if it owns them and reserves before
copying a shared picture. Both whole updates and bands reserve their copies fallibly.
The writer streams frame and picture bytes from those buffers into the preview pipe.
The next preview request can get a whole update if a copy fails. The Markdown renderer
allocates a scroll band before shifting the retained rows. If that allocation fails,
it repaints the retained viewport and publishes the whole frame at the new position.

`Bitmap::new` keeps the requested framebuffer dimensions. The renderer uses
`Bitmap::try_new(width, height, max_bytes)` for page and animation bitmaps.
`Image::scaled_with_limits` and `Image::scaled_to_fit_with_limits` let callers bound a
resampled image. The ordinary scaling methods accept representable sizes. Thumbnail
scaling derives weights from the footprint endpoints as it reads each row, so the
result buffer is its only allocation.

The Markdown area filter keeps the existing integer weights and final rounding. It
reduces the stronger shrink first, caches the shared first-pass row, and streams the
weights in 128-cell strips. A narrow source stretched on one axis and shrunk on the
other is sampled before it is stretched. The UI painter also streams 128-cell strips.
It broadcasts a shared footprint, reuses adjoining source rows or columns, and can
shrink the rows before stretching a picture horizontally. It checks whether the
original horizontal-first float sum could produce different bytes before emitting a
reordered result. An ambiguous footprint is evaluated in the original order and the
sum is reused across identical columns. The number of distinct ambiguous footprints
determines the remaining repeated work.

Thumbnails open sources and cache entries as regular files, with a nonblocking open
on Unix, and enforce the byte limit on the opened handle. Cached reads update that
same handle's timestamp when access permits.

The glyph cache validates each mask's size and stores its stride when the mask is
created, including DirectWrite masks. Drawing intersects coordinates in 64 bits and
advances by the cached stride. Colour rasterization checks the outline or bitmap
geometry before asking Swash to allocate. A large em can still contain a small glyph.
The bitmap check follows Swash's strike order, including a one-hop `sbix` duplicate,
and checks the selected PNG header plus its scaled output and resize scratch dimensions.
Other strikes do not affect a glyph at the requested size.

## Application paths

- mdedit's Markdown preview uses the toolkit server and renderer. Pasting a PNG writes the
  clipboard bytes to a file and inserts a link, so the preview uses the same PNG decoder.
  Windows DIB-to-PNG conversion is in mdedit. Its notes view uses `decode_png_rgba` for the
  PNG thumbnail bytes. The separate mdedit-ai image resize utility calls decoders directly.
- mdview uses the renderer for local pictures and passes fetched bodies into
  `DocumentRenderer::remote_arrived`. Its zoom receives already decoded pixels. Both
  applications pick up the toolkit changes when their pins move.
- `mdshared-fetch` supplies bounded encoded bytes and `mdshared-app::pool` runs the thumbnail
  job. Their unwind guards do not change decoder behavior in an abort build.
- Raw RGBA from the preview protocol and cover art, and BGRA from `live_picture`, already
  have checked size or stride arithmetic. They bypass the encoded-image decoders.
- Markdown SVG already goes through the separate `mdview-engine` process, which has a
  deadline and a memory limit. A helper crash leaves the placeholder. ICO has no toolkit
  decoder. An application that supplies a `picture::Decoder` for ICO, SVG or another format
  owns its pre-decode checks and decoder behavior.

## Residual risk

The pinned in-process codecs are `png` 0.18.1, `zune-jpeg` 0.5.15, `gif` 0.14.2 and
`image-webp` 0.2.5. An internal panic or allocation failure in one of those codecs can still
end an abort build. Bounds checks and fuzz coverage reduce the risk for tested inputs.
There is no measured failure rate for arbitrary pictures. The SVG helper uses `resvg` and
`usvg` 0.47.0.

PNG, GIF and WebP publish fuzz harnesses. Zune runs JPEG fuzzing in CI. Image-rs also
exercises these formats through OSS-Fuzz. No dedicated upstream resvg fuzz run was verified.
[PNG](https://github.com/image-rs/image-png/tree/master/fuzz),
[GIF](https://github.com/image-rs/image-gif/tree/master/fuzz),
[WebP](https://github.com/image-rs/image-webp/tree/main/fuzz),
[Zune](https://github.com/etemesi254/zune-image/actions),
[image-rs OSS-Fuzz](https://raw.githubusercontent.com/google/oss-fuzz/master/projects/image-rs/build.sh)

## Regression cases

| Input | Guard |
|---|---|
| NaN rounded-rectangle sides, or a rounded rectangle extending beyond the largest integer coordinate | Refuse non-finite geometry and clip the opaque span with saturating arithmetic |
| Unrepresentable bitmap or source size, or an image origin at an extreme integer coordinate | Check the byte count and clip before either sampling loop |
| A resample wider than its limit, or an image whose public dimensions no longer match its pixels | Check the requested size before allocating weights and validate the source buffer |
| Absent font face or glyph placement at an extreme integer coordinate | Skip an unreadable face and intersect the glyph in 64-bit coordinates |
| An animation target whose doubled width would overflow, or an encoded animation over 12 MiB | Compare safely and check the encoded size before opening |
| A pre-scaled animation frame with an extreme viewport offset or a short pixel buffer | Clip its destination and check the source byte count before copying rows |
| A standalone PNG header over the pixel limit, or a cached PNG over the encoded file limit | Check the header before reading data and the file length before reading the cache |
| A picture with non-finite edges, an unrepresentable scaled size, or a large intermediate | Check the geometry before conversion and stream the filter |

## Release regression mutations

Each row identifies a selected test by its name or a unique prefix and the single
production change reverted for that case. The Windows mutation run uses the release
profile with its usual overflow settings. All 23 Windows cases failed with these
mutations and passed in the unmodified release workspace suite.

| Test | Change temporarily reverted |
|---|---|
| `the_picture_allocator_enforces_its_budget` | Bypass the caller's byte budget |
| `plain_framebuffer_construction_keeps` | Restore the zero-frame fallback for a dimension beyond signed coordinates |
| `the_rgba_byte_count_rejects` | Use a wrapping RGBA byte count |
| `clipping_a_sample_at_the_smallest_origin_saturates_the_near_edge` | Use wrapping negation for the near edge |
| `clipping_a_sample_at_the_smallest_origin_saturates_the_far_edge` | Use wrapping subtraction for the far edge |
| `the_strongly_shrunk_axis_is_filtered_first` | Select the weaker shrink first |
| `enlarging_the_second_axis_reuses_the_first_pass` | Recompute a previously cached first-pass row |
| `raw_scaling_stretches_past_the_old_limit` | Restore the 65,536 px cap in ordinary scaling |
| `a_caller_can_bound_the_same_wide_resample` | Ignore the limits passed to `scaled_with_limits` |
| `a_glyph_position_past_the_largest_coordinate` | Form the glyph's X origin with 32-bit wrapping |
| `a_large_em_can_still_have_a_small_drawable_glyph` | Restore the 4096 px em cap |
| `a_target_with_an_unrepresentable_double_size` | Double the width with wrapping arithmetic |
| `a_fitted_animation_at_the_smallest_integer_coordinate` | Use wrapping negation when clipping the fitted frame |
| `a_fitted_frame_with_more_claimed_pixels` | Omit the whole-frame byte check while retaining checked row slices |
| `jpeg_expansion_can_fail_after_decoding` | Restore infallible JPEG conversion |
| `opaque_webp_expansion_can_fail_after_decoding` | Restore infallible WebP conversion |
| `a_gif_keeps_its_still_frame_when_the_next_frame_cannot_be_copied` | Restore the infallible GIF canvas clone |
| `a_webp_keeps_its_still_frame_when_the_next_frame_cannot_be_copied` | Restore the infallible WebP clone or conversion |
| `a_picture_still_draws_when_the_old_intermediate` | Restore the old scratch rejection in the production scaler |
| `a_finite_size_does_not_allow_edges_that_overflow_at_device_scale` | Accept non-finite device edges |
| `the_handle_length_limit_refuses_even_a_reader` | Omit the initial size check |
| `a_file_that_grows_after_the_handle_check_is_read_at_most` | Read without the extra-byte cap |
| `excess_bytes_read_after_the_handle_check_are_refused` | Omit the final size check |
| `a_thumbnail_source_replaced_with_a_fifo_is_refused_without_waiting` (Unix) | A blocking open misses the receive deadline. An open without the regular-file check returns the wrong result |

## Verification

All 20 follow-up cases passed in the Windows release suite and failed with their
individual fixes undone in the release profile. Each row identifies the one
production change undone for its test.

The final Windows release workspace suite passed 5,905 tests with 155 ignored.
The golden tests used the engine executable in Cargo's configured shared build
folder. The combined UI features, host-only and preview-server suites passed 667,
396 and 47 tests. Formatting, the six Windows Clippy checks and the catalogue,
unsafe-code and app-documentation checks passed. The four changed crates also
passed the Linux release cross-check from Windows using a `pkg-config` stub.
Linux and macOS binaries were not run. No application windows were opened for
visual verification.

| Follow-up test | Single mutation |
|---|---|
| `a_stretched_column_reads_the_source_once_across_all_strips` | Replace the shared-footprint broadcast with horizontal-first strip sampling |
| `shrinking_rows_first_reuses_columns_and_matches_the_horizontal_first_bytes` | Force horizontal-first filtering with several visible source columns |
| `pixels_near_a_rounding_boundary_use_the_original_float_sum` | Convert the transposed result without the rounding-boundary check |
| `playback_keeps_the_encoded_buffer_in_place` | Copy the encoded buffer before giving it to the player |
| `uniquely_owned_preview_picture_moves_its_pixels_even_when_copy_allocation_fails` | Copy a uniquely owned picture |
| `a_shared_preview_picture_is_omitted_when_its_pixels_cannot_be_copied` | Clone the decoded RGBA when it is shared |
| `a_preview_retries_with_a_whole_current_frame_after_a_copy_fails` | Copy a whole frame infallibly |
| `preview_packets_stream_the_original_frame_and_picture_buffers` | Copy the frame before writing it to the pipe |
| `thumbnail_coverage_can_read_the_end_of_a_long_axis_without_building_a_table` | Collect each footprint into an owned vector before iterating |
| `swash_can_draw_a_duplicate_only_sbix_glyph_at_the_checked_strike` | Skip the duplicate-glyph lookup |
| `an_unused_oversized_strike_does_not_veto_the_selected_sbix_glyph` | Continue strike selection after the first covering strike at the requested size |
| `cbdt_geometry_comes_from_the_png_even_when_the_metrics_disagree` | Use the fixture's smaller CBDT metric width instead of reading the PNG width |
| `a_truncated_sbix_directory_entry_cannot_select_an_unchecked_strike` | Let CBDT preflight approve a glyph when Swash's directory still selects a truncated sbix table |
| `a_failed_scroll_band_allocation_repaints_the_retained_frame` | Shift the rows and draw through an empty band after allocation fails |
| `a_horizontal_first_draw_paints_the_partial_strip_after_clipping` | Stop after the first strip |
| `a_vertical_first_draw_paints_the_partial_strip_after_clipping` | Stop after the first strip |
| `jpeg_expansion_can_fail_after_decoding_the_input`, `opaque_webp_expansion_can_fail_after_decoding_the_input`, `a_gif_keeps_its_still_frame_when_the_next_frame_cannot_be_copied`, `a_webp_keeps_its_still_frame_when_the_next_frame_cannot_be_copied` | Replace the shared `try_reserve_exact` with `reserve_exact`. The injected capacity overflow reaches the reservation itself |

The Windows headless filter benchmark ran ten alternating optimized draws against
`dd0281f4` and compared the resulting RGBA bytes. The median for a 1 × 4,000 source
drawn at 4,500 × 1 went from 74 ms to 62 µs. A 3 × 4,000 source at that output size
went from 78 ms to 8.3 ms. A 512 × 384 source drawn at 381 × 256 took 1.75 ms before
and 1.81 ms after. All three comparisons gave identical bytes. A picture with many
distinct footprints near rounding boundaries can still need substantial exact
recomputation. These are filter timings, without a window or a page layout.
An optimized `panic = "abort"` executable also checked 143,710 prepared and
composited pixels across 160 generated geometries against `dd0281f4`.

### Previous verification

The Windows release workspace passed 5,892 tests with 155 ignored. The golden tests
used `MDV_ENGINE` to find the engine executable in Cargo's shared build folder.
The UI feature, host-only and preview-server runs passed 667, 396 and 43 tests
respectively. Formatting, six Clippy checks and the repository documentation checks passed.
Five out-of-scope UI debug overflows were reproduced on the starting revision during
the first review. The deterministic PNG and JPEG mutation test drives the decoders directly.
A headless release executable built with `panic = "abort"` processed 1,652 mutated or
truncated raster inputs and drew a narrow image stretched across the framebuffer.

The FIFO test was type-checked with the other Linux UI tests in the release profile.
Linux and macOS runtime checks and tests of the application binaries were outside
this Windows run.

The alternating Windows release benchmark compared the cached-glyph draw to main
(`bde29761`). The median of nine 6,360-glyph measurements was 139.9 ns per glyph on
main (0.890 ms per draw) and 128.8 ns per glyph with cached strides (0.819 ms per draw).
After the first cold-cache round, the page benchmark measured 0.43 ms on main and
0.40–0.41 ms on this branch. These are headless text-engine timings. Application frame
times, launch and memory budgets were not measured. Visual verification used the
automated Windows goldens.
