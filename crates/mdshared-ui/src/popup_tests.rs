//! Tests of the routing outcomes: inside, outside, the gap between a menu and its submenu, a
//! closed popup and points that are not numbers.

use std::time::{Duration, Instant};

use super::*;
use crate::colour_picker::{ConfirmationLayout, HexForm, Picker, confirmation_flyout};
use crate::dropdown::DROPDOWN_H;
use crate::gfx::{Gfx, Painter};
use crate::menu::{Item, Look};
use crate::submenu::{GAP, Node};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);
const BAD: [(f32, f32); 4] = [
    (f32::NAN, 120.0),
    (120.0, f32::NAN),
    (f32::INFINITY, 120.0),
    (120.0, f32::NEG_INFINITY),
];

fn painted(draw: impl FnOnce(&mut Painter)) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    draw(&mut Painter::new(&mut bmp, &mut gfx, 1.0));
}

/// A menu at (100, 100): One, a disabled Two, and Three after a separator.
fn menu() -> Menu<u8> {
    let items = vec![
        Item::new(1, "One"),
        Item::new(2, "Two").enabled(false),
        Item::new(3, "Three").sep(),
    ];
    let mut m = Menu::new(items, 100.0, 100.0, false);
    painted(|p| m.place_in(p, AREA));
    m
}

fn mid(r: Rect) -> (f32, f32) {
    (r.cx(), r.cy())
}

#[test]
fn a_menu_has_the_pointer_everywhere_on_it_and_nowhere_else() {
    let mut m = menu();
    let (x, y) = mid(m.row_rect(0));
    assert_eq!(m.route_pointer(x, y), PointerOutcome::new(true, true));
    assert_eq!(m.route_pointer(x, y), PointerOutcome::new(true, false));
    // A disabled row and the padding are the menu's too, though they light nothing.
    let (x, y) = mid(m.row_rect(1));
    assert_eq!(m.route_pointer(x, y), PointerOutcome::new(true, true));
    assert_eq!(m.hover, None);
    let r = m.rect();
    assert!(m.route_pointer(r.x, r.y).over);
    // Outside, the shadow included.
    for (x, y) in [
        (r.x - 1.0, r.cy()),
        (r.right(), r.cy()),
        (r.cx(), r.bottom() + 5.0),
        (0.0, 0.0),
    ] {
        assert!(!m.route_pointer(x, y).over, "{x} {y}");
    }
    // Leaving a lit row for outside is a change.
    let (x, y) = mid(m.row_rect(0));
    assert!(m.route_pointer(x, y).changed);
    assert_eq!(m.route_pointer(0.0, 0.0), PointerOutcome::new(false, true));
}

#[test]
fn route_pointer_lights_what_pointer_lights() {
    let (mut a, mut b) = (menu(), menu());
    let r = a.rect();
    let mut y = r.y - 10.0;
    while y < r.bottom() + 10.0 {
        let changed = a.pointer(r.cx(), y);
        assert_eq!(b.route_pointer(r.cx(), y).changed, changed);
        assert_eq!(a.hover, b.hover);
        y += 3.0;
    }
}

#[test]
fn a_menu_click_chooses_takes_or_dismisses() {
    let mut m = menu();
    let (x, y) = mid(m.row_rect(2));
    assert_eq!(m.click(x, y), Outcome::Chosen(3));
    let (x, y) = mid(m.row_rect(1));
    assert_eq!(m.click(x, y), Outcome::Changed);
    assert_eq!(m.click(x, y), Outcome::Nothing);
    assert_eq!(m.click(0.0, 0.0), Outcome::Outside);
    for (x, y) in BAD {
        assert_eq!(m.click(x, y), Outcome::Nothing);
    }
}

