# Windows icon face

Sprawl draws Windows icon font code points in its WinUI interface. A toolkit application can
use those same code points with `mdshared_ui::gfx::Painter::system_icon`. The painter takes a
Rust `char`, a size and rectangle in logical pixels, and an RGB colour. Use
`Gfx::has_system_icon(code)` to choose between a font glyph and a stock `glyph` path. For
example, a search button can use `system_icon('\u{E721}', 16.0, rect, ink)` when available and
`icon(glyph::SEARCH, 16.0, cx, cy, ink)` otherwise.

`Gfx::system_icon_family()` reports which family the system font collection supplied. The
engine chooses Segoe Fluent Icons first and uses Segoe MDL2 Assets if the first cannot be
loaded. The choice is kept for the life of the engine. Each character is looked up directly in
that face's character map. NUL (`'\0'`) and an absent character draw nothing, so the caller
can choose a fallback.
The family is unavailable on Linux and macOS, and with `Gfx::with_fonts` so a fixed-font window
keeps its font boundary.

In `mdshared-text`, `TextEngine::{system_icon_family, has_system_icon, system_icon_mask_dev}`
provide the same lookup and the uncoloured mask for callers drawing in device pixels. The
engine uses the shared font context's named-family lookup and Swash's grid-fitted outline at
the nearest whole device pixel size. It rasterizes one glyph directly, since a single icon
does not need line layout or script fallback. It crops the mask to visible ink. The painter
places the ink box at the nearest whole-pixel position centred in the supplied rectangle. On
a half-pixel tie, an icon goes right or down. `Painter::text_ink_center` chooses left or up on
the same tie. The painter blends one coverage per pixel, as it does for a stock icon. The
rectangle and the painter's clip both apply. Ink that would overhang the rectangle is
rasterized at a smaller whole device size so it fits. Sizes rounding outside 1 to 256 device
pixels draw nothing.

The cache holds 512 entries and 512 KiB of coverage and clears as a whole when a new entry
would exceed either limit. Failed rasterizations each occupy one entry and no coverage bytes.
The cache is separate from `CacheStats`. Recolouring reuses the same warm mask. Moving an icon
reuses the mask while the snapped box keeps its size, since the box can affect the raster size
needed to fit. `TextEngine::clear_cache` and `Gfx::release_caches` release the masks.

## Sprawl's icon code points

The source survey covered `crates/sprawl/src/`, including XAML templates, Rust strings and
runtime glyph assignments. The pixel tests and specimen read the 45 private-use code points
directly from this note. The tests verify the count and order of this table. Verifying that
the table matches Sprawl's source requires the separate source survey.

