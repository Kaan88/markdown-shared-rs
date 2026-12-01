use super::super::*;
use crate::gfx::Gfx;
use crate::submenu::Outcome;
use crate::theme::{DARK, LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 420.0, 420.0);
const TILE: Rgb = [0x0f, 0x6c, 0xbd];

fn rich_items() -> Vec<MarkedItem<u8>> {
    vec![
        Item::new(0, "Accounts").heading(),
        Item::new(1, "Robin Ashgrove")
            .two_line("robin@example.com")
            .lead(Lead::Tile {
                text: "RA".into(),
                fill: TILE,
            }),
        Item::new(2, "Support desk")
            .two_line("support@example.org")
            .lead(Lead::Round {
                text: "SD".into(),
                fill: [0xc2, 0x39, 0xb3],
            }),
        Item::new(3, "Tags").sep().heading(),
        Item::new(4, "Work").multi_check(true),
        Item::new(5, "Family").multi_check(false),
        Item::new(6, "Open").icon(crate::glyph::FOLDER).into(),
        Item::new(7, "Delete")
            .icon(crate::glyph::CLOSE)
            .hint("Del")
            .sep()
            .danger(),
    ]
}

fn placed(items: Vec<MarkedItem<u8>>) -> Menu<u8> {
    let mut menu = Menu::new_marked(items, 20.0, 10.0, false);
    let mut bmp = Bitmap::new(420, 420);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    menu.place_in(&mut p, AREA);
    menu
}

fn draw(menu: &mut Menu<u8>, pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(420, 420);
    let mut gfx = Gfx::new();
    {
        let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
        p.fill(AREA, pal.page);
        menu.draw_in(&mut p, pal, AREA);
    }
    bmp
}

fn at(b: &Bitmap, x: f32, y: f32) -> [u8; 3] {
    let o = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[o + 2], b.pixels[o + 1], b.pixels[o]]
}

/// Within a little of `want`: text is blended, and its exact pixels differ by system.
fn near(c: [u8; 3], want: [u8; 3]) -> bool {
    (0..3)
        .map(|i| (c[i] as i32 - want[i] as i32).abs())
        .sum::<i32>()
        < 40
}

