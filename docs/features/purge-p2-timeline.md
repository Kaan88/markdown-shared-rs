# Purge P2 Timeline drawing

Purge wants the selected timeline column in its History card to use the accent-tinted fill of
its selected list rows. It also needs to know when an ellipsis was drawn so it can offer the
full title on hover. Its tile and chip helpers borrow the application's UI, so Purge already
draws them in a second pass.

## API

Build the usual `timeline::Look`, then pass either that look or
`look.selected_fill(Some(row_fill))` to `timeline::draw_timeline_with`. The builder returns
a `DrawLook` and accepts `None` for the palette's usual fill. The supplied colour also fills
the gap between the selected marker and its ring.

`draw_timeline_with(p, pal, &timeline, &layout, card, look, draw_point)` passes
`(painter, index, &parts, clip)` to the callback for each visible column, and returns
`Drawn { clip, parts }`. The callback's painter already has the strip clip applied.
To use Purge's second pass, pass an empty callback, apply `drawn.clip` with `Painter::clip`,
draw tiles and chips from `drawn.parts`, then restore the earlier clip. The returned clip
includes the strip's existing vertical room for the focus ring. Applying it under the same
outer clip also preserves the card's intersection with any surrounding viewport.

The `Parts::title_cut` flag in the callback and returned parts comes from the same elision
decision that draws the title, with the painter's font and scale. Match the hovered point
against the returned column indices and use this flag to decide whether to show the full title.
The flag describes width elision. The strip's clip also limits partially visible columns.
`Layout::parts` and the original `draw_timeline` callback supply geometry with the flag false.

`Look` still supports the existing two-field literal. The original draw call and the extended
call with the default fill draw the same pixels.

## Verification

The headless tests compare both default draw calls with the original renderer, check the
optional fill, compare actual title pixels with their expected elision, and compare in-callback
and deferred drawing under an outer clip. The tests exercise scales 1 and 1.5, with the clip
also tested at 1.25. The
`timeline_p2_sheet` test writes light and dark specimens at both scales.

On Windows with Rust 1.99.1, the release Timeline tests passed 84 with default features
and 89 with the CI UI features. The release workspace suite passed 5,022 tests.
Formatting, the workspace and feature-specific Clippy checks, the filtered UI, host and
preview server suites, the Windows example tests and host smoke run, and the catalogue and
unsafe checks passed.

Purge's live History card and physical input are unverified. The feature has not been seen by
a person. Linux and macOS are left to CI.