| Code point | Where Sprawl uses it |
|---|---|
| U+E16F | Copy Name and Size in the file context menu (`ui.rs`) |
| U+E70D | Down chevrons in combo boxes, search filters, expanded tree and cleaner rows, and one sort direction (`combobox.xaml`, `look.rs`, `search_box.rs`, `tables.rs`, `cleaners.rs`, `cleanup.rs`) |
| U+E70E | Up chevrons for the other sort direction and the expanded cleanup details toggle (`tables.rs`, `cleanup.rs`) |
| U+E711 | Close History (`history.rs`) |
| U+E713 | General settings (`prefs.rs`) |
| U+E718 | Use a pinned search or pin the current search (`search_box.rs`) |
| U+E71A | Stop on the Scan button while scanning (`state.rs`) |
| U+E71E | Search settings (`prefs.rs`) |
| U+E721 | Scan, Scan This Folder, and the Search tab (`ui.rs`, `state.rs`) |
| U+E72C | Scan this folder again (`ui.rs`) |
| U+E72E | Reason a cleanup item cannot be ticked (`advisor.rs`, `cleaners.rs`) |
| U+E73E | Checked toggle menu items and successful cleanup or compression (`menu.rs`, `cleanup.rs`) |
| U+E74D | Delete actions, uninstallable rows, clear recent searches, and Cleaning settings (`ui.rs`, `tables.rs`, `search_box.rs`, `prefs.rs`) |
| U+E756 | Command Prompt Here (`ui.rs`) |
| U+E768 | Play through History (`history.rs`) |
| U+E769 | Pause History playback (`history.rs`) |
| U+E76C | Collapsed tree and cleaner rows (`tables.rs`, `cleaners.rs`) |
| U+E771 | Theme settings (`prefs.rs`) |
| U+E774 | Network wizard step (`prefs.rs`) |
| U+E77A | Unpin a saved search (`search_box.rs`) |
| U+E783 | Failed drive in the Search More panel (`search_more.rs`) |
| U+E790 | Treemap Tweaks, Map settings, and the Look wizard step (`ui.rs`, `prefs.rs`) |
| U+E7BA | Cleanup or compression warning, partial result, or no change (`cleanup.rs`) |
| U+E7BE | Welcome wizard step (`prefs.rs`) |
| U+E7C3 | File rows in the tree, file list and search (`tables.rs`, `search.rs`, `search_more.rs`) |
| U+E7C4 | Windows menu in the file context menu (`ui.rs`) |
| U+E7EF | Administrator rights needed for cleanup (`cleanup.rs`) |
| U+E7FC | Galaxy map mode (`ui.rs`) |
| U+E80A | Show on Treemap and the Map toggle in Search (`ui.rs`) |
| U+E80F | City map mode (`ui.rs`) |
| U+E81C | History panel, settings and wizard, recent searches, and saved drive status (`history.rs`, `ui.rs`, `prefs.rs`, `search_box.rs`, `search_more.rs`) |
| U+E823 | Waiting cleanup item or stale scan notice (`cleanup.rs`) |
| U+E894 | Clear button in the text box template (`textbox.xaml`) |
| U+E895 | Cleanup in progress or search result changed since the scan (`cleanup.rs`, `search.rs`) |
| U+E8A9 | Show in the Tree, Expand All, and More views (`ui.rs`) |
| U+E8B7 | Folders in the tree, search, welcome screen and theme preview, scan action in Search More, and Data settings (`tables.rs`, `search.rs`, `search_more.rs`, `welcome.rs`, `themepage.rs`, `prefs.rs`) |
| U+E8C8 | Copy Path (`ui.rs`) |
| U+E8E5 | Open (`ui.rs`) |
| U+E915 | Selected radio menu item (`menu.rs`) |
| U+E945 | AI settings and wizard, and the welcome screen's administrator notice (`prefs.rs`, `welcome.rs`) |
| U+E974 | Submenu chevron (`menu.rs`) |
| U+EC50 | Show in Explorer (`ui.rs`) |
| U+EDA2 | Drive in the tree, welcome screen and Search More, plus Scanning settings and wizard (`tables.rs`, `welcome.rs`, `search_more.rs`, `prefs.rs`) |
| U+F0E2 | Treemap mode (`ui.rs`) |
| U+F78D | Reveal button in the password box template (`passwordbox.xaml`) |

## Specimen and verification

Run `cargo test --release -p mdshared-ui system_icon_sheet -- --ignored --nocapture`. The sheet
test writes `target/specimen/system-icons-{light,dark}-{100,150}.png` at scales 1 and 1.5. Each
sheet has the 45 code points at 12, 16 and 20 logical px and a row of paired stock icons.

On Windows with Rust 1.99.1, the icon tests passed for all 45 code points in Segoe Fluent Icons.
They checked ink bounds, centring and single-channel coverage at all six size and scale
combinations. The font selection test exercised Segoe MDL2 Assets in an in-memory collection
containing only that installed family. All four sheets were inspected headlessly and were not
seen by a person. A Windows 10 desktop, Linux and macOS were not tested.

The review tests compared the stock blend against the frozen loop from `main` byte for byte.
They also checked painter offsets, narrow clips, subpixel boxes, whole-cache eviction at both
limits, remembered failures and cache release. Regenerating the four sheets during the review
produced the same SHA-256 hashes as the inspected sheets.

Formatting, all prescribed Clippy checks, the full-feature and host-only UI test runs, and
the preview-server tests passed. The filtered Windows workspace run had one failure,
`mdshared-md-render`'s `fixtures_match_the_goldens`, with the same page-size mismatch reproduced
on the unmodified base `66f29eca`. The workspace run excluded the registry-writing autostart
test, socket test modules and real DNS lookups. `check-catalogue.sh` and `check-unsafe.sh`
passed. `check-app-docs.sh` was not run because `jq` was unavailable.