#[test]
fn nonsense_points_and_turns_do_nothing() {
    let mut m = menu();
    let (x, y) = mid(m.row_rect(0));
    assert!(m.route_pointer(x, y).changed);
    for (bx, by) in BAD {
        assert_eq!(m.route_pointer(bx, by), PointerOutcome::default());
        assert_eq!(m.route_wheel(bx, by, 10.0), PointerOutcome::default());
    }
    assert_eq!(m.hover, Some(0));
    assert_eq!(
        m.route_wheel(x, y, f32::NAN),
        PointerOutcome::new(true, false)
    );
    // A menu not yet placed is over nothing.
    let mut unplaced = Menu::new(vec![Item::new(1, "One")], 100.0, 100.0, false);
    assert!(!unplaced.route_pointer(100.0, 100.0).over);
}

#[test]
fn the_wheel_over_a_menu_is_its_own_even_when_it_cannot_move() {
    let mut m = menu();
    let (x, y) = mid(m.rect());
    assert_eq!(m.route_wheel(x, y, 30.0), PointerOutcome::new(true, false));
    assert_eq!(m.route_wheel(0.0, 0.0, 30.0), PointerOutcome::default());
    painted(|p| m.place_in(p, Rect::new(0.0, 0.0, 800.0, 60.0)));
    assert!(m.scrolls());
    let (x, y) = mid(m.rect());
    assert_eq!(m.route_wheel(x, y, 30.0), PointerOutcome::new(true, true));
}

#[test]
fn underneath_hides_the_hit_only_while_the_popup_has_the_point() {
    let over = PointerOutcome::new(true, false);
    assert_eq!(over.underneath(Some(4)), None);
    let closed = PointerOutcome::default();
    assert!(!closed.over && !closed.changed);
    assert_eq!(closed.underneath(Some(4)), Some(4));
    assert_eq!(closed.underneath(None::<u8>), None);
}

/// A cascade at (100, 100) in `look` with the submenu of its first row open, both placed.
fn open_cascade(look: Look) -> (Cascade<u8>, Instant) {
    let tree = vec![
        Node::submenu(Item::new(1, "More"), vec![Item::new(10, "Inner").into()]),
        Node::new(Item::new(2, "Two")),
    ];
    let now = Instant::now();
    let mut c = Cascade::at(tree, 100.0, 100.0)
        .with_look(look)
        .with_delay(Duration::ZERO);
    painted(|p| c.place_in(p, AREA));
    let (x, y) = mid(c.menu(0).unwrap().row_rect(0));
    assert!(c.route_pointer(x, y, now).over);
    c.tick(now);
    painted(|p| c.place_in(p, AREA));
    assert_eq!(c.depth(), 2);
    (c, now)
}

#[test]
fn the_gap_between_a_menu_and_its_submenu_is_the_cascades() {
    let (mut c, now) = open_cascade(Look::ROUNDED);
    let (a, b) = (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect());
    assert_eq!(b.x - a.right(), GAP);
    let y = a.y.max(b.y) + 10.0;
    for x in [a.cx(), a.right(), a.right() + GAP / 2.0, b.x, b.cx()] {
        assert!(c.route_pointer(x, y, now).over, "{x}");
        assert!(c.route_wheel(x, y, 10.0).over, "{x}");
    }
    // `contains` and a click are as they were: the gap is in no menu.
    assert!(!c.contains(a.right() + 1.0, y));
    assert_eq!(c.click(a.right() + 1.0, y), Outcome::Outside);
    // The strip is no taller than the two menus share.
    let below = a.bottom().min(b.bottom()) + 1.0;
    assert!(!c.route_pointer(a.right() + 1.0, below, now).over);
    assert!(!c.route_pointer(b.right() + 1.0, y, now).over);
    assert!(!c.route_wheel(0.0, 0.0, 10.0).over);
}

