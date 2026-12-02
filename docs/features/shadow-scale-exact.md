# The shadow scale is exact (`gfx::set_shadow_scale`, `Painter::shadow_with`, 2026-12-02, `fix/shadow-scale-exact`, corrected in `fix/shadow-k-compat`)

mdmail set `gfx::set_shadow_scale(0.7)` and measured a shadow about 50% as dark on a light page
and 73 to 100% as dark on a dark one, not 70% on both.

**Cause.** `Painter::shadow_with` is ten expanding rounded boxes, each blended at an alpha of
0.010 (light) or 0.024 (dark) times the strength. Each blend rounds to a whole level of 255
(and `span` truncates), so a faint alpha loses most of its effect, unevenly: on a light page
the scale 0.7 lost about half of the shadow, on a dark one the truncation kept it all.

**Fix.** The strength `k` a caller passes (a menu `Look::shadow_strength`, `shadow_with(.., k)`)
keeps the drawing it always had, and only the scale `s` acts on that drawing. At the scale 1,
`shadow_with` is unchanged at every `k` from 0 to 4: the same ten blends at `k` times the alpha,
pixel for pixel, because every application's screenshots and pixel tests were made with it
(checked against a private copy of the old function at strengths 0.25 to 4 over scales, radii,
clips and offsets, on light and dark grounds). At any other scale each pixel is given what those
ten blends at `k` would leave of it (`o_k`, from the same antialiased rounded-box coverage as
`rbox_a` and the same per-blend arithmetic; a test proves the simulation equals the old drawing at
every `k` when taken the whole way) and is moved the share `s` of the way there,
`g + s (o_k - g)`, rounded once. So the shadow at scale 0.7 darkens 70% as much as the shadow the
same `k` draws at scale 1, on a light page and a dark one. A strength above 1 is the old drawing at
that strength, scaled by `s`; nothing is extrapolated, and because the old rounding is kept the
shadow at `k` 2 is not exactly twice the shadow at 1 (about 2.4 times on a light page and 1.7 on a
dark one, as it always was). The scale therefore does not multiply the strength: the scale a half at
strength 1 is not the strength a half at scale 1. Reach, clip, offset and the painter's scale are
as before. No signature changed.

**Corrected after review (D1 and D9).** The first version of this fix took the scaled path at any
effective strength `t = k × s` other than 1 and moved each pixel the share `t` toward the shadow at
strength 1. So a caller that never set the scale but passed a strength other than 1 got different
pixels from before, against the compatibility rule: light, `k` 2, a channel at 32 under all ten boxes
used to end at 22 and then ended at 12. Now it ends at 22 again, and at 27 under the scale a half.
The scaled path also worked out device pixels before clipping, so an infinite width under a positive
offset overflowed an `i32` in a debug build; it now draws nothing for a rectangle that is not finite
(as `soft_shadow` does) and adds the offset with saturating arithmetic.

**Measured** (total drop of all channels, 300 x 300 bitmap, 100 x 80 box, radius 8, as a share of
the shadow at the same strength and the scale 1, the old one apps see):

| ground | strength | scale | before | after |
|---|---|---|---|---|
| light #f3f3f3 | 1 | 0.7 / 0.5 / 0.25 | 50.0 / 49.9 / 0.0 % | 70.2 / 49.9 / 24.4 % |
| dark #202020 | 1 | 0.7 / 0.5 / 0.25 | 100.0 / 99.9 / 99.6 % | 69.7 / 48.8 / 20.5 % |
| light #f3f3f3 | 2 | 0.7 / 0.5 / 0.25 | 62.0 / 41.3 / 20.6 % | 70.5 / 49.8 / 24.9 % |
| dark #202020 | 2 | 0.7 / 0.5 / 0.25 | 60.4 / 60.3 / 60.3 % | 68.9 / 49.5 / 24.6 % |
| light #f3f3f3 | 0.5 | 0.7 / 0.5 / 0.25 | 0.0 / 0.0 / 0.0 % | 69.7 / 48.8 / 20.5 % |
| dark #202020 | 0.5 | 0.7 / 0.5 / 0.25 | 99.9 / 99.7 / 0.0 % | 69.7 / 48.8 / 20.5 % |

"Before" is the code before PR #187, the ten blends at `k` times the scale. The lowest shares come
where the shadow darkens a pixel by a level or two and a quarter of that rounds to no level; the
test allows 3% at 0.7 and 0.5 and 5 points at 0.25.

`Painter::soft_shadow` and the window shadow tiles (`shadow::render`) already blend once per pixel
or compute in f64, and were within the same rounding (light 70.3 / 50.6 / 25.4%, dark ground
69.6 / 48.8 / 22.8%; tiles 69.3 / 48.8 / 23.3%); they are not changed, and there the scale and the
strength still multiply.

Run for the correction: `cargo test -p mdshared-ui --lib` (debug, so overflow checks were on) and
clippy with and without `host`, on Windows. Not verified: seen by a person; Linux and macOS (CI
not run); mdmail and the other applications not rebuilt against it.
