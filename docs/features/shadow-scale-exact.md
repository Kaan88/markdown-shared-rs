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
clips and offsets). At any other strength, each pixel's coverage by the ten boxes is taken from
the same antialiased rounded-box coverage `rbox_a` uses, laid over in floating point at strength
1 (`1 - product of (1 - base * cover)`), multiplied by the strength, and black is blended once with
one rounding. Reach, clip, offset and the scale of the painter are as before. No signature
changed. A menu `Look` strength other than 1 goes through the new path too.

**Measured** (total drop of all channels, 300 x 300 bitmap, 100 x 80 box, radius 8, as a share of
the exact shadow at strength 1, which the test takes from a strength one float step above 1):

| ground | scale | before | after |
|---|---|---|---|
| light #f3f3f3 | 0.7 / 0.5 / 0.25 | 43.1 / 43.0 / 0.0 % | 69.7 / 51.5 / 25.6 % |
| dark #202020 | 0.7 / 0.5 / 0.25 | 141.7 / 141.6 / 141.2 % | 71.3 / 44.4 / 27.5 % |

The shadow at scale 1 itself is the old one, which is 86.1% (light) and 141.7% (dark) of the exact
one, so a scale below 1 is a share of the exact shadow, not of what scale 1 shows.
The test allows 3 points of the shadow at 1 on a light ground and 7 on a dark one: a pixel can only
lose whole levels, and a ground of 32 has few.

`Painter::soft_shadow` and the window shadow tiles (`shadow::render`) already blend once per pixel
or compute in f64, and were within the same rounding (light 70.3 / 50.6 / 25.4%, dark ground
69.6 / 48.8 / 22.8%; tiles 69.3 / 48.8 / 23.3%); they are not changed.

Not verified: seen by a person; Linux and macOS (CI not run); mdmail not rebuilt against it.