fn count(b: &Bitmap, area: Rect, f: impl Fn([u8; 3]) -> bool) -> usize {
    let mut n = 0;
    for y in area.y as usize..area.bottom() as usize {
        for x in area.x as usize..area.right() as usize {
            if f(at(b, x as f32, y as f32)) {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn plain_marked_items_draw_exactly_as_a_plain_menu() {
    for pal in [&LIGHT, &DARK] {
        let items = || {
            vec![
                Item::new(0u8, "One").icon(crate::glyph::FOLDER),
                Item::new(1, "Two").checked(true).sep(),
                Item::new(2, "Three").hint("Ctrl+T"),
            ]
        };
        let mut plain = Menu::new(items(), 20.0, 10.0, false);
        let mut marked = Menu::new_marked(items().into_iter().map(Into::into), 20.0, 10.0, false);
        plain.hover = Some(1);
        marked.hover = Some(1);
        assert_eq!(draw(&mut plain, pal).pixels, draw(&mut marked, pal).pixels);
        assert!(marked.rich.is_empty());
    }
}

#[test]
fn rows_take_their_own_heights_and_span_says_where_each_is() {
    let menu = placed(rich_items());
    let look = menu.look();
    let heights: Vec<f32> = (0..8).map(|i| menu.row_rect(i).h).collect();
    assert_eq!(
        heights,
        [
            HEADING_H, TWO_LINE_H, TWO_LINE_H, HEADING_H, 32.0, 32.0, 32.0, 32.0
        ]
    );
    // A second way: each row's top is the one before it, its height and any separator.
    let mut y = menu.rect().y + look.pad;
    for i in 0..8 {
        if menu.items[i].separator_before {
            y += look.separator;
        }
        assert_eq!(menu.row_rect(i).y, y, "row {i}");
        let (off, h) = menu.span(i, &look);
        assert_eq!((menu.rect().y + off, h), (y, menu.row_rect(i).h), "row {i}");
        y += menu.row_rect(i).h;
    }
    assert_eq!(menu.rect().h, y + look.pad - menu.rect().y);
}

#[test]
fn a_heading_is_never_lit_never_chosen_and_the_keys_pass_it_by() {
    let mut menu = placed(rich_items());
    assert!(menu.is_heading(0) && menu.is_heading(3) && !menu.is_heading(1));
    let h = menu.row_rect(3);
    menu.pointer(h.cx(), h.cy());
    assert_eq!(menu.hover, None);
    assert_eq!(menu.click(h.cx(), h.cy()), Outcome::Nothing);
    assert!(!menu.highlight(0));
    // Down from the top goes to the first row that is not a heading, and from row 2 past the
    // heading to row 4.
    menu.step(true);
    assert_eq!(menu.hover, Some(1));
    menu.step(true);
    menu.step(true);
    assert_eq!(menu.hover, Some(4));
}

#[test]
fn a_heading_is_small_semibold_muted_text_from_the_menus_side() {
    for pal in [&LIGHT, &DARK] {
        let mut menu = placed(rich_items());
        let b = draw(&mut menu, pal);
        let r = menu.row_rect(0);
        let band = Rect::new(menu.rect().x, r.y, menu.rect().w, r.h);
        let ink = count(&b, band, |c| c != pal.popup);
        assert!(ink > 20, "no heading text");
        // The text starts HEADING_PAD from the menu's side, not at the label column.
        let before = Rect::new(menu.rect().x + 2.0, r.y, HEADING_PAD - 3.0, r.h);
        assert_eq!(count(&b, before, |c| c != pal.popup), 0);
        // No text pixel is darker (light) or brighter (dark) than the muted colour by much: it
        // is drawn in `muted`, not `text`.
        let lum = |c: [u8; 3]| c.iter().map(|&v| v as u32).sum::<u32>();
        let far = count(&b, band, |c| {
            if pal.dark {
                lum(c) > lum(pal.muted) + 30
            } else {
                lum(c) + 30 < lum(pal.muted)
            }
        });
        assert_eq!(far, 0, "a heading drawn in the text colour");
    }
}

#[test]
fn a_danger_row_draws_its_label_and_icon_in_the_error_ink() {
    for pal in [&LIGHT, &DARK] {
        let ink = crate::controls::field::error_ink(pal, false);
        let mut menu = placed(rich_items());
        assert!(menu.is_danger(7) && !menu.is_danger(6));
        let b = draw(&mut menu, pal);
        let r = menu.row_rect(7);
        assert!(count(&b, r, |c| near(c, ink)) > 10, "no error ink");
        let open = menu.row_rect(6);
        assert_eq!(count(&b, open, |c| near(c, ink)), 0);
        // Lit, it keeps its ink on the hover fill.
        menu.hover = Some(7);
        let lit = draw(&mut menu, pal);
        assert!(count(&lit, r, |c| c == pal.hover) > 100);
        assert!(count(&lit, r, |c| near(c, ink)) > 10);
    }
}

#[test]
fn a_two_line_row_draws_its_lead_its_label_and_a_muted_second_line() {
    for pal in [&LIGHT, &DARK] {
        let mut menu = placed(rich_items());
        let b = draw(&mut menu, pal);
        let r = menu.row_rect(1);
        // The tile's fill fills its square but for the rounded corners and the initials.
        let tile = Rect::new(r.x + 10.0, r.cy() - LEAD_SIZE / 2.0, LEAD_SIZE, LEAD_SIZE);
        assert_eq!(at(&b, tile.x + 4.0, tile.y + 16.0), TILE);
        assert_eq!(
            at(&b, tile.x + 0.5, tile.y + 0.5),
            pal.popup,
            "a square corner"
        );
        assert!(count(&b, tile, |c| c == [255, 255, 255]) > 5, "no initials");
        // A round lead leaves more of its corner empty than a tile does.
        let round = menu.row_rect(2);
        let rtile = Rect::new(round.x + 10.0, round.cy() - 16.0, LEAD_SIZE, LEAD_SIZE);
        assert_eq!(at(&b, rtile.x + 2.0, rtile.y + 2.0), pal.popup);
        assert_ne!(at(&b, tile.x + 2.0, tile.y + 6.0), pal.popup);
        assert_eq!(at(&b, rtile.x + 2.0, rtile.y + 6.0), pal.popup);
        // Two lines of text: ink above and below the row's middle, right of the lead.
        let text_x = tile.right() + 10.0;
        let top = Rect::new(text_x, r.y + 4.0, 150.0, r.h / 2.0 - 4.0);
        let bottom = Rect::new(text_x, r.cy() + 2.0, 150.0, r.h / 2.0 - 6.0);
        assert!(count(&b, top, |c| c != pal.popup) > 30);
        assert!(count(&b, bottom, |c| c != pal.popup) > 30);
    }
}

#[test]
fn a_long_second_line_widens_the_menu() {
    let short = placed(vec![Item::new(0, "A").two_line("b")]);
    let long =
        placed(vec![Item::new(0, "A").two_line(
            "a second line far longer than the label and the least width",
        )]);
    assert!(long.rect().w > short.rect().w + 50.0);
    let heading = placed(vec![
        Item::new(0, "A HEADING WIDER THAN THE LEAST WIDTH OF A MENU").heading(),
    ]);
    assert!(heading.rect().w > 200.0);
}

#[test]
fn a_multi_check_row_turns_over_and_keeps_the_menu_open() {
    let mut menu = placed(rich_items());
    assert!(menu.stays_open(4) && menu.stays_open(5) && !menu.stays_open(6));
    let work = menu.row_rect(4);
    assert_eq!(menu.click(work.cx(), work.cy()), Outcome::Chosen(4));
    assert!(!menu.items[4].checked);
    assert!(menu.keeps_open());
    assert_eq!(menu.click(work.cx(), work.cy()), Outcome::Chosen(4));
    assert!(menu.items[4].checked);
    // By key: Enter on the lit row.
    menu.highlight(5);
    assert_eq!(menu.activate(), Some((5, true)));
    assert!(menu.items[5].checked);
    // An ordinary row is chosen as always and closes the menu.
    let open = menu.row_rect(6);
    assert_eq!(menu.click(open.cx(), open.cy()), Outcome::Chosen(6));
    assert!(!menu.keeps_open());
    assert!(!menu.items[6].checked);
    menu.highlight(6);
    assert_eq!(menu.activate(), Some((6, false)));
}

#[test]
fn questions_past_the_last_row_and_with_no_lit_row_answer_no() {
    let mut menu = placed(rich_items());
    for i in [8, 100, usize::MAX] {
        assert!(!menu.is_danger(i) && !menu.is_heading(i) && !menu.stays_open(i));
        assert_eq!(menu.row_rect(i), Rect::default());
    }
    menu.hover = None;
    assert_eq!(menu.activate(), None);
    assert!(!menu.keeps_open());
    // Items replaced by fewer while open: nothing stale is chosen or turned over.
    menu.hover = Some(5);
    menu.items.truncate(2);
    assert_eq!(menu.activate(), None);
    assert!(!menu.stays_open(5));
    // An empty menu, a lead with no text and nonsense areas draw without panicking.
    let mut empty = Menu::new_marked(Vec::<MarkedItem<u8>>::new(), 0.0, 0.0, false);
    draw(&mut empty, &LIGHT);
    let mut blank = placed(vec![Item::new(0, "").two_line("").lead(Lead::Icon {
        glyph: "",
        fill: TILE,
    })]);
    draw(&mut blank, &DARK);
    let mut bmp = Bitmap::new(50, 50);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    for area in [
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, f32::INFINITY, 10.0),
    ] {
        let mut m = Menu::new_marked(rich_items(), 0.0, 0.0, false);
        m.draw_in(&mut p, &LIGHT, area);
    }
}

#[test]
fn a_tall_menu_of_mixed_rows_scrolls_the_lit_row_into_view() {
    let items: Vec<MarkedItem<u8>> = (0..20)
        .map(|i| {
            if i % 3 == 0 {
                Item::new(i, format!("Heading {i}")).heading()
            } else {
                Item::new(i, format!("Row {i}")).two_line("detail")
            }
        })
        .collect();
    let mut menu = Menu::new_marked(items, 10.0, 10.0, false);
    let mut bmp = Bitmap::new(300, 300);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    let area = Rect::new(0.0, 0.0, 300.0, 300.0);
    menu.place_in(&mut p, area);
    assert!(menu.scrolls());
    menu.highlight(19);
    menu.place_in(&mut p, area);
    let r = menu.row_rect(19);
    assert!(r.y >= menu.rect().y && r.bottom() <= menu.rect().bottom() + 0.5);
}

/// Headings, two-line rows with leads, multi-check rows and a danger row, light and dark, at
/// scale 1 and 1.5: `cargo test -p mdshared-ui menu_rows_sheet -- --ignored`, PNGs in
/// `target/specimen/`.
#[test]
#[ignore]
fn menu_rows_sheet() {
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).expect("the specimen folder");
    for (pal, theme) in [(&LIGHT, "light"), (&DARK, "dark")] {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut b = Bitmap::new((360.0 * scale) as u32, (420.0 * scale) as u32);
            let mut gfx = Gfx::new();
            let mut p = Painter::new(&mut b, &mut gfx, scale);
            let area = Rect::new(0.0, 0.0, 360.0, 420.0);
            p.fill(area, pal.page);
            let mut menu = Menu::new_marked(rich_items(), 20.0, 12.0, false);
            menu.hover = Some(1);
            menu.draw_in(&mut p, pal, area);
            b.write_png(&out.join(format!("menu-rows-{theme}{suffix}.png")))
                .expect("the sheet");
        }
    }
}

#[test]
fn a_checked_two_line_row_keeps_its_mark_clear_of_its_text() {
    let long = "a.very.long.address.that.must.be.cut@example.org";
    for detail in ["robin@example.com", long] {
        let mut menu = placed(vec![
            Item::new(0, "Robin Ashgrove")
                .checked(true)
                .two_line(detail),
        ]);
        let b = draw(&mut menu, &LIGHT);
        let r = menu.row_rect(0);
        let mark = Rect::new(r.right() - 24.0, r.y, 24.0, r.h);
        assert!(count(&b, mark, |c| c != LIGHT.popup) > 3, "no mark");
        // Unchecked, the same menu draws nothing in the mark's room: no text reaches it.
        menu.items[0].checked = false;
        let bare = draw(&mut menu, &LIGHT);
        assert_eq!(
            count(&bare, mark, |c| c != LIGHT.popup),
            0,
            "text in the mark's room"
        );
    }
}

#[test]
fn under_high_contrast_a_lit_danger_row_reads_on_the_accent() {
    let mut menu = placed(rich_items());
    menu.set_high_contrast(true);
    menu.hover = Some(7);
    let b = draw(&mut menu, &LIGHT);
    let r = menu.row_rect(7);
    assert!(count(&b, r, |c| c == LIGHT.accent) > 100);
    let ink = crate::controls::field::error_ink(&LIGHT, true);
    assert_eq!(count(&b, r, |c| near(c, ink)), 0);
}

#[test]
fn an_access_key_lights_a_multi_check_row_and_activate_turns_it() {
    let mut menu = Menu::new_marked(
        vec![Item::new(0u8, "&Work").multi_check(false)],
        0.0,
        0.0,
        false,
    )
    .access_keys(true);
    assert_eq!(menu.access_key('w'), Some(0));
    assert!(!menu.items[0].checked);
    assert_eq!(menu.activate(), Some((0, true)));
    assert!(menu.items[0].checked);
}
