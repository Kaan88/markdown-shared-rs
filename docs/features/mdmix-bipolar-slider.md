# A slider filled from the middle, and a bare track (2026-12-07)

From mdmix (the Sound Blaster G6 control panel), which drew both for itself in
`g6-gui/src/kit/bipolar.rs` because `slider` filled from the low end only while `knob` had
`bipolar`.

## What was added

Three functions in `mdshared_ui::slider`, beside `draw` and `draw_animated`. Nothing existing
changed its signature or its drawing.

| Function | What it draws |
|---|---|
| `draw_bipolar(p, pal, r, &slider, look)` | `draw`, with the accent running from the middle of the track to the thumb instead of from the low end. At the middle (within 0.004 of the travel, less than a pixel) nothing is filled |
| `draw_bipolar_animated(p, pal, anim, id, r, &slider, look)` | `draw_bipolar` with `draw_animated`'s motion: the thumb glides, the fill follows it, in hand the thumb is under the pointer at once; at rest it is `draw_bipolar` |
| `draw_track(p, pal, r, &slider)` | The track alone, in `draw`'s quiet colour and place, with no fill and no thumb: a slider whose value is not known (a setting not yet read from a device) |

Everything else of `draw_bipolar` is `draw`'s: the track, `Look::buffered`, the thumb, its dot,
the focus ring and the disabled look, so the two kinds side by side differ only in where the
fill starts. `Look` gained no field (applications build it with a literal), so the choice is a
function, not an option.

The middle is the middle of the track whatever the slider's ends, as mdmix draws it (mdmix
passes a slider from 0 to 1 and a fraction of it). `knob::Knob::bipolar` starts its arc at the
slider's zero when the range holds zero; on a range the same both ways from zero (-100 to 100,
-12 to 12 dB) the two agree. This is said in `draw_bipolar`'s doc.

`draw` and `draw_animated` now share their drawing with the new pair through a private `Fill`
argument; `draw`'s path is the old code, and a test holds it to a word-for-word copy of the old
`paint`.

## How mdmix uses it

After its pin moves, mdmix can delete `kit/bipolar.rs` and call `slider::draw_bipolar_animated`
where it called `bipolar::draw_animated`, and `slider::draw_track` where it called
`bipolar::track`. The drawing is the same: mdmix's pieces of track were round boxes from one
point of the thumb's travel to another in the track's thickness, which is what the toolkit's
private `track_piece` draws, and the threshold for "at the middle" is mdmix's 0.004.

## Verified

Tests in `slider_bipolar_tests.rs`: `draw` is pixel for pixel the old drawing (values from the
low end to the high end, six looks, both axes, light and dark, scale 1 and 1.5); at the middle
nothing is filled (three ranges, and a hair off the middle); the fill runs from the middle to the
thumb on either side, four pixels thick, and as long on one side as on the other, upright too; at
the low end `draw_bipolar` differs from `draw` only on the track left of the middle, in every
look; a disabled one has no accent; `draw_track` is `draw`'s track with no thumb and no accent;
the animated form is the plain one at rest, grows its fill from the middle as it glides, and is
under the pointer at once in hand; nonsense rectangles and values do not panic. An infinite
rectangle is left out of that test: `Painter::frame` (the thumb, in `draw` as well) overflows on
it in a debug build, which is older than this change and the painter's matter.

The ignored `bipolar_slider_sheet` (`cargo test -p mdshared-ui slider_sheet -- --ignored` runs
it with the old sheet) writes `target/specimen/slider-bipolar.png` and `slider-bipolar-150.png`:
bipolar sliders at five values beside the plain slider at each, the states, the bare track above
the slider it becomes, and upright ones, light above and dark below. Not seen by a person.

Run on macOS (Apple Silicon), headless: the ten commands of AGENTS.md and the two scripts. Not run
on Windows or Linux (left to CI).
