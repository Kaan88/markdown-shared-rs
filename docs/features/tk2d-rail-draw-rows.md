# TK-2d, rail rows over a caller-painted background (`rail`)

Purge paints its own wash behind the frosted rail. Pass the same rail rectangle and describe the
wash with `Look::background = Background::Wash { top, bottom }`, then call
`Rail::draw_rows(p, pal, area, &look)` with the original palette. For a single colour, use
`Background::Flat(colour)`. `Background::None` uses the palette's `title` colour for contrast.

`draw_rows` leaves the caller's background in place and draws the same clipped rows, fills and focus
rings as `Rail::draw`. With `Look::muted_floor` set, the rail chooses ink for muted counts and the
muted collapse row using the ground at the top and bottom of each row. A selected row uses its
selection fill. Hover and press use the palette's opaque fills or, with `Look::translucent_hover`,
the wash mixed with 6% text for hover and 10% text for press. An outlined high-contrast row keeps
its underlying ground. The same contrast calculation serves both draw methods.

## Verification

The pixel tests cover a wash preserved in the side padding and row gaps, above the foot rows, and
across the whole bitmap for an empty rail. They also compare a rail-painted wash with a prepainted
wash pixel for pixel, including the muted count and collapse glyph, and check muted counts under
opaque and translucent hover and press. The rail is offset and tested at scales 1 and 1.5; background preservation and the empty rail
with a collapse row are also tested at scale 1.25.

On Windows with Rust 1.99.1, the checks run were formatting, workspace release Clippy and tests,
combined UI feature Clippy and tests, host-only Clippy and tests, preview server Clippy and tests,
and app Clippy without default features. All passed. The dedicated rail run passed 85 tests,
including the existing default-rendering comparison, with two specimen tests ignored. The catalogue and unsafe checks
also passed.

For the follow-up, Windows with Rust 1.100.0 passed formatting, workspace release Clippy and
tests, individual UI feature Clippy and tests for recycle, media-session, notify, a11y, host,
and host with a11y, combined UI feature Clippy and tests, preview server Clippy and tests, app
Clippy without default features, and the catalogue and unsafe scripts. The rail drawing tests
passed, including the empty collapse row and fractional-scale preservation cases.

Purge integration and a human visual review of its frosted rail are pending. Linux and macOS
verification is left to CI.