#[test]
fn a_cascades_pointer_gap_follows_its_revealing_submenu_and_disappears_when_hidden() {
    let (mut c, now) = open_cascade(Look::ROUNDED);
    let parent = c.menu(0).unwrap().rect();
    let child = c.menu(1).unwrap().rect();
    let x = parent.right() + GAP / 2.0;
    let bottom = child.bottom() - 1.0;
    assert!(c.route_pointer(x, bottom, now).over);
    for (opacity, has_gap) in [(0.5, true), (0.0, false)] {
        painted(|p| {
            c.menu_mut(1).unwrap().draw_in_theme_motion(
                p,
                &crate::theme::LIGHT,
                AREA,
                0.0,
                opacity,
            );
        });
        assert!(!c.route_pointer(x, bottom, now).over);
        assert_eq!(c.route_pointer(x, child.cy(), now).over, has_gap);
        assert_eq!(c.route_wheel(x, child.cy(), 10.0).over, has_gap);
    }
}

#[test]
fn a_flat_cascade_with_no_gap_and_nonsense_points_are_handled() {
    let (mut c, now) = open_cascade(Look::FLAT);
    let (a, b) = (c.menu(0).unwrap().rect(), c.menu(1).unwrap().rect());
    assert_eq!(a.right(), b.x);
    assert!(c.route_pointer(b.x, a.y.max(b.y) + 5.0, now).over);
    let lit: Vec<_> = (0..2).map(|k| c.menu(k).unwrap().hover).collect();
    for (x, y) in BAD {
        assert_eq!(c.route_pointer(x, y, now), PointerOutcome::default());
        assert_eq!(c.route_wheel(x, y, 5.0), PointerOutcome::default());
    }
    assert_eq!(
        lit,
        (0..2).map(|k| c.menu(k).unwrap().hover).collect::<Vec<_>>()
    );
}

#[test]
fn a_submenu_not_yet_placed_makes_no_gap() {
    let none = Rect::default();
    let a = Rect::new(100.0, -50.0, 180.0, 300.0);
    assert!(!between(a, none, 50.0, -10.0));
    assert!(!between(none, a, 50.0, -10.0));
}

#[test]
fn a_dropdown_has_the_pointer_only_on_its_open_list() {
    let field = Rect::new(40.0, 30.0, 160.0, DROPDOWN_H);
    let mut d = Dropdown::new([(1, "One"), (2, "Two")], 0);
    // Closed: over nothing, the field included.
    let (x, y) = mid(field);
    assert_eq!(d.route_pointer(x, y), PointerOutcome::default());
    assert_eq!(d.route_wheel(x, y, 10.0), PointerOutcome::default());
    d.open_menu(field);
    painted(|p| d.menu_mut().unwrap().place_in(p, AREA));
    let (x, y) = mid(d.menu().unwrap().row_rect(1));
    assert_eq!(d.route_pointer(x, y), PointerOutcome::new(true, true));
    assert_eq!(d.route_wheel(x, y, 10.0), PointerOutcome::new(true, false));
    assert!(!d.route_pointer(600.0, 500.0).over);
    for (x, y) in BAD {
        assert_eq!(d.route_pointer(x, y), PointerOutcome::default());
        assert_eq!(d.route_wheel(x, y, 10.0), PointerOutcome::default());
    }
    d.close();
    assert_eq!(d.route_pointer(x, y), PointerOutcome::default());
}

#[test]
fn a_flyout_has_the_pointer_on_its_card() {
    let anchor = Rect::new(40.0, 30.0, 60.0, 24.0);
    let mut f = Flyout::new(anchor, (100.0, 50.0));
    assert!(!f.route_pointer(0.0, 0.0).over, "not placed");
    let r = f.place_in(AREA);
    assert_eq!(
        f.route_pointer(r.cx(), r.cy()),
        PointerOutcome::new(true, false)
    );
    assert!(!f.route_pointer(anchor.cx(), anchor.cy()).over);
    assert!(!f.route_pointer(r.right(), r.cy()).over);
    for (x, y) in BAD {
        assert_eq!(f.route_pointer(x, y), PointerOutcome::default());
    }
}

