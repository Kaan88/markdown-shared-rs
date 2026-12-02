# K-files and K-shadow: a Files list, a property panel, a muted icon, and one scale for every shadow

Six asks from mdmail's (formerly Barbican's) Files list and grid, and from the owner, who wants lighter
shadows everywhere. Every one is off until it is set: an application that moves its pin and sets none draws
and lays out as before, pinned by a pixel hash taken on d838cf6, the commit before the batches
(`kfiles_pin_tests`: a table header with each sort mark and a hot edge, rows in both selected looks, a property
grid, subtle buttons with icons, and a menu, a soft menu, two dialog cards, a toast, a tip and a flyout card with
their shadows; every label empty so only shapes are hashed; light and dark at 1 and 1.5). No signature
changed and no dependency was added. The new public enums (`HeaderEdges`, `SortMark`, `IconTint`) and the new
struct `HeaderStyle` are `non_exhaustive`; no variant was added to an existing enum.

| # | Ask | API |
|---|---|---|
| 1 | Column hairlines the header's whole height | `table::HeaderStyle::new().edges(HeaderEdges::Full)` with `table::draw_header_styled(p, pal, table, header, hot, pressed, style)`. `draw_header` is that with `HeaderStyle::new()`. The hairline under the pointer is still the 3 px accent. `Inset` (7 px short) is the default |
| 2 | A 12 px chevron as the sort mark | `HeaderStyle::sort_mark(SortMark::Chevron)`: `glyph::UP` ascending, `glyph::DOWN` descending, 12 px, in the muted colour, where the `SORT` glyphs were |
| 3 | A corner radius on the row fill | `table::draw_row_fill_rounded(p, pal, row, state, selection, radius)`. **Deviation:** not a `Selection::Rounded(5.0)` variant: `Selection` derives `Eq` and `Hash`, which an `f32` would take away. A radius of 0, negative or not a number is `draw_row_fill`, square; the radius is held to half the row's shorter side. The `Marked` accent bar stays the square 3 px bar inset 7 px, so it stays inside a radius up to 7 |
| 4 | A property grid with a fixed label column, a gap and a row pitch | `PropGrid::with_columns(label_w, gap)` (96 and 12 for the Files panel; `columns()`), `PropGrid::with_row_pitch(px)` (24; `row_pitch()`). The label column is `label_w`, held to the grid's width, and a longer label is elided; the pitch is top to top for one-line rows, so the gap below a row is the pitch less one line of text (never below 0), and a taller row keeps that gap. A heading keeps its own spacing (12 above and below) unless the gap is above 12. `PropGrid` has private fields, so it gained two; the default grid is as it was |
| 5 | A muted icon on subtle buttons | `button::IconTint::{Ink, Muted}`, `button::draw_with_icon_tint(p, pal, r, icon, label, kind, look, tint)`, `icon_button::draw_tinted(p, pal, r, icon, look, tint)`. Muted is the palette's `muted` for the icon of a live subtle button in every state; the label stays `text`. Other kinds and disabled buttons ignore it (they are the same pixels as without) |
| 6 | K-shadow: one scale for every shadow | `gfx::set_shadow_scale(k)`, `gfx::shadow_scale()`; `shadow::Shadow::restyle()` on Linux |

## K-shadow: the mechanism

`set_shadow_scale(k)` holds `k` to 0..=1 (a number that is not finite is 1) and stores it in a process-wide
atomic. `Painter::shadow_with` and `Painter::soft_shadow` multiply their strength by it (since
[shadow-scale-exact.md](shadow-scale-exact.md), `shadow_with` instead scales the shadow its strength draws), and every shadow in
the toolkit is drawn by one of them: toast and tip frames
(`shadow_under_frame` calls `shadow_with`), the dialog card (`draw_dialog_card`, `draw_dialog_card_with`, in both
the classic and the soft shadow), a menu, a dropdown, a combo list, a submenu and a joined menu's control
(through `menu::Look`), the palette's card, the settings form's card and its dropdown, the flyout and colour
picker's card, a text field's edit menu, and the shadow of a client-drawn window (`shadow::peak`, which feeds
both the KWin tiles and the client margin). 1, the default, multiplies by 1.0 and so draws the same bytes; 0 draws
nothing. How far a shadow reaches never depends on the scale, so no bounds changed.

Why not a field. A `Palette` (`theme::Palette`) is built by literal by every application, so it cannot gain a
field, and `Painter::shadow(r, radius, dark)` and its callers take no settings that could carry one. A parameter
would be a signature change in a dozen public functions. The scale is the user's taste for the whole window, like the
theme, and a process has one theme: a setting every shadow reads at draw time reaches shadows an application does
not draw itself (a text field's edit menu, the palette). It composes with (for `soft_shadow`, multiplies) the strength
`menu::Look::shadow_strength` and `appearance::Appearance::shadow` already set. In test builds the value is kept
per thread, so the tests, which run on threads of their own, cannot disturb each other's pixels.

The application sets it, redraws, and on Linux calls `Shadow::restyle()` to render the window's tiles again
(the tiles are otherwise rendered on a change of scale or focus).

Deliberately not here: the shadow Windows draws round an undecorated window (DWM's, which has no scale; it stays
at full strength, and turning it off would mean creating the window without it, which also changes how it
snaps), a scale above 1 (use `Look::shadow_strength`), a scale for one kind of widget, and a settings line for it.

## Verified

Windows, release: the pin; each knob's geometry and pixels in light and dark (the header's hairlines, the
chevron, the rounded fill and its corners at 1 and 1.5, the grid's columns and pitch, the icon's colour and that
only the icon changed, and every widget's shadow summed outside its card at scale 1, 0.5 and 0, plus the tiles
of the window shadow). The sheets
(`KFILES_SPECIMENS=<dir> cargo test -p mdshared-ui kfiles_sheets -- --ignored`: a Files table before and after,
a Files grid, the property panel, subtle buttons with both tints, and a toast, a menu and a dialog at scale 1, 0.5
and 0, light and dark, at 100 % and 150 %) were looked at by the agent that wrote them, not by a person. `Shadow::restyle`
is compiled for Linux only through CI, not run; the shadow of a Linux window at a scale below 1 was not
seen. Not run on macOS beyond CI; not run in an application.
