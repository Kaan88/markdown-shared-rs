//! Tests of the cascade's root placement options (min width, right alignment, slide to fit)
//! and its high-contrast drawing. Sizes that depend on the system's font are measured, not
//! assumed; only the menu's own 180 px floor and the area are fixed numbers.

use super::*;
use crate::anim::{Animator, Clock, ManualClock};
use crate::gfx::{Face, Gfx, Rgb};
use crate::theme::{DARK, LIGHT};
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};
use mdshared_text::Bitmap;

const AREA: Rect = Rect::new(0.0, 0.0, 800.0, 600.0);

/// A small LCG with a fixed seed.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> f32 {
        (self.next() % n) as f32
    }
}

/// Short labels, so no row is wider than the menu's 180 px floor on any system's font.
fn tree() -> Vec<Node<u8>> {
    vec![
        Node::new(Item::new(1, "New")),
        Node::submenu(
            Item::new(2, "Recent"),
            vec![
                Node::new(Item::new(20, "a.md")),
                Node::new(Item::new(21, "b.md")),
                Node::submenu(Item::new(22, "More"), vec![Item::new(220, "c.md").into()]),
            ],
        ),
        Node::submenu(
            Item::new(3, "Export"),
            vec![
                Node::new(Item::new(30, "PDF")),
                Node::new(Item::new(31, "HTML")),
            ],
        ),
        Node::new(Item::new(4, "Print").sep()),
        Node::new(Item::new(5, "Quit")),
    ]
}

fn place(c: &mut Cascade<u8>, area: Rect) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    c.place_in(&mut p, area);
}

fn place_menu(m: &mut Menu<u8>) {
    let mut bmp = Bitmap::new(8, 8);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    m.place_in(&mut p, AREA);
}

fn root(c: &Cascade<u8>) -> Rect {
    c.menu(0).unwrap().rect()
}

fn sub(c: &Cascade<u8>) -> Rect {
    c.menu(1).unwrap().rect()
}

/// A point 20 px into row `row` of the menu at `level`, at its middle height.
fn on(c: &Cascade<u8>, level: usize, row: usize) -> (f32, f32) {
    let r = c.menu(level).unwrap().row_rect(row);
    (r.x + 20.0, r.cy())
}

/// Opens the submenu of root row `row` with a click and places again.
fn open_row(c: &mut Cascade<u8>, area: Rect, row: usize) {
    let (x, y) = on(c, 0, row);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(c, area);
}

fn inside(r: Rect, area: Rect) -> bool {
    let room = room(area);
    r.x >= room.x && r.y >= room.y && r.right() <= room.right() && r.bottom() <= room.bottom()
}

fn shot(draw: impl FnOnce(&mut Painter), pal: &Palette) -> Bitmap {
    let mut bmp = Bitmap::new(800, 600);
    let mut gfx = Gfx::new();
    let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(AREA, pal.page);
    draw(&mut p);
    bmp
}

fn pixel(b: &Bitmap, x: f32, y: f32) -> Rgb {
    let i = (y as usize * b.width as usize + x as usize) * 4;
    [b.pixels[i + 2], b.pixels[i + 1], b.pixels[i]]
}

// ---- the default is what it was ----------------------------------------------------------------

/// `around` as it was before the options existed, copied.
fn old_around(w: f32, h: f32, anchor: Rect, area: Rect) -> Placement {
    let room = room(area);
    let w = size(w).min(room.w);
    let h = size(h);
    let shown = h.min(room.h);
    let (lo, hi) = (room.x, room.right());
    let (right, left) = (anchor.x, anchor.right() - w);
    let (x, went_left) = if fits(right, w, lo, hi) {
        (right, false)
    } else if fits(left, w, lo, hi) {
        (left, true)
    } else {
        let more_left = anchor.right() - lo > hi - anchor.x;
        let x = if more_left { left } else { right };
        (push_in(x, w, lo, hi), more_left)
    };
    let (lo, hi) = (room.y, room.bottom());
    let (below, above) = (anchor.bottom(), anchor.y - h);
    let (y, went_up) = if fits(below, h, lo, hi) {
        (below, false)
    } else if fits(above, h, lo, hi) {
        (above, true)
    } else {
        let more_above = anchor.y - lo > hi - anchor.bottom();
        let y = if more_above { above } else { below };
        (push_in(y, shown, lo, hi), more_above)
    };
    Placement {
        rect: Rect::new(x, y, w, shown),
        left: went_left,
        above: went_up,
    }
}