#[test]
fn a_colour_popup_has_the_pointer_on_its_card_and_through_a_drag() {
    let mut f = confirmation_flyout(Rect::new(30.0, 20.0, 50.0, 30.0));
    let card = f.place_in(AREA);
    let layout = ConfirmationLayout::new(&f);
    let mut picker = Picker::new([1, 2, 3], HexForm::DEFAULT);
    let (x, y) = mid(layout.apply);
    assert_eq!(
        picker.route_pointer_with_confirmation(&layout, x, y),
        PointerOutcome::new(true, true)
    );
    assert!(
        !picker
            .route_pointer_with_confirmation(&layout, 700.0, 500.0)
            .over
    );
    for (x, y) in BAD {
        assert_eq!(
            picker.route_pointer_with_confirmation(&layout, x, y),
            PointerOutcome::default()
        );
    }
    // A drag begun on the square, or a button held, stays the popup's off the card.
    for at in [mid(layout.picker.square), mid(layout.cancel)] {
        let _ = picker.press_with_confirmation(&layout, at.0, at.1);
        let off = (card.right() + 50.0, card.bottom() + 50.0);
        assert!(
            picker
                .route_pointer_with_confirmation(&layout, off.0, off.1)
                .over
        );
        let _ = picker.release_with_confirmation(&layout, off.0, off.1);
        assert!(
            !picker
                .route_pointer_with_confirmation(&layout, off.0, off.1)
                .over
        );
    }
}

#[test]
fn combo_box_route_pointer_and_route_wheel_and_plain_menu_unchanged() {
    let field = Rect::new(40.0, 40.0, 180.0, crate::combo::HEIGHT);
    let mut c = ComboBox::new((0..60).map(|i| format!("Font {i}")));
    // Closed: over nothing.
    assert_eq!(
        c.route_pointer(field.cx(), field.cy()),
        PointerOutcome::default()
    );
    assert_eq!(
        c.route_wheel(field.cx(), field.cy(), 30.0),
        PointerOutcome::default()
    );
    c.open(field);
    painted(|p| c.menu_mut().unwrap().place_in(p, AREA));
    let (_, thumb) = c.menu().unwrap().scrollbar().expect("60 rows scroll");
    let (x, y) = (thumb.cx(), thumb.cy());
    // Over the bar: over true, no row lit.
    assert_eq!(c.route_pointer(x, y), PointerOutcome::new(true, true));
    assert_eq!(c.menu().unwrap().hover, None);
    // Wheel over the list scrolls it and is over; outside is not.
    assert_eq!(c.route_wheel(x, y, 40.0), PointerOutcome::new(true, true));
    assert_eq!(c.route_wheel(2.0, 2.0, 40.0), PointerOutcome::default());
    // Pressing the thumb holds `over: true` off the list, even after closing.
    let (_, thumb) = c.menu().unwrap().scrollbar().unwrap();
    let (tx, ty) = (thumb.cx(), thumb.cy());
    c.press(field, tx, ty);
    assert!(c.route_pointer(2.0, ty + 40.0).over);
    c.close();
    assert!(c.route_pointer(2.0, 2.0).over);
    c.release(2.0, 2.0);
    assert!(!c.route_pointer(2.0, 2.0).over);

    // A plain `Menu::new` that never opts into bar calls keeps its old `route_pointer`.
    let items = (0..40).map(|i| Item::new(i, format!("Item {i}"))).collect();
    let mut plain = Menu::new(items, 100.0, 40.0, false);
    painted(|p| plain.place_in(p, AREA));
    let (_, thumb) = plain.scrollbar().expect("plain tall menu scrolls");
    let out = plain.route_pointer(thumb.cx(), thumb.cy());
    assert!(out.over && out.changed);
    assert!(
        plain.hover.is_some(),
        "plain Menu::new still lights rows under the bar without bar opt-in"
    );
}
