# A wider menu and an InfoBar's own glyph (`Menu::max_width`, `InfoBar::icon`, 2026-12-01, Barbican K-mw and K-ibi)

Two small opt-in asks from Barbican.

- **`Menu::max_width(w)`** / `set_max_width` / `max_width_limit`: a menu's rows may widen it past
  `MAX_WIDTH` (420 px, now public) up to `w` (Barbican's From menu is 440). The area still
  narrows it; it only widens (NaN, infinity and widths under 420 are
  `MAX_WIDTH`); over `MAX_WIDTH_LIMIT` (2000) is
  held there. A menu not given one is placed as before.
- **`InfoBar::icon(glyph)`** and `glyph()`: the bar draws its own glyph (`glyph::GLOBE`, or the
  application's own clip or spelling path) in the severity's place and ink; an empty path is the severity's glyph. The
  severity still chooses every colour.

Deliberately not here: a glyph in another colour than the severity's ink; a menu narrower than
its rows (use the area); the limit for the menus inside a cascade, a drop-down or a combo box.

Run on Windows: `cargo test -p mdshared-ui --lib -- menu infobar` (two new tests: the width
cap only when asked, a short menu not widened, the area still narrowing, nonsense limits; the
own glyph changing only the glyph's square, in the severity's ink, light and dark). No new sheet:
the menu's look is the old one wider, and the glyph is drawn as the severity's was; not seen by a
person. The CI commands are in the commit.