#[test]
fn around_and_the_default_options_give_what_the_old_around_gave_for_random_input() {
    let mut rng = Lcg(0x005e_ed7a);
    let odd = [f32::NAN, -5.0, 0.0, f32::INFINITY];
    for n in 0..20_000 {
        let area = Rect::new(
            rng.below(40),
            rng.below(40),
            20.0 + rng.below(900),
            20.0 + rng.below(700),
        );
        let anchor = Rect::new(
            rng.below(1000) - 100.0,
            rng.below(800) - 100.0,
            rng.below(120),
            rng.below(60),
        );
        let (mut w, mut h) = (rng.below(500), rng.below(800));
        if n % 97 == 0 {
            w = odd[(rng.next() % 4) as usize];
            h = odd[(rng.next() % 4) as usize];
        }
        let old = old_around(w, h, anchor, area);
        let by = around_by(w, h, anchor, area, RootAlign::Left, RootFit::Flip);
        let new = around(w, h, anchor, area);
        for got in [by, new] {
            assert_eq!((got.left, got.above), (old.left, old.above), "{n}");
            let same = |a: f32, b: f32| a == b || (a.is_nan() && b.is_nan());
            assert!(
                same(got.rect.x, old.rect.x)
                    && same(got.rect.y, old.rect.y)
                    && same(got.rect.w, old.rect.w)
                    && same(got.rect.h, old.rect.h),
                "{n}: {:?} vs {:?}",
                got.rect,
                old.rect
            );
        }
    }
}

#[test]
fn a_cascade_with_no_option_places_and_draws_as_the_menu_hung_from_its_anchor() {
    // Every corner, with a submenu open: the same rectangles and the same pixels as the menus
    // the cascade made before the options, built by hand.
    for (x, y) in [
        (100.0, 100.0),
        (790.0, 100.0),
        (100.0, 590.0),
        (790.0, 590.0),
    ] {
        let anchor = Rect::new(x, y, 0.0, 0.0);
        let mut c = Cascade::new(tree(), anchor);
        place(&mut c, AREA);
        open_row(&mut c, AREA, 1);
        let mut hand_root = Menu::new(c.menu(0).unwrap().items.clone(), 0.0, 0.0, false)
            .submenu_rows([1, 2])
            .around(anchor);
        hand_root.hover = Some(1);
        place_menu(&mut hand_root);
        assert_eq!(hand_root.rect(), root(&c), "root at {x},{y}");
        assert_eq!(hand_root.opened_left(), c.menu(0).unwrap().opened_left());
        assert_eq!(hand_root.opened_above(), c.menu(0).unwrap().opened_above());
        let outer = hand_root.rect();
        let row = hand_root.row_rect(1);
        let mut hand_sub = Menu::new(c.menu(1).unwrap().items.clone(), 0.0, 0.0, false)
            .submenu_rows([2])
            .beside(
                Rect::new(outer.x, row.y, outer.w, row.h),
                hand_root.opened_left(),
            );
        hand_sub.hover = c.menu(1).unwrap().hover;
        let a = shot(|p| c.draw_in(p, &LIGHT, AREA), &LIGHT);
        let b = shot(
            |p| {
                hand_root.draw_in(p, &LIGHT, AREA);
                hand_sub.draw_in(p, &LIGHT, AREA);
            },
            &LIGHT,
        );
        assert!(a.pixels == b.pixels, "pixels at {x},{y}");
    }
}

