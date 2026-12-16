# Fourteen glyphs for Purge's TK-3 (2026-12-03)

Roadmap item TK3.

Purge's request TK-3 asks for nine marks its design needs and the toolkit lacked, and for the
five Purge drew for itself. All fourteen are now in `mdshared_ui::glyph` and in `glyph::ALL`, on
the 16 grid, drawn as strokes of `STROKE`. Nothing existing changed: this only adds constants and
list entries, as `MAIL` did.

| Name | What it is for |
|---|---|
| `SPARK` | the assistant, something new (a four-pointed star) |
| `PAUSE` | pause (two bars) |
| `CLOCK` | a time or a duration; `RECENT` stays the clock with a return arrow |
| `TREEMAP` | the Footprint view |
| `DRIVE` | a drive |
| `KEY` | a registry key, a secret |
| `WINDOW` | a vendor's window |
| `HALF` | partly done, partly put back |
| `DIAMOND` | a band such as Likely |
| `SHIELD`, `LOCK`, `FILTER`, `BOX`, `GEAR` | protection, locked, filter, a package, settings |

The nine of the request are drawn as the request gives them, except `WINDOW`, which is redrawn:
the request's `M2 3h12v10H2zM2 5.8h12` has its edges on whole units, so at 16 px and scale 1
each edge is two grey rows. It is now `M2.5 3.5h11v9h-11zM2.5 6.5h11`, on half units, so each
line is one dark row (a test checks this). `SHIELD`, `LOCK`, `FILTER`, `BOX` and `GEAR` are
Purge's constants from `bins/purge-ui/src/ui.rs` as they are. The file mark of the mockup is the
existing `DOC`; nothing was added for it. No name collided with an existing constant.

Whole-unit lines left as drawn, on purpose. `BOX`, `FILTER`, `LOCK` (Purge's own, which the
request says to take as they are) and `DRIVE`, `HALF` and `CLOCK` (the request's) have some
straight edges or lines on whole units (for example `BOX`'s lid at y=3 and y=6, `LOCK`'s body at
y=7 and y=14, `DRIVE`'s base at y=13, `HALF`'s centre line and hatches, `CLOCK`'s hand at x=8).
At 16 px and scale 1 such a line inks two pixels at about 62%, not one dark pixel, as the older
`PLUS`, `MINUS`, `STOP` and the circles of `INFO` and `RECORD` already do. `HALF`'s centre
line and `CLOCK`'s hand sit on the circle's centre at x=8, and moving them half a unit would put
them off it. `WINDOW` was redrawn because its whole frame blurred; for the others the owner
decides after looking at the specimen. Purge's own five were not changed so that Purge can
drop its constants without its drawings moving.

## How Purge uses it

After the pin moves, Purge deletes its five constants in `ui.rs` and names `glyph::SHIELD` and
the others; its mockup's `G` table maps onto the other nine. Nothing else in the API changed.

## Verified

Tests in `glyph_tests.rs`: each name is in `ALL` once and uses only path commands the painter
reads; no two icons share a drawing; each glyph inks inside the grid with a margin and with its
middle within a pixel of the grid's middle; each draws ink at 12, 14, 16 and 20 px, at scales 1,
1.5 and 2, light and dark; `WINDOW`'s edges are whole pixels. The ignored `tk3_sheet` writes
`target/specimen/tk3-glyphs.png` and `tk3-glyphs-150.png` (the fourteen and six existing glyphs,
at the four sizes, light above, dark below).

Run on Windows, headless: `cargo fmt --all --check`; `cargo clippy --release --workspace
--all-targets -- -D warnings`; `cargo clippy --release -p mdshared-ui --all-targets --features
recycle,media-session,notify,a11y,host,term -- -D warnings`; `cargo test --release -p
mdshared-ui --features recycle,media-session,notify,a11y,host,term glyph` (release); `bash
.github/scripts/check-catalogue.sh`. The example `purge_mockup`, which now takes the five from
`glyph`, is built by the all-targets clippy runs.

## Not verified

No person has seen the sheet; only the agents that wrote this looked at it. At 12 px the `SPARK` and `GEAR` are small and faint, which is how their drawings are (`GEAR` was redrawn on 2026-12-16 as mdmail's six-tooth cog); nothing was redrawn for it. Linux and macOS run
only in CI. Purge's side (deleting its constants, `xtask check-deps`) was not done here.
