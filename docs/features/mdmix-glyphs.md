# Seven glyphs from mdmix (2026-12-07)

mdmix (the Sound Blaster G6 control panel) drew icons the toolkit lacked in
`g6-gui/src/icons.rs`. The seven that any application could use are now in `mdshared_ui::glyph`
and in `glyph::ALL`, on the 16 grid, drawn as strokes of `STROKE`. Nothing existing changed: this
only adds constants and list entries, as `MAIL` and the TK-3 set did.

| Name | What it is for |
|---|---|
| `MUTED` | the sound is off: `SPEAKER` with a cross where its waves were |
| `MIC` | a microphone, a recording input |
| `MIXER` | three upright faders: a mixer, levels (`SLIDERS` stays two lying sliders, for settings) |
| `CHIP` | a device, its hardware, a processor |
| `WAVE` | a waveform: a sound, an effect, a signal |
| `BULB` | a light bulb: a light, a lighting setting, a tip |
| `CHAIN` | three stages in a row: a chain of effects, a pipeline |

`MIC`, `MIXER`, `CHIP`, `WAVE`, `BULB` and `CHAIN` are mdmix's path data as it is, so mdmix can
drop its constants without its drawings moving. `MIXER`'s faders, `CHIP`'s square and pins and
`CHAIN`'s middle box have lines on whole units, which at 16 px and scale 1 ink two pixels at about
62% each, as `PLUS` and the TK-3 glyphs named in [tk3-glyphs.md](tk3-glyphs.md) already do; the
owner decides after looking at the sheet.

`MUTED` is not mdmix's path. mdmix's speaker and its mute share a body of their own
(`M2.5 6.2h2.3L8 3.5v9...`), slightly smaller than the toolkit's `SPEAKER`, which came from
Sözlük. The toolkit's `MUTED` takes `SPEAKER`'s body path for path
(`M2.5 6h2.5L8.5 3v10L5 10H2.5z`) and puts its cross (10.5 to 14 across, 6 to 10 down) inside the
columns and rows the speaker's waves use, so the two swap in one place with nothing moving. When
mdmix moves to the toolkit's pair, its speaker and mute icons grow by that difference.

Left out because the toolkit has them: mdmix's `SPARK` (a four-pointed star a little larger than
`glyph::SPARK`), `SPEAKER` (the toolkit's is Sözlük's) and `GEAR` (mdmix's is a toothed cog, the
toolkit's a ring with eight ticks). Their paths differ, but each draws the same idea, and two
icons for one idea is what the list avoids; mdmix can keep its cog if it wants that look.

## Verified

Tests in `glyph_tests.rs`: each of the seven is in `ALL` once and uses only path commands the
painter reads; no two icons in `ALL` share a drawing; each inks inside the grid (not with the TK-3
test's clear pixel at every edge: mdmix's paths reach the edge pixels with their strokes' soft
edges, `BULB`'s foot at y 14.5 row 15 and `CHAIN`'s first box at x 1.5 column 0) and
(apart from `MUTED`, whose cone sits left as `SPEAKER`'s does) with its middle within a pixel of
the grid's middle; each draws ink at 12, 14, 16 and 20 px, at scales 1, 1.5 and 2, light and dark;
`MUTED`'s body is `SPEAKER`'s path, its pixels left of the waves are `SPEAKER`'s, its cross is
where the waves were, and its ink stays inside `SPEAKER`'s box; `MIXER`'s three knobs are at three
heights. The existing `every_icon_draws_inside_its_square` (in `gfx.rs`) parses every path to the
end on a 64 px square.

The ignored `mdmix_glyph_sheet` writes `target/specimen/mdmix-glyphs.png` and
`mdmix-glyphs-150.png` (the seven beside `SPEAKER`, `SLIDERS`, `GEAR` and `SPARK`, at 12, 14, 16
and 20 px and muted, light above, dark below), and `icon_sheet` writes `target/icons.png` and
`icons-150.png` with every icon. Not seen by a person.

Run on macOS (Apple Silicon), headless: the ten commands of AGENTS.md and the two scripts. Not run
on Windows or Linux (left to CI).