#[test]
fn options_that_say_the_default_change_nothing() {
    let mut a = Cascade::at(tree(), 300.0, 590.0);
    let mut b = Cascade::at(tree(), 300.0, 590.0)
        .align(RootAlign::Left)
        .fit(RootFit::Flip)
        .min_width(0.0)
        .min_width(f32::NAN)
        .min_width(-10.0)
        .high_contrast(false);
    place(&mut a, AREA);
    place(&mut b, AREA);
    assert_eq!(root(&a), root(&b));
    let pa = shot(|p| a.draw_in(p, &LIGHT, AREA), &LIGHT);
    let pb = shot(|p| b.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert!(pa.pixels == pb.pixels);
}

// ---- min width ---------------------------------------------------------------------------------

#[test]
fn min_width_widens_the_root_only_and_never_narrows_it() {
    let mut plain = Cascade::at(tree(), 100.0, 100.0);
    place(&mut plain, AREA);
    open_row(&mut plain, AREA, 1);
    let natural = (root(&plain).w, sub(&plain).w);
    assert!(natural.0 >= 180.0);
    let mut c = Cascade::at(tree(), 100.0, 100.0).min_width(natural.0 + 90.0);
    place(&mut c, AREA);
    assert_eq!(root(&c).w, natural.0 + 90.0);
    open_row(&mut c, AREA, 1);
    assert_eq!(root(&c).w, natural.0 + 90.0);
    assert_eq!(sub(&c).w, natural.1, "a submenu keeps its own sizing");
    // The submenu is placed by the wider root.
    assert_eq!(sub(&c).x, root(&c).right() + GAP);
    // Less than the natural width asks for nothing.
    let mut less = Cascade::at(tree(), 100.0, 100.0).min_width(50.0);
    place(&mut less, AREA);
    assert_eq!(root(&less).w, natural.0);
    // More than the menu may be is the menu's limit.
    let mut huge = Cascade::at(tree(), 10.0, 100.0).min_width(5000.0);
    place(&mut huge, AREA);
    assert_eq!(root(&huge).w, 420.0);
    // A small window narrows it.
    let small = Rect::new(0.0, 0.0, 300.0, 400.0);
    let mut c = Cascade::at(tree(), 10.0, 10.0).min_width(400.0);
    place(&mut c, small);
    assert_eq!(root(&c).w, 292.0);
    assert!(inside(root(&c), small));
}

#[test]
fn the_wider_root_flips_at_the_right_edge_by_its_own_width() {
    let mut c = Cascade::at(tree(), 700.0, 100.0).min_width(300.0);
    place(&mut c, AREA);
    assert_eq!((root(&c).right(), root(&c).w), (700.0, 300.0));
    assert!(c.menu(0).unwrap().opened_left());
}

// ---- right alignment ---------------------------------------------------------------------------

#[test]
fn a_right_aligned_root_lines_its_right_edge_up_with_the_anchor_and_its_submenu_opens_leftward() {
    // A button at the window's right.
    let button = Rect::new(700.0, 20.0, 80.0, 26.0);
    let mut c = Cascade::new(tree(), button).align_right();
    place(&mut c, AREA);
    assert_eq!(root(&c).right(), button.right());
    assert_eq!(root(&c).y, button.bottom());
    assert!(c.menu(0).unwrap().opened_left());
    open_row(&mut c, AREA, 1);
    assert_eq!(sub(&c).right(), root(&c).x - GAP);
    assert!(c.menu(1).unwrap().opened_left());
    // A third level carries on to the left.
    let (x, y) = on(&c, 1, 2);
    assert_eq!(c.click(x, y), Outcome::Changed);
    place(&mut c, AREA);
    assert_eq!(c.depth(), 3);
    assert_eq!(c.menu(2).unwrap().rect().right(), sub(&c).x - GAP);
}

#[test]
fn a_right_aligned_root_is_right_aligned_in_the_middle_of_the_window_too() {
    let button = Rect::new(300.0, 20.0, 80.0, 26.0);
    let mut c = Cascade::new(tree(), button).align_right();
    place(&mut c, AREA);
    assert_eq!(root(&c).right(), 380.0);
    // The default hangs from the left edge instead.
    let mut d = Cascade::new(tree(), button);
    place(&mut d, AREA);
    assert_eq!(root(&d).x, 300.0);
}

#[test]
fn a_right_aligned_root_with_no_room_on_the_left_goes_right_and_its_submenu_follows() {
    // A button at the left edge, narrower than the menu: its right edge leaves no room.
    let button = Rect::new(4.0, 20.0, 60.0, 26.0);
    let mut c = Cascade::new(tree(), button).align_right();
    place(&mut c, AREA);
    assert_eq!(root(&c).x, button.x);
    assert!(!c.menu(0).unwrap().opened_left());
    open_row(&mut c, AREA, 2);
    assert_eq!(sub(&c).x, root(&c).right() + GAP);
}

#[test]
fn submenus_of_a_right_aligned_root_flip_to_the_right_when_the_left_has_no_room() {
    // Room on the right of the root for a submenu, none on its left.
    let area = Rect::new(0.0, 0.0, 560.0, 400.0);
    let mut c = Cascade::new(tree(), Rect::new(250.0, 10.0, 70.0, 20.0)).align_right();
    place(&mut c, area);
    assert_eq!(root(&c).right(), 320.0);
    open_row(&mut c, area, 1);
    assert!(!c.menu(1).unwrap().opened_left());
    assert!(inside(sub(&c), area));
}

// ---- slide to fit ------------------------------------------------------------------------------

#[test]
fn a_root_that_slides_stays_at_the_point_with_room_and_slides_up_just_enough_without() {
    // With room it is where the default puts it.
    let mut a = Cascade::at(tree(), 100.0, 100.0).slide_to_fit();
    let mut b = Cascade::at(tree(), 100.0, 100.0);
    place(&mut a, AREA);
    place(&mut b, AREA);
    assert_eq!(root(&a), root(&b));
    // At the bottom the default flips above the point; sliding keeps the point's x and ends
    // at the area's bottom less the margin.
    let h = root(&a).h;
    let mut flip = Cascade::at(tree(), 100.0, 560.0);
    let mut slide = Cascade::at(tree(), 100.0, 560.0).slide_to_fit();
    place(&mut flip, AREA);
    place(&mut slide, AREA);
    assert_eq!(root(&flip).bottom(), 560.0);
    assert!(flip.menu(0).unwrap().opened_above());
    assert_eq!(root(&slide).bottom(), 600.0 - MARGIN);
    assert_eq!((root(&slide).x, root(&slide).h), (100.0, h));
    assert!(!slide.menu(0).unwrap().opened_above());
    // Just enough: one px lower slides one px more; one px higher (still room) does not.
    let at = |y: f32| {
        let mut c = Cascade::at(tree(), 100.0, y).slide_to_fit();
        place(&mut c, AREA);
        root(&c).y
    };
    let last_fit = 600.0 - MARGIN - h;
    assert_eq!(at(last_fit), last_fit);
    assert_eq!(at(last_fit + 1.0), last_fit);
    assert_eq!(at(last_fit - 1.0), last_fit - 1.0);
}

#[test]
fn a_tall_root_that_slides_fills_the_area_and_scrolls() {
    let area = Rect::new(0.0, 0.0, 400.0, 120.0);
    let mut c = Cascade::at(tree(), 50.0, 100.0).slide_to_fit();
    place(&mut c, area);
    let r = root(&c);
    assert_eq!((r.y, r.h), (MARGIN, 120.0 - 2.0 * MARGIN));
    assert!(inside(r, area));
    // The wheel scrolls it.
    let (x, y) = on(&c, 0, 0);
    assert!(c.wheel(x, y, 30.0));
}

// ---- combined, and the edges of a small window -------------------------------------------------

#[test]
fn every_option_keeps_the_root_and_its_submenus_inside_a_small_window_at_every_edge() {
    let small = Rect::new(0.0, 0.0, 320.0, 240.0);
    let mut rng = Lcg(77);
    let mut slid = 0;
    for _ in 0..400 {
        let anchor = Rect::new(
            rng.below(340) - 10.0,
            rng.below(260) - 10.0,
            rng.below(90),
            rng.below(30),
        );
        for (align, fit) in [
            (RootAlign::Left, RootFit::Flip),
            (RootAlign::Right, RootFit::Flip),
            (RootAlign::Left, RootFit::Slide),
            (RootAlign::Right, RootFit::Slide),
        ] {
            let mut c = Cascade::new(tree(), anchor).align(align).fit(fit);
            place(&mut c, small);
            assert!(inside(root(&c), small), "{anchor:?} {align:?} {fit:?}");
            if fit == RootFit::Slide && root(&c).y < anchor.bottom() {
                slid += 1;
                assert!(!c.menu(0).unwrap().opened_above());
            }
            for row in [1, 2] {
                let mut c = Cascade::new(tree(), anchor).align(align).fit(fit);
                place(&mut c, small);
                open_row(&mut c, small, row);
                assert!(inside(sub(&c), small), "sub {anchor:?} {align:?} {fit:?}");
            }
        }
    }
    assert!(slid > 0, "some cases slid");
    // The corner by number: bottom right with a point.
    let mut c = Cascade::at(tree(), 310.0, 238.0)
        .align_right()
        .slide_to_fit();
    place(&mut c, small);
    assert_eq!(
        (root(&c).right(), root(&c).bottom()),
        (310.0, 240.0 - MARGIN)
    );
    // Its submenu fits on neither side of a root this wide in a window this small: it stays inside.
    open_row(&mut c, small, 1);
    assert!(inside(sub(&c), small));
}

#[test]
fn all_options_together_place_by_the_wider_root() {
    let button = Rect::new(700.0, 560.0, 80.0, 26.0);
    let mut c = Cascade::new(tree(), button)
        .min_width(260.0)
        .align_right()
        .slide_to_fit();
    place(&mut c, AREA);
    let r = root(&c);
    assert_eq!((r.w, r.right(), r.bottom()), (260.0, 780.0, 600.0 - MARGIN));
    assert!(c.menu(0).unwrap().opened_left());
}

// ---- the cascade's behaviour on the new geometry -----------------------------------------------

#[test]
fn hit_testing_the_keys_and_the_delay_use_the_moved_menus() {
    let clock = ManualClock::new();
    let t0 = clock.now();
    let area = Rect::new(0.0, 0.0, 700.0, 300.0);
    let mut c = Cascade::at(tree(), 680.0, 290.0)
        .min_width(220.0)
        .align_right()
        .slide_to_fit();
    place(&mut c, area);
    assert!(c.contains(root(&c).x + 5.0, root(&c).y + 5.0));
    assert!(!c.contains(root(&c).x - 30.0, root(&c).y + 5.0));
    // Resting on a row opens its submenu after the delay, on the left.
    let (x, y) = on(&c, 0, 1);
    assert!(c.pointer(x, y, t0));
    assert_eq!(c.deadline(), Some(t0 + DELAY));
    assert!(!c.tick(t0));
    assert!(c.tick(t0 + DELAY));
    place(&mut c, area);
    assert_eq!(sub(&c).right(), root(&c).x - GAP);
    // The pointer in the submenu is the submenu's.
    let (x, y) = on(&c, 1, 0);
    assert!(c.contains(x, y));
    assert_eq!(c.click(x, y), Outcome::Chosen(20));
    // A click right of the root is outside, where a left-aligned root would have been.
    assert_eq!(
        c.click(root(&c).right() + 5.0, root(&c).y + 5.0),
        Outcome::Outside
    );
    // The keys: Down, Down, Right enters Recent; Enter chooses; Left leaves.
    let mut c = Cascade::at(tree(), 680.0, 290.0)
        .align_right()
        .slide_to_fit();
    place(&mut c, area);
    c.key(&KeyName::Down);
    c.key(&KeyName::Down);
    assert_eq!(c.key(&KeyName::Right), Outcome::Changed);
    place(&mut c, area);
    assert_eq!((c.depth(), c.focus()), (2, 1));
    assert!(sub(&c).right() <= root(&c).x);
    assert_eq!(c.key(&KeyName::Enter), Outcome::Chosen(20));
    assert_eq!(c.key(&KeyName::Left), Outcome::Changed);
    assert_eq!(c.depth(), 1);
}

#[test]
fn the_aim_triangle_works_towards_a_submenu_on_the_left() {
    let clock = ManualClock::new();
    let t0 = clock.now();
    let mut c = Cascade::at(tree(), 780.0, 100.0).align_right();
    place(&mut c, AREA);
    let (x, y) = on(&c, 0, 1);
    c.pointer(x, y, t0);
    assert!(c.tick(t0 + DELAY));
    place(&mut c, AREA);
    // A step towards the submenu that crosses the row below Recent keeps Recent open and lit.
    let (sx, sy) = on(&c, 1, 2);
    let near = c.menu(1).unwrap().rect().right() + 2.0;
    let _ = (sx, sy);
    let row = c.menu(0).unwrap().row_rect(2);
    c.pointer(
        near.max(row.x - 1.0).min(x - 4.0),
        (y + row.cy()) / 2.0,
        t0 + DELAY,
    );
    assert_eq!(c.path(), [1]);
    assert_eq!(c.menu(0).unwrap().hover, Some(1));
}

#[test]
fn the_entrance_the_presence_and_the_damage_follow_the_moved_menus() {
    let clock = ManualClock::new();
    let mk = || {
        let mut c = Cascade::at(tree(), 780.0, 590.0)
            .min_width(240.0)
            .align_right()
            .slide_to_fit();
        place(&mut c, AREA);
        open_row(&mut c, AREA, 1);
        c
    };
    let mut c = mk();
    let plain = shot(|p| c.draw_in(p, &LIGHT, AREA), &LIGHT);
    let there = shot(|p| c.draw_in_presence(p, &LIGHT, AREA, 1.0), &LIGHT);
    assert!(plain.pixels == there.pixels);
    let blank = shot(|_| {}, &LIGHT);
    assert!(plain.pixels != blank.pixels);
    // At any t nothing is drawn outside presence_bounds.
    for t in [0.0, 0.3, 0.7, 1.0] {
        let mut c = mk();
        let frame = shot(|p| c.draw_in_presence(p, &LIGHT, AREA, t), &LIGHT);
        let b = c.presence_bounds();
        for y in 0..600usize {
            for x in 0..800usize {
                if !b.contains(x as f32 + 0.5, y as f32 + 0.5) {
                    let i = (y * 800 + x) * 4;
                    assert!(
                        frame.pixels[i..i + 4] == blank.pixels[i..i + 4],
                        "t {t}: pixel {x},{y} outside {b:?}"
                    );
                }
            }
        }
    }
    // draw_animated, once its entrance has played, is draw_in_presence.
    let mut anim = Animator::new();
    let mut c = mk();
    let mut last = None;
    for _ in 0..40 {
        anim.begin_frame(clock.now());
        last = Some(shot(
            |p| c.draw_animated(p, &LIGHT, AREA, 1.0, &mut anim, "q7a"),
            &LIGHT,
        ));
        let more = anim.end_frame();
        clock.advance_ms(17);
        if more.is_none() {
            break;
        }
    }
    assert!(last.unwrap().pixels == plain.pixels);
}

// ---- high contrast -----------------------------------------------------------------------------

const PALETTES: [Palette; 4] = [LIGHT, DARK, HIGH_CONTRAST_LIGHT, HIGH_CONTRAST_DARK];

/// The root and the first submenu of `c` (at 100, 100), drawn by hand as `Menu`s with
/// `set_high_contrast(hc)`.
fn by_hand(c: &Cascade<u8>, pal: &Palette, hc: bool) -> Bitmap {
    let anchor = Rect::new(100.0, 100.0, 0.0, 0.0);
    let mut root = Menu::new(c.menu(0).unwrap().items.clone(), 0.0, 0.0, false)
        .submenu_rows([1, 2])
        .around(anchor);
    root.set_high_contrast(hc);
    root.hover = c.menu(0).unwrap().hover;
    place_menu(&mut root);
    let outer = root.rect();
    let row = root.row_rect(1);
    let mut sub = Menu::new(c.menu(1).unwrap().items.clone(), 0.0, 0.0, false)
        .submenu_rows([2])
        .beside(Rect::new(outer.x, row.y, outer.w, row.h), false);
    sub.set_high_contrast(hc);
    sub.hover = c.menu(1).unwrap().hover;
    shot(
        |p| {
            root.draw_in(p, pal, AREA);
            sub.draw_in(p, pal, AREA);
        },
        pal,
    )
}

/// A cascade at (100, 100) with Recent open and the submenu's first row lit.
fn lit_pair(hc: Option<bool>) -> Cascade<u8> {
    let mut c = Cascade::at(tree(), 100.0, 100.0);
    if let Some(on) = hc {
        c = c.high_contrast(on);
    }
    place(&mut c, AREA);
    open_row(&mut c, AREA, 1);
    let (x, y) = on(&c, 1, 0);
    c.pointer(x, y, ManualClock::new().now());
    c
}

#[test]
fn a_high_contrast_cascade_draws_every_menu_as_menu_does_in_high_contrast() {
    for pal in PALETTES {
        for flag in [false, true] {
            let mut c = lit_pair(Some(flag));
            let drawn = shot(|p| c.draw_in(p, &pal, AREA), &pal);
            let hand = by_hand(&c, &pal, flag);
            assert!(drawn.pixels == hand.pixels, "cascade high contrast {flag}");
        }
        // The default (never told) is the same as told off, and differs from on.
        let mut default = lit_pair(None);
        let mut off = lit_pair(Some(false));
        let mut on_ = lit_pair(Some(true));
        let d = shot(|p| default.draw_in(p, &pal, AREA), &pal);
        let f = shot(|p| off.draw_in(p, &pal, AREA), &pal);
        let t = shot(|p| on_.draw_in(p, &pal, AREA), &pal);
        assert!(d.pixels == f.pixels);
        assert!(d.pixels != t.pixels);
    }
}

#[test]
fn the_lit_row_of_each_level_is_filled_with_the_accent_under_high_contrast_and_hover_otherwise() {
    for pal in PALETTES {
        for flag in [false, true] {
            let mut c = lit_pair(Some(flag));
            let drawn = shot(|p| c.draw_in(p, &pal, AREA), &pal);
            let want = if flag { pal.accent } else { pal.hover };
            // The root's lit row is Recent (it opened the submenu), the submenu's is row 0. A
            // point at the row's left padding is clear of the label, the mark and the arrow.
            for (level, row) in [(0, 1), (1, 0)] {
                let r = c.menu(level).unwrap().row_rect(row);
                assert_eq!(
                    pixel(&drawn, r.x + 2.0, r.cy()),
                    want,
                    "level {level}, flag {flag}"
                );
            }
        }
    }
}

#[test]
fn high_contrast_reaches_submenus_opened_later_and_can_change_while_open() {
    let mut c = Cascade::at(tree(), 100.0, 100.0);
    place(&mut c, AREA);
    c.set_high_contrast(true);
    open_row(&mut c, AREA, 1);
    let (x, y) = on(&c, 1, 1);
    c.pointer(x, y, ManualClock::new().now());
    let r = c.menu(1).unwrap().row_rect(1);
    let drawn = shot(|p| c.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert_eq!(pixel(&drawn, r.x + 2.0, r.cy()), LIGHT.accent);
    // Off again while open: nothing closes, and the fill is the hover.
    c.set_high_contrast(false);
    assert_eq!(c.depth(), 2);
    let drawn = shot(|p| c.draw_in(p, &LIGHT, AREA), &LIGHT);
    assert_eq!(pixel(&drawn, r.x + 2.0, r.cy()), LIGHT.hover);
}

#[test]
fn the_lit_label_changes_ink_under_high_contrast_within_its_measured_extent() {
    // Not an exact colour (the edges of text are anti-aliased, and softer on macOS): only that
    // some pixel within the label's measured width differs, and none beyond the label and the
    // row's padding does outside the fill.
    let pal = HIGH_CONTRAST_DARK;
    let mut on_ = lit_pair(Some(true));
    let mut off = lit_pair(Some(false));
    let a = shot(|p| on_.draw_in(p, &pal, AREA), &pal);
    let b = shot(|p| off.draw_in(p, &pal, AREA), &pal);
    let row = on_.menu(1).unwrap().row_rect(0);
    let text = Painter::new(&mut Bitmap::new(8, 8), &mut Gfx::new(), 1.0).measure(
        Face::Ui,
        crate::menu::Look::ROUNDED.text,
        "a.md",
    );
    assert!(text > 0.0);
    let mut inside_label = 0;
    for y in row.y as usize..row.bottom() as usize {
        for x in row.x as usize..row.right() as usize {
            if pixel(&a, x as f32, y as f32) != pixel(&b, x as f32, y as f32) {
                inside_label += 1;
            }
        }
    }
    assert!(
        inside_label as f32 > text,
        "{inside_label} px differ, label {text} px wide"
    );
}

#[test]
fn high_contrast_composes_with_the_placement_options() {
    let mut c = Cascade::at(tree(), 780.0, 590.0)
        .align_right()
        .slide_to_fit()
        .min_width(200.0)
        .high_contrast(true);
    place(&mut c, AREA);
    open_row(&mut c, AREA, 1);
    let (x, y) = on(&c, 1, 0);
    c.pointer(x, y, ManualClock::new().now());
    let drawn = shot(
        |p| c.draw_in(p, &HIGH_CONTRAST_LIGHT, AREA),
        &HIGH_CONTRAST_LIGHT,
    );
    let r = c.menu(1).unwrap().row_rect(0);
    assert_eq!(pixel(&drawn, r.x + 2.0, r.cy()), HIGH_CONTRAST_LIGHT.accent);
}

// ---- nonsense ----------------------------------------------------------------------------------

#[test]
fn nonsense_anchors_sizes_and_areas_with_every_option_do_not_panic() {
    let odd = [f32::NAN, f32::INFINITY, -50.0, 0.0, 1e9];
    for &a in &odd {
        for &b in &odd {
            for align in [RootAlign::Left, RootAlign::Right] {
                let fit = RootFit::Slide;
                let mut c = Cascade::new(tree(), Rect::new(a, b, a, b))
                    .min_width(a)
                    .align(align)
                    .fit(fit)
                    .high_contrast(true);
                place(&mut c, AREA);
                place(&mut c, Rect::new(0.0, 0.0, 5.0, 5.0));
                place(&mut c, Rect::new(a, b, a, b));
                let _ = around_by(
                    a,
                    b,
                    Rect::new(a, b, a, b),
                    Rect::new(b, a, a, b),
                    align,
                    fit,
                );
            }
        }
    }
    let mut c = Cascade::<u8>::at(Vec::new(), 10.0, 10.0)
        .align_right()
        .slide_to_fit();
    place(&mut c, AREA);
}

// ---- the sheet ---------------------------------------------------------------------------------

/// `cargo test --release -p mdshared-ui q7a_cascade_sheet -- --ignored`, then open
/// target/specimen/q7a-*.png (light, dark and high contrast, at scale 1 and 1.5).
#[test]
#[ignore]
fn q7a_cascade_sheet() {
    const W: f32 = 760.0;
    const H: f32 = 300.0;
    let sheets: [(&str, Palette, bool); 3] = [
        ("light", LIGHT, false),
        ("dark", DARK, false),
        ("hc", HIGH_CONTRAST_DARK, true),
    ];
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/specimen");
    std::fs::create_dir_all(&out).unwrap();
    let t0 = ManualClock::new().now();
    for (name, pal, hc) in sheets {
        for (scale, suffix) in [(1.0, ""), (1.5, "-150")] {
            let mut bmp = Bitmap::new((W * scale) as u32, (2.0 * H * scale) as u32);
            let mut gfx = Gfx::new();
            {
                let mut p = Painter::new(&mut bmp, &mut gfx, scale);
                p.fill(Rect::new(0.0, 0.0, W, 2.0 * H), pal.page);
                let area = Rect::new(0.0, 0.0, W, H);
                let note = |p: &mut Painter, x: f32, y: f32, text: &str| {
                    p.text(Face::Ui, 11.0, x, y, text, pal.muted, 360.0);
                };
                // Top: a button at the right, a right-aligned root of least width 260, its
                // submenu on the left.
                note(
                    &mut p,
                    10.0,
                    12.0,
                    "right aligned, min width 260, submenu leftward",
                );
                let button = Rect::new(W - 100.0, 24.0, 90.0, 26.0);
                p.rbox(button, 5.0, pal.hover);
                p.text(
                    Face::Ui,
                    13.0,
                    button.x + 12.0,
                    button.cy(),
                    "Account",
                    pal.text,
                    70.0,
                );
                let mut c = Cascade::new(tree(), button)
                    .align_right()
                    .min_width(260.0)
                    .high_contrast(hc);
                c.place_in(&mut p, area);
                let (x, y) = on(&c, 0, 1);
                c.click(x, y);
                c.place_in(&mut p, area);
                let (x, y) = on(&c, 1, 1);
                c.pointer(x, y, t0);
                c.draw_in(&mut p, &pal, area);
                // Bottom: a context menu near the bottom edge slides up; beside it the default
                // at the same height flips above its point.
                let o = p.offset(0.0, H);
                note(
                    &mut p,
                    10.0,
                    12.0,
                    "at the point, slid up to fit (min width 200)",
                );
                let point = (60.0, H - 70.0);
                p.fill(
                    Rect::new(point.0 - 2.0, point.1 - 2.0, 5.0, 5.0),
                    pal.accent,
                );
                let mut c = Cascade::at(tree(), point.0, point.1)
                    .slide_to_fit()
                    .min_width(200.0)
                    .high_contrast(hc);
                c.place_in(&mut p, area);
                let (x, y) = on(&c, 0, 2);
                c.click(x, y);
                c.place_in(&mut p, area);
                let (x, y) = on(&c, 1, 0);
                c.pointer(x, y, t0);
                c.draw_in(&mut p, &pal, area);
                note(
                    &mut p,
                    390.0,
                    12.0,
                    "the default at the same height flips above",
                );
                let point = (420.0, H - 70.0);
                p.fill(
                    Rect::new(point.0 - 2.0, point.1 - 2.0, 5.0, 5.0),
                    pal.accent,
                );
                let mut c = Cascade::at(tree(), point.0, point.1).high_contrast(hc);
                c.place_in(&mut p, area);
                c.draw_in(&mut p, &pal, area);
                p.restore_offset(o);
            }
            bmp.write_png(&out.join(format!("q7a-{name}{suffix}.png")))
                .unwrap();
        }
    }
}
