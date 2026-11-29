# Vertical-only text hinting (`mdshared_text::text`)

On an eligible monochrome glyph cache miss, swash scales the unhinted outline and the fitter
draws the hinted outline through skrifa with swash's smooth LCD settings. Preserving linear
metrics is not a guarantee of bit-identical X coordinates:
the hinted draw can use different scaling precision. Skrifa can return a rounded TrueType
advance from that draw; the fitter uses only the outline and discards the returned metrics. The
rasterizer keeps the unhinted path and copies in just the hinted Y coordinates. If the path
commands disagree or an X coordinate differs by more than 1/16 px, the glyph stays unhinted
rather than risking a bad geometric match. A fit is also rejected if any Y moves more than
four ems or if the combined outline leaves a box extending four ems from the origin in every
direction. Both monochrome paths reject coordinates outside ±4096 device px, masks with a
side over 8192 px, and masks over 4 MiB (one byte per alpha pixel or four per LCD pixel).
The fitter keeps the unhinted outline if only the fit fails; if neither can be rasterized,
the glyph draws no ink. The existing quarter-pixel X phases, subpixel offsets, colour glyph
sources, and blending are unchanged. Parley still supplies all positions and advances;
the public API is unchanged.

At fractional device sizes, the fitter first checks bit 3 of the font's OpenType
`head.flags`. If it is set (or cannot be read), the fitter skips hinting: skrifa's
TrueType hinter can otherwise supply Y coordinates from a rounded size. Both installed
Segoe UI (`segoeui.ttf`, `0x001B`) and Segoe UI Variable (`SegUIVar.ttf`, `0x000B`) set
this bit. The glyph cache keys the exact size so a nearby whole and fractional size
cannot reuse each other's masks.

What that means with the default UI font: hinting happens only at whole device sizes. At 100%,
12 to 14 px text is hinted. At 125% and 150%, 13 px (16.25 and 19.5 device px) and 14 px at
125% (17.5) are never hinted and draw as before this change; 12 px at 125% and 150% (15 and
18) and 14 px at 150% (21) are hinted. Rounding the device size (ROADMAP TS2) is the way to
get hinting at those scales.

On Windows, the 13 px Segoe UI `H` test verifies that the cap and crossbar sit on whole rows,
its X coordinates match the unhinted outline bit for bit, and the actual glyph mask changes.
That test failed with the vertical fit bypassed. The fractional-size raster tests compare
every glyph of a word and its superscript, at four X phases, against swash's unhinted
masks and placements. They failed before the fix at 16.25 and 19.5 device px. A cache test
also failed before the fix when 16 and 16 + 1/128 px reused a mask. The former layout test
was removed: drawing borrows an immutable layout and comparing it with itself or a fresh
layout supplied no independent baseline. The UI sheet's 18 measured widths per scale
are byte-identical across the unhinted, pre-fix and fixed renders.

The review PNGs at 100%, 125%, and 150% show 12, 13 and 14 px UI labels and the `termview`
grid in both themes. See `E:/mds-target/vhint/shots/review/{unhinted,before,after}/`.
The review fix changed 143 pixels on the 125% UI sheet; the other five sheets did not
change from the pre-fix render.

**Finding 1 fixed (Astra review, 2026-11-26):** Swash 0.2.10 can return a partly fitted
TrueType outline after a glyph-program error. The fitter now draws with
`DrawSettings::hinted(instance, true)` and keeps the unhinted outline on error, before any
geometric checks or Y replacement. With owner approval it names `skrifa = "=0.44.0"`
directly; this is the version already used by swash in `Cargo.lock`. A synthetic test
moves the top edge one pixel before the program errors and verifies unhinted masks in
all three modes at all four X phases. The same program without the error matches the
previous hinted masks at those phases.

## Left open from the Astra review (2026-11-26)

- **Finding 3 — Point correspondence.** Matching commands and point counts with X within 1/16 px is a
   geometric check, not proof of point identity. TrueType on-curve flags can change contour
   construction, and in CFF/CFF2 different degenerate segments can disappear after scaling.
   An accepted path has the hinted commands and Y and the exact unhinted X. Source-point
   correspondence would be needed if point identity became a requirement.
- **Finding 4 — Grayscale hint target.** `Subpixel::None` produces one coverage value, but still uses
   the same smooth horizontal LCD hint target as RGB and BGR. A font can choose different
   stem adjustments for a grayscale hint target; that target is not selected here.
- **Finding 5 — Fractional CFF/CFF2.** The `head.flags` check can skip fitting for these outlines even
   though skrifa supports fractional sizes for them. The fallback is the unhinted mask at
   the requested size.
- **Finding 6 — Portable coverage.** The cache-key test no longer has a Windows gate. A synthetic
   TrueType fixture checks a rejected fit against the legacy alpha, RGB and BGR masks at
   all four X phases. The installed-Segoe tests remain Windows-only and exercise static
   Segoe UI, not Segoe UI Variable Text. Portable comparisons for composite, variable and
   CFF/CFF2 outlines are still open.

**Other open questions:**

- Outline-matching fallback happens glyph by glyph and is not counted.
- A cold eligible miss scales the outline twice and runs the hinter. Like swash, the fitter
   caches eight hinting instances per format group (TrueType, CFF/CFF2, other), keyed by
   face, exact device size and normalized coordinates. A busy page can make it rebuild them.
   Cold-cache cost has not been measured.
- The exact-size cache key also drops the old 1/64 px bucketing for unhinted glyphs, so sizes
  that differ only by float noise no longer share masks (fewer hits, not wrong pixels). Keying
  on "hinted or not" plus the old bucket would keep the old hit rate.
- `fract() == 0.0` is exact: a computed 16.000002 counts as fractional and stays unhinted.
  Treating sizes within 1/128 px of a whole number as whole would be safe.

Windows verification: formatting, workspace Clippy and tests with `host,a11y` (the tests
excluded `explorer_tests`), `term` Clippy and `termview` tests, and the UI ignored tests
without a specimen directory override passed. No existing pixel test expectation needed
updating. The full release CI matrix was not run.

For the Astra bounds fix, the Windows workspace Clippy and test checks with `host,a11y`
(`explorer_tests` excluded), formatting and the catalogue check passed on Rust 1.99.1.
The synthetic regressions fail without the corresponding geometry or mask-size guards.
For the pedantic draw, those checks passed again, and the Windows release renderer suite
passed with the existing goldens and an explicit `MDV_ENGINE` path. Linux `mdshared-text`
Clippy with a `pkg-config` stub type-checked only; nothing was linked or run on Linux.
The sheets have not been judged by a person or checked in a running application. Linux and
macOS were not run. The remaining ideas are in [ROADMAP.md](../ROADMAP.md#text-sharpness).
