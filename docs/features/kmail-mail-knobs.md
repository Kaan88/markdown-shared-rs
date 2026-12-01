# K-mail: rows of their own heights, split-button corners, a 72 px dialog footer, and the menu knobs of a mail client

Twelve asks from mdmail's (formerly Barbican's) mail list, account switcher and tag flyout. Every
one is off until it is set: an application that moves its pin and sets none draws and lays out as
before, pinned by a pixel hash taken on the commit before (`kmail_pin_tests`: plain, marked, rich
and flat menus, the four button kinds with and without an icon, split buttons and two dialog cards,
with every label empty so that only shapes are hashed, light and dark at 1 and 1.5). No signature
changed, no dependency was added. The new public enums (`ChipTone`, `FilterKey`) are
`non_exhaustive`, and so is the new struct `button::Corners`; `menu::Lead` already was, so
`Lead::Dot` is a new variant, not a break.

| # | Ask | API |
|---|---|---|
| 1 | Rows of variable height in the list, with hit-test, scroll and `index_after` | `sections::Sections::from_heights(view, heights)` and `set_heights_by(f)`. **Deviation:** `rows::Rows` has public fields that applications build by literal, so it cannot gain a `row_h(i)`; `Sections` already measured each row (`set_height`), so the mail list is a one-group `Sections`, and all its questions (`rect`, `entry_at`, `visible`, `thumb`, `nav`, `reveal`, `index_after`) count each row at its own height. Tested against a plain second computation at 76 and 78 px |
| 2 | A one-line menu row with a lead tile, 32 px | `Item::inline_lead(lead, size)` / `MarkedItem::inline_lead`: the lead (any `Lead`) is `size` px square, centred in the icon's column, in place of the icon, the row staying `Look::row` high. `MarkedItem::lead` alone still draws nothing on a one-line row, as before. Text and glyph of a tile scale with its side, and at the toolkit's 32 they are as before |
| 3 | Split-button corners | `button::Corners` (`ALL`, `LEFT`, `RIGHT`, `NONE`, `new(left, right)`), `button::draw_corners`, `button::draw_with_icon_corners`. **Deviation:** `Corners` is `non_exhaustive`, so it is built with `new` or a constant, not a literal. The focus ring and default mark keep a whole button's outline |
| 4 | Dialog footer 72, not 71 | `overlay::draw_dialog_card_footer(p, pal, r, radius, soft, footer_h)` with `DIALOG_FOOTER_H` (71, what `draw_dialog_card_with` now calls it with) and `DIALOG_FOOTER_TALL` (72). The footer rectangle returned is `footer_h` high; a height that is not finite is 71, and one is held to the corner radius plus 2 px at least (so the footer stays inside the rounded card) and 1000 at most |
| 5 | `Menu::row_gap(px)` | Between rows, none above the first, not hit by the pointer; a separator takes the gap's place. Two-line rows 2 px apart give a pitch of 54. Held to 0..=32 |
| 6 | `Item::current()` | The row filled as a lit one is, an accent bar 3 px wide at its left, and no check mark |
| 7 | `Item::hint_pill()` | The hint in a quiet pill (18 px high, 11.5 px text) at the right; the menu keeps the width it had |
| 8 | `Item::chip(text, tone)` | A chip (16 px high, 11 px semibold) in the detail line, after the detail, tinted from the severity's ink (`ChipTone::{Neutral, Info, Success, Warning, Error}`); it makes the row two lines high, and widens the menu to hold it; it is left out when it does not fit |
| 9 | `Item::checked(bool)` on any row kind | `Item::checked` existed and `Item::two_line(..)` returned a `MarkedItem` that had no `checked`; `MarkedItem::checked(on)` is that, on a row of any kind but a heading (a heading never shows one) |
| 10 | A filter in a menu's header | `Menu::with_filter(placeholder)`, a `FramedField` 44 px (`FILTER_H`) above the rows that does not scroll. A row stays while its label (as drawn, without the access mark) has every word of the query in any case; headings and separators go while there is a query; the menu keeps its width. `Menu::filter_key(&key, mods, typed, repeat) -> FilterKey`: typing edits (`Edited`); Down lights the first row on show, Up from it returns to the field; Escape empties the query (`Cleared`), and with nothing to empty is `Unused`, so the application closes the menu; Enter lights the top match and is `Unused`, so the application's own Enter chooses it; text typed with a row lit goes back to the field. `query`, `set_query`, `filter_focused` (no row is lit), `filter_rect`, `filter_field_mut` (for the pointer and the clipboard), `is_shown`. `step`, `highlight`, `chosen` and `access_key` pass over hidden rows |
| 11 | multi_check columns 21, 40, 52 | `Menu::columns(check_x, lead_x, label_x)`, in px from the row's left (the toolkit's own with marks and icons are 18, 38 and 56, and given by hand they draw the same pixels). It applies to one-line rows; two-line rows and headings lay themselves out |
| 12 | `Lead::Dot(Rgb)` | A filled circle as wide as its lead's square up to 12 px. Use it with `inline_lead(Lead::Dot(c), 12.0)`. `Lead` was already `non_exhaustive`, so a variant is no break |

Deliberately not here: a caret that blinks in the filter (it is drawn on), fuzzy matching, a photo in
a lead, a chip or a pill
on a heading, and a gap in a cascade's menus other than those the application built with `row_gap`.

Verified (Windows, release): the pin; geometry, keys, hits and pixels for each knob in light and dark,
`Sections` against a plain way of counting, the corners and the footer at 1 and 1.5. The sheets
(`cargo test -p mdshared-ui kmail_sheets -- --ignored`, `target/specimen/kmail-{accounts,tags,list,send}-*.png`:
the account switcher, the tag flyout with a filter and dots, a mail list, and a Send dialog with a
split Send button) were looked at by the agent that wrote them, not by a person. Not run on Linux or macOS
beyond CI; not run in an application.
