# The shadow scale is exact (`gfx::set_shadow_scale`, `Painter::shadow_with`, 2026-12-02, `fix/shadow-scale-exact`)

mdmail set `gfx::set_shadow_scale(0.7)` and measured a shadow about 50% as dark on a light page
and 73 to 100% as dark on a dark one, not 70% on both.

**Cause.** `Painter::shadow_with` is ten expanding rounded boxes, each blended at an alpha of
0.010 (light) or 0.024 (dark) times the strength. Each blend rounds to a whole level of 255
(and `span` truncates), so a faint alpha loses most of its effect, unevenly: on a light page
the scale 0.7 lost about half of the shadow, on a dark one the truncation kept it all.

**Fix.** At an effective strength (`k` times the scale) of exactly 1, `shadow_with` is unchanged:
the same ten blends, pixel for pixel, because every application's screenshots and pixel tests
were made with it (checked against a private copy of the old function over scales, radii,
clips and offsets). At any other strength each pixel is given what those ten blends would leave of
it (`o`, from the same antialiased rounded-box coverage as `rbox_a` and the same per-blend
arithmetic, a test proves the simulation equals the old drawing at 1) and is moved the strength `t`
of the way there, `g + t (o - g)`, rounded once. So the shadow at scale 0.7 is 70% as dark as the
shadow applications see at 1, on a light page and a dark one. Above 1 (a `Look` strength up to 4
times the scale) the pixel goes on along the same line, held to 0..=255; it is linear in the
strength, where the old rounding made the old shadow at 2 about 2.4 times (light) and 1.7 times
(dark) the shadow at 1. Reach, clip, offset and the painter's scale are as before. No signature
changed. A menu `Look` strength other than 1 takes the new path too.

**Measured** (total drop of all channels, 300 x 300 bitmap, 100 x 80 box, radius 8, as a share of
the shadow at strength 1, the old one apps see):

| ground | scale | before | after |
|---|---|---|---|
| light #f3f3f3 | 0.7 / 0.5 / 0.25 | 50.0 / 49.9 / 0.0 % | 70.2 / 49.9 / 24.4 % |
| dark #202020 | 0.7 / 0.5 / 0.25 | 100.0 / 99.9 / 99.6 % | 69.7 / 48.8 / 20.5 % |

The dark ground at 0.25 is lowest because the shadow at 1 darkens a pixel there by a level or two,
and a quarter of that rounds to no level; the test allows 3% at 0.7 and 0.5 and 5 points at 0.25.

`Painter::soft_shadow` and the window shadow tiles (`shadow::render`) already blend once per pixel
or compute in f64, and were within the same rounding (light 70.3 / 50.6 / 25.4%, dark ground
69.6 / 48.8 / 22.8%; tiles 69.3 / 48.8 / 23.3%); they are not changed.

Not verified: seen by a person; Linux and macOS (CI not run); mdmail not rebuilt against it.
