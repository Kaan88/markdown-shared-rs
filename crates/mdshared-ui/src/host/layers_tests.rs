//! Tests of the layers' model: the books ([`Slots`]) and each frame's [`Plan`], the keyed
//! block, the slot's drawing, and the two small rules of presses. No window and no device is
//! made here; the system side is run by the example `layers`.
//!
//! `layers_sheet` (ignored) writes the pictures a person judges the keyed overlay by:
//! `cargo test -p mdshared-ui --features layers --lib layers_sheet -- --ignored`, then
//! `target/specimen/layers-key-{light,dark}-s{1,15}.png`.

use mdshared_text::Bitmap;

use super::*;

#[path = "layers_picture_tests.rs"]
mod picture;
#[path = "layers_stack_tests.rs"]
mod stack;

const G: Rgb = [40, 40, 40];
const SIZE: (u32, u32) = (200, 120);
const ALL: DevRect = (0, 0, 200, 120);

fn one_placed(rect: WideRect) -> (Slots, LayerId) {
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots.place(id, rect, G).expect("placed");
    (slots, id)
}

#[test]
fn ids_are_never_used_twice_and_a_removed_layer_is_unknown() {
    let mut a = Slots::default();
    let mut b = Slots::default();
    let first = a.create().expect("a layer");
    let second = b.create().expect("a layer");
    assert_ne!(first, second);
    assert_eq!(a.remove(first), Some(0));
    assert_eq!(a.remove(first), None);
    let third = a.create().expect("a layer");
    assert_ne!(third, first);
    assert_eq!(
        a.place(first, (0, 0, 10, 10), G),
        Err(LayerError::UnknownLayer)
    );
    assert_eq!(a.hide(second), Err(LayerError::UnknownLayer));
    assert_eq!(b.index(second), Some(0));
    assert!(a.wanted(first).is_none());
}

#[test]
fn a_window_takes_no_more_than_its_most_layers() {
    let mut slots = Slots::default();
    for _ in 0..MAX_LAYERS {
        slots.create().expect("room for it");
    }
    assert_eq!(slots.create(), Err(LayerError::TooManyLayers));
    assert_eq!(slots.len(), MAX_LAYERS);
}

#[test]
fn a_window_without_a_placed_layer_asks_nothing_of_the_system() {
    let mut none = Slots::default();
    assert!(none.plan(SIZE, &[ALL], true).is_empty());
    let mut hidden = Slots::default();
    hidden.create().expect("a layer");
    // The first plan only brings the front surface to the window's size.
    let first = hidden.plan(SIZE, &[ALL], true);
    assert_eq!(first.resize, Some(SIZE));
    assert!(first.moves.is_empty() && first.uploads.is_empty() && !first.whole);
    assert!(hidden.plan(SIZE, &[ALL], true).is_empty());
}

#[test]
fn the_first_frame_of_a_slot_shows_it_keys_it_and_trims_to_it() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    let plan = slots.plan(SIZE, &[ALL], true);
    assert!(!plan.whole, "the first frame is not a resize");
    assert_eq!(plan.moves, vec![(0, Some((20, 10, 120, 70)))]);
    assert_eq!(
        plan.uploads,
        vec![Upload {
            slot: 0,
            rect: (20, 10, 120, 70),
            ground: G,
            covers: true,
            skip_if_clear: true,
        }]
    );
    assert_eq!(plan.trim, Some(vec![(20, 10, 120, 70)]));
    assert!(plan.redraw.is_empty());
}

#[test]
fn a_frame_that_draws_nothing_of_a_resting_slot_asks_nothing() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    assert!(slots.plan(SIZE, &[(130, 0, 200, 120)], true).is_empty());
    assert!(slots.plan(SIZE, &[], true).is_empty());
}

#[test]
fn a_frame_that_draws_part_of_a_resting_slot_keys_only_that_part() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    let plan = slots.plan(SIZE, &[(100, 0, 200, 40), (0, 60, 30, 120)], true);
    assert!(plan.moves.is_empty() && plan.trim.is_none() && plan.resize.is_none());
    let rects: Vec<DevRect> = plan.uploads.iter().map(|u| u.rect).collect();
    assert_eq!(rects, vec![(100, 10, 120, 40), (20, 60, 30, 70)]);
    assert!(plan.uploads.iter().all(|u| !u.covers));
    assert!(plan.redraw.is_empty());
}

#[test]
fn a_slot_that_moves_is_moved_keyed_where_drawn_and_trimmed_and_asks_for_the_rest() {
    let (mut slots, id) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    // Drawn whole: nothing more to ask for.
    slots.place(id, (20, 17, 120, 77), G).expect("placed");
    let covered = slots.plan(SIZE, &[(0, 0, 200, 100)], true);
    assert_eq!(covered.moves, vec![(0, Some((20, 17, 120, 77)))]);
    assert_eq!(covered.trim, Some(vec![(20, 17, 120, 77)]));
    assert!(covered.redraw.is_empty());
    // Drawn in part: the slot is asked for again.
    slots.place(id, (20, 24, 120, 84), G).expect("placed");
    let partly = slots.plan(SIZE, &[(0, 0, 200, 50)], true);
    assert_eq!(partly.uploads.len(), 1);
    assert_eq!(partly.uploads[0].rect, (20, 24, 120, 50));
    assert_eq!(partly.redraw, vec![(20, 24, 120, 84)]);
    // And that redraw, which covers it, settles it.
    let settled = slots.plan(SIZE, &[(20, 24, 120, 84)], true);
    assert!(settled.moves.is_empty() && settled.trim.is_none() && settled.redraw.is_empty());
    assert_eq!(settled.uploads.len(), 1);
}

#[test]
fn a_change_of_ground_alone_moves_nothing_and_keys_by_the_new_ground() {
    let (mut slots, id) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    let light: Rgb = [250, 250, 245];
    slots.place(id, (20, 10, 120, 70), light).expect("placed");
    let plan = slots.plan(SIZE, &[ALL], true);
    assert!(plan.moves.is_empty() && plan.trim.is_none());
    assert_eq!(plan.uploads.len(), 1);
    assert_eq!(plan.uploads[0].ground, light);
    assert!(plan.redraw.is_empty());
    // In a frame that draws only a corner of the slot, the rest is asked for.
    slots.place(id, (20, 10, 120, 70), G).expect("placed");
    let plan = slots.plan(SIZE, &[(0, 0, 40, 40)], true);
    assert_eq!(plan.uploads[0].ground, G);
    assert_eq!(plan.redraw, vec![(20, 10, 120, 70)]);
}

#[test]
fn a_frame_at_a_new_size_carries_the_whole_frame_and_the_next_goes_back_to_the_slots() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    let bigger = (220, 130);
    let whole = slots.plan(bigger, &[(0, 0, 220, 130)], true);
    assert!(whole.whole);
    assert_eq!(whole.resize, Some(bigger));
    assert!(
        whole.trim.is_none(),
        "the front surface keeps all of the frame"
    );
    assert_eq!(whole.uploads.len(), 1);
    assert!(whole.uploads[0].covers && !whole.uploads[0].skip_if_clear);
    // Still resizing: whole again.
    let again = slots.plan((240, 140), &[(0, 0, 240, 140)], true);
    assert!(again.whole && again.trim.is_none());
    // At rest: back to the slots, in a frame that drew nothing of them.
    let back = slots.plan((240, 140), &[(200, 100, 240, 140)], true);
    assert!(!back.whole);
    assert_eq!(back.trim, Some(vec![(20, 10, 120, 70)]));
    assert!(back.uploads.is_empty());
    assert!(
        slots
            .plan((240, 140), &[(200, 100, 240, 140)], true)
            .is_empty()
    );
}

#[test]
fn the_whole_frame_is_left_out_when_not_allowed_or_not_all_drawn_or_nothing_is_shown() {
    let (mut slots, id) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    // A backdrop key is in force.
    let keyed = slots.plan((220, 130), &[(0, 0, 220, 130)], false);
    assert!(!keyed.whole);
    assert_eq!(keyed.resize, Some((220, 130)));
    assert_eq!(keyed.trim, Some(vec![(20, 10, 120, 70)]));
    // The frame did not draw the whole window.
    let partly = slots.plan((240, 140), &[(0, 0, 100, 100)], true);
    assert!(!partly.whole);
    // Nothing is shown.
    slots.hide(id).expect("hidden");
    slots.plan((240, 140), &[(0, 0, 240, 140)], true);
    let hidden = slots.plan((260, 150), &[(0, 0, 260, 150)], true);
    assert!(!hidden.whole && hidden.uploads.is_empty());
}

#[test]
fn hiding_a_layer_hides_its_visual_and_trims_its_pixels_away() {
    let (mut slots, id) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    slots.hide(id).expect("hidden");
    let plan = slots.plan(SIZE, &[(0, 0, 10, 10)], true);
    assert_eq!(plan.moves, vec![(0, None)]);
    assert_eq!(plan.trim, Some(vec![]));
    assert!(plan.uploads.is_empty() && plan.redraw.is_empty());
    assert!(slots.kept().is_empty());
    // A slot with no area hides too.
    slots.place(id, (20, 10, 120, 70), G).expect("placed");
    slots.plan(SIZE, &[ALL], true);
    slots.place(id, (50, 50, 50, 90), G).expect("taken");
    assert!(slots.wanted(id).is_none());
    assert_eq!(slots.plan(SIZE, &[ALL], true).moves, vec![(0, None)]);
}

#[test]
fn a_block_with_no_overlay_is_skipped_only_while_the_slot_is_known_clear() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    let first = slots.plan(SIZE, &[ALL], true);
    assert!(
        first.uploads[0].skip_if_clear,
        "a new slot's surface is empty"
    );
    // An overlay was written into part of it.
    let part = slots.plan(SIZE, &[(0, 0, 60, 120)], true);
    slots.wrote(&part.uploads[0], true);
    let next = slots.plan(SIZE, &[(0, 0, 60, 120)], true);
    assert!(!next.uploads[0].skip_if_clear);
    // Part of it written clear again proves nothing about the rest.
    slots.wrote(&next.uploads[0], false);
    assert!(!slots.plan(SIZE, &[(0, 0, 60, 120)], true).uploads[0].skip_if_clear);
    // All of it written clear does.
    let all = slots.plan(SIZE, &[ALL], true);
    assert!(all.uploads[0].covers);
    slots.wrote(&all.uploads[0], false);
    assert!(slots.plan(SIZE, &[ALL], true).uploads[0].skip_if_clear);
    // A block for a slot that is gone changes nothing and does not panic.
    slots.wrote(
        &Upload {
            slot: 9,
            ..all.uploads[0]
        },
        true,
    );
}

#[test]
fn after_a_reset_every_placed_layer_is_given_its_slot_again() {
    let (mut slots, _) = one_placed((20, 10, 120, 70));
    slots.plan(SIZE, &[ALL], true);
    slots.reset();
    assert!(slots.kept().is_empty());
    let plan = slots.plan(SIZE, &[ALL], true);
    assert!(!plan.whole);
    assert_eq!(plan.moves, vec![(0, Some((20, 10, 120, 70)))]);
    assert_eq!(plan.uploads.len(), 1);
    assert!(plan.uploads[0].skip_if_clear);
}

#[test]
fn removing_a_layer_keeps_the_others_in_their_order() {
    let mut slots = Slots::default();
    let a = slots.create().expect("a layer");
    let b = slots.create().expect("a layer");
    slots.place(a, (0, 0, 50, 50), G).expect("placed");
    slots.place(b, (100, 0, 150, 50), G).expect("placed");
    slots.plan(SIZE, &[ALL], true);
    assert_eq!(slots.remove(a), Some(0));
    assert_eq!(slots.index(b), Some(0));
    assert_eq!(slots.kept(), vec![(100, 0, 150, 50)]);
    assert!(slots.plan(SIZE, &[(0, 0, 60, 60)], true).is_empty());
}

#[test]
fn nonsense_sizes_and_slots_outside_the_window_ask_nothing_and_do_not_panic() {
    let (mut slots, id) = one_placed((20, 10, 120, 70));
    assert!(slots.plan((0, 120), &[ALL], true).is_empty());
    assert!(slots.plan((200, 0), &[ALL], true).is_empty());
    // Wholly outside: shown (the system cuts it) but nothing to key.
    slots
        .place(id, (-500, -500, -400, -400), G)
        .expect("placed");
    let out = slots.plan(SIZE, &[ALL], true);
    assert_eq!(out.moves, vec![(0, Some((-500, -500, -400, -400)))]);
    assert!(out.uploads.is_empty() && out.redraw.is_empty());
    // Reaching over the edge: keyed inside only.
    slots.place(id, (150, -20, 260, 40), G).expect("placed");
    let over = slots.plan(SIZE, &[ALL], true);
    assert_eq!(over.uploads[0].rect, (150, 0, 200, 40));
    assert!(over.uploads[0].covers);
    slots
        .place(id, (i32::MIN, i32::MIN, i32::MAX, i32::MAX), G)
        .expect("placed");
    let huge = slots.plan((u32::MAX, 2), &[(0, 0, u32::MAX, 2)], true);
    assert_eq!(huge.uploads[0].rect, (0, 0, i32::MAX as u32, 2));
    assert_eq!(cut((5, 5, 5, 9), SIZE), None);
    assert_eq!(cut((9, 5, 5, 9), SIZE), None);
    assert_eq!(overlap((0, 0, 10, 10), (10, 0, 20, 10)), None);
}

/// A small generator with a fixed seed.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, below: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as u32) % below.max(1)
    }

    fn rect(&mut self, w: u32, h: u32) -> DevRect {
        let (x0, y0) = (self.next(w), self.next(h));
        (
            x0,
            y0,
            x0 + 1 + self.next(w - x0),
            y0 + 1 + self.next(h - y0),
        )
    }
}

#[test]
fn overlap_and_cut_agree_with_testing_every_pixel() {
    let mut rng = Lcg(7);
    for _ in 0..300 {
        let (a, b) = (rng.rect(24, 16), rng.rect(24, 16));
        let got = overlap(a, b);
        let wide = (
            a.0 as i32 - 6,
            a.1 as i32 - 6,
            a.2 as i32 - 6,
            a.3 as i32 - 6,
        );
        let inside = cut(wide, (12, 8));
        for y in 0..16u32 {
            for x in 0..24u32 {
                let in_a = x >= a.0 && x < a.2 && y >= a.1 && y < a.3;
                let in_b = x >= b.0 && x < b.2 && y >= b.1 && y < b.3;
                let in_got = got.is_some_and(|r| x >= r.0 && x < r.2 && y >= r.1 && y < r.3);
                assert_eq!(in_a && in_b, in_got, "{a:?} {b:?} at {x},{y}");
                // `cut` against a 12 x 8 window, for the rectangle moved 6 px up and left.
                let (wx, wy) = (x as i32 - 6, y as i32 - 6);
                let want = in_a && (0..12).contains(&wx) && (0..8).contains(&wy);
                let have = inside.is_some_and(|r| {
                    wx >= r.0 as i32 && wx < r.2 as i32 && wy >= r.1 as i32 && wy < r.3 as i32
                });
                assert_eq!(want, have, "{wide:?} at {wx},{wy}");
            }
        }
    }
}

/// What the front surface holds at a pixel, in a play of the plans on a small grid.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    /// Transparent: never written, trimmed away, or written from open ground.
    Clear,
    /// A frame's own pixel, written with a whole frame.
    Frame,
    /// The toolkit's pixel over a slot, keyed off this ground.
    Over(Rgb),
}

/// A window played on a small grid: the frame the application drew (where the toolkit's pixels
/// lie over a slot) and the front surface the plans leave.
#[derive(Default)]
struct Sim {
    /// The frame, `win` in size: true where something is drawn over a slot.
    drawn: Vec<bool>,
    win: (u32, u32),
    front: Vec<Cell>,
    /// The front surface's size: (0, 0) until a plan first asks for one.
    size: (u32, u32),
}

impl Sim {
    /// The application draws the rectangles `presented` of a `win` window: over each shown slot
    /// whose flag in `over` is set, the toolkit's pixels; everywhere else none.
    fn draw(&mut self, win: (u32, u32), presented: &[DevRect], shown: &[(Placed, bool)]) {
        if win != self.win {
            self.drawn = vec![false; (win.0 * win.1) as usize];
            self.win = win;
        }
        for r in presented {
            for y in r.1..r.3.min(win.1) {
                for x in r.0..r.2.min(win.0) {
                    self.drawn[(y * win.0 + x) as usize] = shown.iter().any(|(p, over)| {
                        *over
                            && (x as i32) >= p.rect.0
                            && (x as i32) < p.rect.2
                            && (y as i32) >= p.rect.1
                            && (y as i32) < p.rect.3
                    });
                }
            }
        }
    }

    /// Carries a plan out as the host does (`layers/run.rs`, `carry_out`): in its order, each
    /// block read from the frame, reported to the books, and left out when it holds no
    /// overlay and the plan says the surface is clear there.
    fn play(&mut self, slots: &mut Slots, plan: &Plan) {
        let at = |size: (u32, u32), x: u32, y: u32| (y * size.0 + x) as usize;
        if let Some(new) = plan.resize {
            let mut next = vec![Cell::Clear; (new.0 * new.1) as usize];
            for y in 0..new.1.min(self.size.1) {
                for x in 0..new.0.min(self.size.0) {
                    next[at(new, x, y)] = self.front[at(self.size, x, y)];
                }
            }
            self.front = next;
            self.size = new;
        }
        if plan.whole {
            self.front.fill(Cell::Frame);
        }
        for up in &plan.uploads {
            let cells =
                (up.rect.1..up.rect.3).flat_map(|y| (up.rect.0..up.rect.2).map(move |x| (x, y)));
            let overlay = cells.clone().any(|(x, y)| self.drawn[at(self.win, x, y)]);
            slots.wrote(up, overlay);
            if !overlay && up.skip_if_clear {
                continue;
            }
            for (x, y) in cells {
                self.front[at(self.size, x, y)] = if self.drawn[at(self.win, x, y)] {
                    Cell::Over(up.ground)
                } else {
                    Cell::Clear
                };
            }
        }
        if let Some(keep) = &plan.trim {
            for y in 0..self.size.1 {
                for x in 0..self.size.0 {
                    let kept = keep
                        .iter()
                        .any(|r| x >= r.0 && x < r.2 && y >= r.1 && y < r.3);
                    if !kept {
                        self.front[at(self.size, x, y)] = Cell::Clear;
                    }
                }
            }
        }
    }

    /// One frame: drawn, planned and carried out, and then the frame a slot asked for.
    fn frame(
        &mut self,
        slots: &mut Slots,
        win: (u32, u32),
        presented: &[DevRect],
        shown: &[(Placed, bool)],
        whole_ok: bool,
    ) -> Plan {
        self.draw(win, presented, shown);
        let plan = slots.plan(win, presented, whole_ok);
        self.play(slots, &plan);
        // What a slot asks to have drawn again comes as a frame that covers it.
        if !plan.redraw.is_empty() {
            self.draw(win, &plan.redraw, shown);
            let again = slots.plan(win, &plan.redraw, true);
            assert!(again.redraw.is_empty() && again.moves.is_empty() && !again.whole);
            self.play(slots, &again);
        }
        plan
    }

    /// Every pixel of the front surface is what the frame shows there: inside a shown slot the
    /// toolkit's pixel keyed by the slot's present ground, or nothing where the ground is
    /// open; outside, nothing, or the frame's own pixel while a whole frame is held.
    fn check(&self, shown: &[(Placed, bool)], whole: bool, what: &str) {
        for y in 0..self.win.1 {
            for x in 0..self.win.0 {
                let cell = self.front[(y * self.win.0 + x) as usize];
                let slot = shown.iter().find(|(p, _)| {
                    (x as i32) >= p.rect.0
                        && (x as i32) < p.rect.2
                        && (y as i32) >= p.rect.1
                        && (y as i32) < p.rect.3
                });
                let want = match slot {
                    Some((p, true)) => Cell::Over(p.ground),
                    Some((_, false)) => Cell::Clear,
                    None if whole => Cell::Frame,
                    None => Cell::Clear,
                };
                assert_eq!(cell, want, "{what} at {x},{y}");
            }
        }
    }
}

#[test]
fn a_clear_slot_moved_to_where_another_slot_s_overlay_was_does_not_keep_that_overlay() {
    let (left, right) = ((2, 2, 18, 20), (22, 2, 38, 20));
    let win = (40, 24);
    let all = [(0, 0, 40, 24)];
    let mut slots = Slots::default();
    let a = slots.create().expect("a");
    let b = slots.create().expect("b");
    let mut sim = Sim::default();
    // A is clear, B lies under an opaque overlay.
    slots.place(a, left, G).expect("placed");
    slots.place(b, right, G).expect("placed");
    let shown = |slots: &Slots| {
        vec![
            (slots.wanted(a).expect("shown"), false),
            (slots.wanted(b).expect("shown"), true),
        ]
    };
    let now = shown(&slots);
    sim.frame(&mut slots, win, &all, &now, true);
    sim.check(&now, false, "before the swap");
    // The two change places in one frame, which draws the whole window.
    slots.place(a, right, G).expect("placed");
    slots.place(b, left, G).expect("placed");
    let now = shown(&slots);
    sim.frame(&mut slots, win, &all, &now, true);
    sim.check(&now, false, "after the swap");
}

#[test]
fn random_frames_leave_the_front_surface_showing_what_the_frame_draws_over_each_slot() {
    let mut rng = Lcg(0x5eed);
    let grounds: [Rgb; 3] = [[30, 30, 30], [128, 128, 128], [245, 245, 245]];
    let mut slots = Slots::default();
    // Two slots that never overlap: one in each half of the window, and now and then they
    // change halves.
    let ids = [slots.create().expect("a"), slots.create().expect("b")];
    let mut over = [false, false];
    let mut sim = Sim::default();
    let mut win = (40u32, 24u32);
    let mut swapped = false;
    for step in 0..900 {
        // Sometimes a resize, a move, a change of ground, a hide or a swap; then a frame.
        let resized = rng.next(10) == 0;
        if resized {
            win = (36 + rng.next(10), 20 + rng.next(8));
        }
        let swap = rng.next(8) == 0;
        swapped ^= swap;
        let mut touched: Vec<DevRect> = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            // An overlay that comes or goes is drawn: the application damages the slot.
            if rng.next(4) == 0 {
                over[i] = !over[i];
                touched.extend(slots.wanted(*id).and_then(|p| cut(p.rect, win)));
            }
            match if swap { 1 } else { rng.next(6) } {
                0 => slots.hide(*id).expect("known"),
                1 | 2 => {
                    let half = win.0 / 2;
                    let r = rng.rect(half - 1, win.1);
                    let x = (i as u32 ^ u32::from(swapped)) * half;
                    let ground = grounds[rng.next(3) as usize];
                    slots
                        .place(
                            *id,
                            ((r.0 + x) as i32, r.1 as i32, (r.2 + x) as i32, r.3 as i32),
                            ground,
                        )
                        .expect("known");
                }
                _ => {}
            }
        }
        // A resize draws everything, as the host does; other frames draw some rectangles.
        let all = (0, 0, win.0, win.1);
        let presented: Vec<DevRect> = if resized || step == 0 {
            vec![all]
        } else {
            touched
                .into_iter()
                .chain((0..rng.next(3)).map(|_| rng.rect(win.0, win.1)))
                .collect()
        };
        let shown: Vec<(Placed, bool)> = ids
            .iter()
            .zip(over)
            .filter_map(|(id, over)| Some((slots.wanted(*id)?, over)))
            .collect();
        let plan = sim.frame(&mut slots, win, &presented, &shown, rng.next(4) != 0);
        if sim.size != win {
            // Nothing was ever asked of the system (no layer shown yet).
            continue;
        }
        sim.check(&shown, plan.whole, &format!("step {step}"));
    }
}

// ---- pixels ------------------------------------------------------------------------------------

/// A frame with a slot painted by [`paint_slot`] and an overlay drawn over part of it.
fn painted(ground: Rgb) -> (Bitmap, WideRect) {
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(120, 80);
    bmp.clear([200, 200, 200]);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
    let d = paint_slot(
        &mut p,
        (0, 0, 120, 80),
        crate::gfx::Rect::new(20.0, 10.0, 80.0, 60.0),
        ground,
    )
    .expect("a slot with area");
    // An opaque box and a blended band over the slot.
    p.fill(
        crate::gfx::Rect::new(30.0, 20.0, 20.0, 20.0),
        [250, 250, 250],
    );
    p.fill_a(
        crate::gfx::Rect::new(60.0, 20.0, 20.0, 20.0),
        [0, 0, 0],
        0.5,
    );
    (bmp, d)
}

fn pixel(bmp: &Bitmap, x: usize, y: usize) -> [u8; 4] {
    let o = (y * bmp.width as usize + x) * 4;
    [
        bmp.pixels[o],
        bmp.pixels[o + 1],
        bmp.pixels[o + 2],
        bmp.pixels[o + 3],
    ]
}

#[test]
fn painting_a_slot_fills_the_ground_and_opens_it_inside_the_clips_only() {
    let (bmp, d) = painted(G);
    assert_eq!(d, (20, 10, 100, 70));
    assert_eq!(pixel(&bmp, 25, 15), [G[2], G[1], G[0], 0]);
    assert_eq!(
        pixel(&bmp, 10, 15),
        [200, 200, 200, 255],
        "outside the slot"
    );
    assert_eq!(
        pixel(&bmp, 35, 25),
        [250, 250, 250, 255],
        "an opaque overlay"
    );
    assert_eq!(
        pixel(&bmp, 65, 25),
        [20, 20, 20, 128],
        "a blended overlay: its colour over the ground, and its own alpha"
    );
    // A frame clip and a painter clip each cut the fill and the mark.
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(120, 80);
    bmp.clear([200, 200, 200]);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
    p.clip(crate::gfx::Rect::new(0.0, 0.0, 60.0, 80.0));
    let slot = crate::gfx::Rect::new(20.0, 10.0, 80.0, 60.0);
    assert_eq!(
        paint_slot(&mut p, (0, 0, 120, 40), slot, G),
        Some((20, 10, 100, 70))
    );
    assert_eq!(pixel(&bmp, 25, 15), [G[2], G[1], G[0], 0]);
    assert_eq!(
        pixel(&bmp, 70, 15),
        [200, 200, 200, 255],
        "outside the painter's clip"
    );
    // Filled (the painter's clip allows it) but outside the frame's rectangle: not opened.
    assert_eq!(pixel(&bmp, 25, 50), [G[2], G[1], G[0], 255]);
}

/// A frame whose left 40 px are frosted chrome (marked, as an application with a backdrop
/// leaves them), with a slot beside it when `slot` says so, and then two pictures laid over
/// both: one squeezed on the spot ([`Painter::image`](crate::gfx::Painter::image)) and one
/// from prepared pixels (`blit_rgba`), each with an opaque half and a half at alpha 128.
fn pictures_over(slot: bool) -> Bitmap {
    let rect = crate::gfx::Rect::new;
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(120, 80);
    bmp.clear([200, 200, 200]);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
    p.fill(rect(0.0, 0.0, 40.0, 80.0), [60, 60, 70]);
    frost::mark(p.bmp, (0, 0, 40, 80));
    if slot {
        paint_slot(&mut p, (0, 0, 120, 80), rect(40.0, 0.0, 80.0, 80.0), G).expect("a slot");
    }
    // 20 x 10, red; the right half at alpha 128.
    let pic: Vec<u8> = (0..200)
        .flat_map(|i| [220, 30, 30, if i % 20 < 10 { 255 } else { 128 }])
        .collect();
    // Squeezed on the spot to twice its size, across the chrome's edge and into the slot.
    p.image(&pic, 20, 10, rect(30.0, 10.0, 40.0, 20.0), 0.0, 1.0);
    p.image(&pic, 20, 10, rect(70.0, 10.0, 40.0, 20.0), 0.0, 1.0);
    // Prepared pixels, in the chrome and in the slot.
    let ready = crate::gfx::prepare_image(&pic, 20, 10, 20, 10, 0.0).expect("pixels");
    p.blit_rgba(&ready, 20, 10, 10, 50, 120, 80, 1.0);
    p.blit_rgba(&ready, 20, 10, 70, 50, 120, 80, 1.0);
    bmp
}

#[test]
fn an_opaque_picture_over_a_slot_is_the_toolkit_s_own_pixel_and_a_blended_one_is_keyed() {
    let bmp = pictures_over(true);
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots.place(id, (40, 0, 120, 80), G).expect("placed");
    slots.plan((120, 80), &[(0, 0, 120, 80)], true);
    let mut out = Vec::new();
    // The opaque halves, squeezed (first two) and prepared (last): no longer the slot's ground.
    for (x, y) in [(45, 15), (75, 15), (75, 55)] {
        assert_eq!(pixel(&bmp, x, y), [30, 30, 220, 255], "at {x},{y}");
        assert!(!open_at(&bmp, &slots, x as i64, y as i64), "at {x},{y}");
        assert!(keyed(
            &bmp,
            (x as u32, y as u32, x as u32 + 1, y as u32 + 1),
            G,
            &mut out
        ));
        assert_eq!(out, [0xffdc_1e1e], "at {x},{y}: sent as it was drawn");
    }
    // The halves at alpha 128 are blended drawing: they carry that alpha, and go to the
    // front surface as half of the picture's red.
    for (x, y) in [(95, 15), (85, 55)] {
        let a = pixel(&bmp, x, y)[3];
        assert!((127..=129).contains(&a), "at {x},{y}: alpha {a}");
        let one = (x as u32, y as u32, x as u32 + 1, y as u32 + 1);
        assert!(keyed(&bmp, one, G, &mut out));
        let [b, g, r, a] = out[0].to_le_bytes();
        assert!((127..=129).contains(&a), "at {x},{y}: {:#x}", out[0]);
        assert!(
            (108..=112).contains(&r) && (13..=17).contains(&g) && (13..=17).contains(&b),
            "at {x},{y}: {:#x}",
            out[0]
        );
        assert!(!open_at(&bmp, &slots, x as i64, y as i64), "at {x},{y}");
    }
    // Open ground beside them is the content's still.
    assert!(open_at(&bmp, &slots, 60, 40));
}

#[test]
fn a_picture_outside_every_slot_leaves_the_fourth_byte_alone_slots_or_none() {
    // The chrome's own mark is not the layers' to take: an opaque picture over frosted chrome
    // stays marked, with a slot in the frame and without one.
    for slot in [false, true] {
        let bmp = pictures_over(slot);
        for (x, y) in [(35, 15), (15, 55), (25, 55)] {
            assert_eq!(pixel(&bmp, x, y)[3], frost::MARK, "slot {slot} at {x},{y}");
        }
    }
    // And a frame without a slot is, byte for byte, what the pictures alone make of it: the
    // same drawing with the fourth byte put back by hand shows nothing else was written.
    let with = pictures_over(false);
    let mut by_hand = pictures_over(false);
    for (i, px) in by_hand.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        px[3] = if i % 120 < 40 { frost::MARK } else { 255 };
    }
    assert_eq!(with.pixels, by_hand.pixels);
    // What the window is given for it, with the chrome's key and without.
    let key = frost::Key::new([60, 60, 70], 0);
    for key in [None, Some(&key)] {
        let (_, sent) = crate::host::frame::rect_pixels(&with, (0, 0, 120, 80), key).expect("in");
        let (_, want) =
            crate::host::frame::rect_pixels(&by_hand, (0, 0, 120, 80), key).expect("in");
        assert_eq!(sent, want);
    }
}

#[test]
fn a_slot_of_nonsense_paints_nothing() {
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(40, 30);
    bmp.clear([9, 9, 9]);
    let before = bmp.pixels.clone();
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.5);
    let r = crate::gfx::Rect::new;
    for slot in [
        r(f32::NAN, 0.0, 10.0, 10.0),
        r(0.0, 0.0, f32::INFINITY, 10.0),
        r(0.0, f32::NEG_INFINITY, 10.0, 10.0),
        r(5.0, 5.0, 0.0, 10.0),
        r(5.0, 5.0, 10.0, -3.0),
        r(5.0, 5.0, 0.1, 0.1),
    ] {
        assert_eq!(
            paint_slot(&mut p, (0, 0, 40, 30), slot, G),
            None,
            "{slot:?}"
        );
    }
    assert_eq!(bmp.pixels, before);
}

#[test]
fn a_keyed_block_laid_back_over_its_ground_is_the_frame_as_it_was_drawn() {
    for ground in [G, [128, 128, 128], [245, 245, 245]] {
        let (bmp, _) = painted(ground);
        let mut out = Vec::new();
        for r in [
            (0u32, 0u32, 120u32, 80u32),
            (20, 10, 100, 70),
            (55, 15, 85, 45),
            (0, 0, 20, 10),
        ] {
            assert!(keyed(&bmp, r, ground, &mut out));
            let w = (r.2 - r.0) as usize;
            for (i, &px) in out.iter().enumerate() {
                let (x, y) = (r.0 as usize + i % w, r.1 as usize + i / w);
                let [b, g, red, a] = px.to_le_bytes();
                // A premultiplied pixel: no colour above its alpha.
                assert!(b <= a && g <= a && red <= a, "{px:#x} at {x},{y}");
                let frame = pixel(&bmp, x, y);
                assert_eq!(a, frame[3], "the alpha is the frame's own, at {x},{y}");
                let under =
                    |c: u8, k: u8| u32::from(c) + (u32::from(255 - a) * u32::from(k) + 127) / 255;
                let back = [
                    under(b, ground[2]),
                    under(g, ground[1]),
                    under(red, ground[0]),
                ];
                for (c, (&have, want)) in frame[..3].iter().zip(back).enumerate() {
                    assert!(
                        u32::from(have).abs_diff(want) <= 1,
                        "{ground:?} {r:?} at {x},{y} channel {c}: {have} drawn, {want} back"
                    );
                }
            }
        }
    }
}

#[test]
fn a_keyed_block_is_clear_on_open_ground_opaque_under_an_overlay_and_thin_under_a_blend() {
    let (bmp, _) = painted(G);
    let mut out = Vec::new();
    assert!(!keyed(&bmp, (22, 12, 28, 18), G, &mut out), "open ground");
    assert!(out.iter().all(|&px| px == 0) && out.len() == 36);
    assert!(keyed(&bmp, (30, 20, 50, 40), G, &mut out));
    assert!(out.iter().all(|&px| px == 0xfffa_fafa));
    assert!(keyed(&bmp, (60, 20, 80, 40), G, &mut out));
    // Black at one half over the ground: about half covered, and no lighter than black.
    let a = out[0] >> 24;
    assert!((120..=136).contains(&a), "alpha {a}");
    assert_eq!(out[0] & 0x00ff_ffff, 0);
    // Outside the slot the frame's own pixels pass as they are.
    assert!(keyed(&bmp, (0, 0, 10, 10), G, &mut out));
    assert!(out.iter().all(|&px| px == 0xffc8_c8c8));
}

#[test]
fn a_keyed_block_of_a_rectangle_outside_the_bitmap_is_empty() {
    let (bmp, _) = painted(G);
    let mut out = vec![1, 2, 3];
    for r in [
        (0, 0, 121, 80),
        (0, 0, 120, 81),
        (10, 10, 10, 20),
        (30, 20, 20, 30),
    ] {
        assert!(!keyed(&bmp, r, G, &mut out));
        assert!(out.is_empty());
    }
    let short = Bitmap {
        pixels: vec![0; 8],
        ..Bitmap::new(4, 4)
    };
    assert!(!keyed(&short, (0, 0, 4, 4), G, &mut out));
}

#[test]
fn a_press_is_the_content_s_only_on_a_shown_slot_s_open_ground() {
    let (bmp, d) = painted(G);
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots.place(id, d, G).expect("placed");
    assert!(
        !open_at(&bmp, &slots, 25, 15),
        "not shown until a frame planned it"
    );
    slots.plan((120, 80), &[(0, 0, 120, 80)], true);
    assert!(open_at(&bmp, &slots, 25, 15));
    assert!(!open_at(&bmp, &slots, 35, 25), "under an opaque overlay");
    assert!(!open_at(&bmp, &slots, 65, 25), "under a blended overlay");
    assert!(!open_at(&bmp, &slots, 10, 15), "outside the slot");
    for (x, y) in [
        (-1, 15),
        (25, -1),
        (120, 15),
        (25, 80),
        (i64::MAX, i64::MIN),
    ] {
        assert!(!open_at(&bmp, &slots, x, y));
    }
    slots.hide(id).expect("hidden");
    slots.plan((120, 80), &[(0, 0, 120, 80)], true);
    assert!(
        !open_at(&bmp, &slots, 25, 15),
        "a hidden layer has no content to press"
    );
}

#[test]
fn without_layers_a_press_takes_the_keyboard_back_exactly_as_before() {
    // `None`: the window has no layers. The old rule was the config's `native_children`.
    assert!(press_takes_focus(true, None));
    assert!(!press_takes_focus(false, None));
    // With layers, only a press on open content leaves the keyboard where it is.
    for native_children in [false, true] {
        assert!(press_takes_focus(native_children, Some(false)));
        assert!(!press_takes_focus(native_children, Some(true)));
    }
}

#[test]
fn a_window_has_no_layers_unless_its_config_says_so() {
    let plain = crate::host::Config::new("plain");
    assert!(!plain.layers && !plain.layers_software);
    assert!(crate::host::Config::new("on").layers(true).layers);
    assert!(
        !crate::host::Config::new("off")
            .layers(true)
            .layers(false)
            .layers
    );
    // Asking for the software device alone turns nothing on.
    let software = crate::host::Config::new("software").layers_software(true);
    assert!(!software.layers && software.layers_software);
    #[cfg(any(windows, target_os = "macos"))]
    {
        assert!(for_config(plain.layers, plain.layers_software).is_none());
        assert!(for_config(software.layers, software.layers_software).is_none());
        assert!(for_config(true, false).is_some());
    }
}

#[test]
fn a_slot_s_sides_are_measured_without_overflow_whatever_its_corners() {
    // The widest rectangle two `i32` corners can name: its side is more than an `i32` holds.
    let r = logical((i32::MIN, i32::MIN, i32::MAX, i32::MAX), 2.0);
    assert_eq!((r.x, r.y), (i32::MIN as f32 / 2.0, i32::MIN as f32 / 2.0));
    assert_eq!((r.w, r.h), (2.0f32.powi(31), 2.0f32.powi(31)));
    let r = logical((30, 15, 90, 45), 1.5);
    assert_eq!((r.x, r.y, r.w, r.h), (20.0, 10.0, 40.0, 20.0));
    // A slot of extreme but finite numbers is painted and answered without a panic.
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(40, 30);
    bmp.clear([9, 9, 9]);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.5);
    for slot in [
        crate::gfx::Rect::new(-1.0e30, -1.0e30, 2.0e30, 2.0e30),
        crate::gfx::Rect::new(f32::MIN, f32::MIN, f32::MAX, f32::MAX),
        crate::gfx::Rect::new(-3.0e9, 5.0, 6.0e9, 10.0),
    ] {
        let d = paint_slot(&mut p, (0, 0, 40, 30), slot, G).expect("it has area");
        let mut slots = Slots::default();
        let id = slots.create().expect("a layer");
        slots.place(id, d, G).expect("placed");
        let plan = slots.plan((40, 30), &[(0, 0, 40, 30)], true);
        assert_eq!(plan.moves, vec![(0, Some(d))]);
        let back = logical(d, 1.5);
        assert!(
            back.w > 0.0 && back.h > 0.0 && back.w.is_finite(),
            "{slot:?}"
        );
    }
}

#[test]
fn errors_say_what_refused() {
    for (e, word) in [
        (LayerError::Unsupported, "not supported"),
        (LayerError::Disabled, "Config::layers"),
        (LayerError::UnknownLayer, "no layer"),
        (LayerError::NotDrawing, "draw"),
        (LayerError::TooManyLayers, "most layers"),
        (LayerError::Backdrop, "backdrop"),
        (LayerError::Failed(String::from("0x887a0005")), "0x887a0005"),
    ] {
        assert!(e.to_string().contains(word), "{e}");
    }
}

/// A frame of `SIZE` with `rect` open (alpha 0) and a box of the toolkit's over part of it.
fn open_frame(rect: DevRect, over: DevRect) -> Bitmap {
    let mut bmp = Bitmap::new(SIZE.0, SIZE.1);
    bmp.clear([96, 96, 96]);
    let w = SIZE.0 as usize;
    for y in rect.1..rect.3 {
        for x in rect.0..rect.2 {
            let i = (y as usize * w + x as usize) * 4;
            let inside_box = x >= over.0 && x < over.2 && y >= over.1 && y < over.3;
            bmp.pixels[i + 3] = if inside_box { 255 } else { 0 };
        }
    }
    bmp
}

#[test]
fn open_layer_at_answers_what_the_frame_s_alpha_says_at_every_pixel() {
    let slot: WideRect = (20, 10, 140, 90);
    let (mut slots, id) = one_placed(slot);
    let bmp = open_frame((20, 10, 140, 90), (60, 30, 100, 50));
    let plan = slots.plan(SIZE, &[ALL], true);
    for up in &plan.uploads {
        slots.note_open(up.slot, up.rect, &bmp);
    }
    for y in -2..SIZE.1 as i64 + 2 {
        for x in -2..SIZE.0 as i64 + 2 {
            let want = open_at(&bmp, &slots, x, y).then_some((id, slot));
            assert_eq!(slots.open_layer_at(x, y), want, "at {x},{y}");
        }
    }
    assert_eq!(slots.open_layer_at(25, 15), Some((id, slot)));
    assert_eq!(slots.open_layer_at(70, 40), None);
}

#[test]
fn open_layer_at_knows_nothing_of_a_slot_until_a_frame_has_told_about_its_place() {
    let (mut slots, id) = one_placed((20, 10, 140, 90));
    let bmp = open_frame((20, 10, 140, 90), (0, 0, 0, 0));
    let plan = slots.plan(SIZE, &[ALL], true);
    for up in &plan.uploads {
        slots.note_open(up.slot, up.rect, &bmp);
    }
    assert_eq!(slots.open_layer_at(30, 20), Some((id, (20, 10, 140, 90))));
    // Moved, and the frame drew none of the new place: nothing is known there yet.
    slots.place(id, (30, 10, 150, 90), G).expect("placed");
    slots.plan(SIZE, &[], true);
    assert_eq!(slots.open_layer_at(40, 20), None);
    // Hidden: nothing.
    slots.hide(id).expect("hidden");
    slots.plan(SIZE, &[], true);
    assert_eq!(slots.open_layer_at(40, 20), None);
}

#[test]
fn of_two_overlapping_slots_the_later_answers_and_a_block_outside_notes_nothing() {
    let mut slots = Slots::default();
    let a = slots.create().expect("a");
    let b = slots.create().expect("b");
    slots.place(a, (10, 10, 100, 100), G).expect("placed");
    slots.place(b, (50, 10, 150, 100), G).expect("placed");
    let bmp = open_frame((10, 10, 150, 100), (0, 0, 0, 0));
    let plan = slots.plan(SIZE, &[ALL], true);
    for up in &plan.uploads {
        slots.note_open(up.slot, up.rect, &bmp);
    }
    assert_eq!(slots.open_layer_at(20, 20), Some((a, (10, 10, 100, 100))));
    assert_eq!(slots.open_layer_at(60, 20), Some((b, (50, 10, 150, 100))));
    assert_eq!(slots.open_layer_at(120, 20), Some((b, (50, 10, 150, 100))));
    // Nonsense in: nothing out, no panic.
    slots.note_open(9, (0, 0, 10, 10), &bmp);
    slots.note_open(0, (500, 500, 900, 900), &bmp);
    slots.note_open(0, (0, 0, 10, 10), &Bitmap::new(1, 1));
    assert_eq!(slots.open_layer_at(i64::MIN, i64::MAX), None);
    assert_eq!(slots.open_layer_at(-1, 20), None);
}

#[test]
fn the_slot_alone_answers_at_the_top_most_placed_layer_and_hidden_ones_hold_nothing() {
    let mut slots = Slots::default();
    let a = slots.create().expect("a");
    let b = slots.create().expect("b");
    slots.place(a, (10, 10, 100, 100), G).expect("placed");
    slots.place(b, (50, 10, 150, 100), G).expect("placed");
    // Placed, not yet planned or drawn: the slot as the application placed it answers.
    assert_eq!(slots.at(10, 10), Some((a, (10, 10, 100, 100))));
    assert_eq!(slots.at(60, 20), Some((b, (50, 10, 150, 100))));
    assert_eq!(slots.at(149, 99), Some((b, (50, 10, 150, 100))));
    assert_eq!(slots.at(150, 20), None, "the far edge is not in");
    assert_eq!(slots.at(9, 20), None);
    // Against the plain overlap test of every slot, later first.
    let rects = [(a, (10, 10, 100, 100)), (b, (50, 10, 150, 100))];
    for y in -2..120 {
        for x in -2..170 {
            let want = rects
                .iter()
                .rev()
                .find(|(_, r)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3)
                .map(|&(id, r)| (id, r));
            assert_eq!(slots.at(i64::from(x), i64::from(y)), want, "at {x},{y}");
        }
    }
    slots.hide(b).expect("hidden");
    assert_eq!(slots.at(60, 20), Some((a, (10, 10, 100, 100))));
    assert_eq!(slots.at(120, 20), None);
    assert_eq!(slots.at(i64::MIN, i64::MAX), None);
}

#[test]
fn capabilities_are_the_window_s_layers_on_each_system_and_nothing_without_config_layers() {
    assert_eq!(capabilities(false), LayerCapabilities::default());
    let on = capabilities(true);
    if cfg!(windows) {
        assert!(on.embedding && on.system && on.rounded_clip && on.front && on.hold);
        assert!(
            !on.pixels,
            "Windows shows the content by the system's compositor"
        );
    } else if cfg!(target_os = "macos") {
        // the shared runner with AppKit's layers: no rounded cut, no hold there
        assert!(on.embedding && on.system && on.front);
        assert!(!on.pixels && !on.rounded_clip && !on.hold);
    } else if cfg!(target_os = "linux") {
        // the pixel route: the content is laid into the frame, nothing of the system's
        assert!(on.embedding && on.pixels && on.front);
        assert!(!on.system && !on.rounded_clip && !on.hold);
    } else {
        assert_eq!(on, LayerCapabilities::default());
    }
}

// ---- rounded slots -----------------------------------------------------------------------------

#[test]
fn a_rounded_slot_moves_with_its_corners_and_a_change_of_radius_alone_moves_it_again() {
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots
        .place_rounded(id, (20, 10, 140, 90), G, 12)
        .expect("placed");
    let plan = slots.plan(SIZE, &[ALL], true);
    assert_eq!(plan.moves, vec![(0, Some((20, 10, 140, 90)))]);
    assert_eq!(plan.rounds, vec![(0, (20, 10, 140, 90), 12)]);
    // At rest: nothing.
    let plan = slots.plan(SIZE, &[], true);
    assert!(plan.moves.is_empty() && plan.rounds.is_empty());
    // The radius alone changes: the visual is set again, rounded anew.
    slots
        .place_rounded(id, (20, 10, 140, 90), G, 6)
        .expect("placed");
    let plan = slots.plan(SIZE, &[], true);
    assert_eq!(plan.rounds, vec![(0, (20, 10, 140, 90), 6)]);
    // Square again: moved (which cuts it square), not rounded.
    slots
        .place_rounded(id, (20, 10, 140, 90), G, 0)
        .expect("placed");
    let plan = slots.plan(SIZE, &[], true);
    assert_eq!(plan.moves, vec![(0, Some((20, 10, 140, 90)))]);
    assert!(plan.rounds.is_empty());
    // The radius is held to half the shorter side.
    slots
        .place_rounded(id, (20, 10, 140, 30), G, 500)
        .expect("placed");
    let plan = slots.plan(SIZE, &[], true);
    assert_eq!(plan.rounds, vec![(0, (20, 10, 140, 30), 10)]);
}

#[test]
fn the_cover_of_a_rounded_corner_follows_a_fine_sampling_of_the_curve() {
    let d: WideRect = (10, 20, 70, 90);
    let r = 12.0f32;
    let inside = |x: f32, y: f32| {
        let (l, t, rr, b) = (
            d.0 as f32 + r,
            d.1 as f32 + r,
            d.2 as f32 - r,
            d.3 as f32 - r,
        );
        let ox = if x < l {
            x - l
        } else if x > rr {
            x - rr
        } else {
            0.0
        };
        let oy = if y < t {
            y - t
        } else if y > b {
            y - b
        } else {
            0.0
        };
        x >= d.0 as f32
            && y >= d.1 as f32
            && x < d.2 as f32
            && y < d.3 as f32
            && ox * ox + oy * oy <= r * r
    };
    for y in d.1 - 2..d.3 + 2 {
        for x in d.0 - 2..d.2 + 2 {
            let n = 16;
            let mut hit = 0;
            for j in 0..n {
                for i in 0..n {
                    let sx = x as f32 + (i as f32 + 0.5) / n as f32;
                    let sy = y as f32 + (j as f32 + 0.5) / n as f32;
                    hit += usize::from(inside(sx, sy));
                }
            }
            let area = hit as f32 / (n * n) as f32;
            let cover = rounded_cover(d, r, x, y);
            assert!(
                (cover - area).abs() <= 0.12,
                "at {x},{y}: {cover} against {area}"
            );
            if area == 0.0 {
                assert_eq!(cover, 0.0, "at {x},{y}");
            }
            if area == 1.0 {
                assert_eq!(cover, 1.0, "at {x},{y}");
            }
        }
    }
}

/// A frame of 120 x 80 over grey with a rounded slot painted at (20, 10) 80 x 60, radius `r`.
fn painted_rounded(r: f32) -> (Bitmap, Option<(WideRect, u32)>) {
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(120, 80);
    bmp.clear([200, 200, 200]);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
    let out = paint_slot_rounded(
        &mut p,
        (0, 0, 120, 80),
        crate::gfx::Rect::new(20.0, 10.0, 80.0, 60.0),
        G,
        r,
    );
    (bmp, out)
}

#[test]
fn a_rounded_slot_opens_inside_its_curve_blends_its_edge_and_leaves_its_corners() {
    let (bmp, out) = painted_rounded(10.0);
    assert_eq!(out, Some(((20, 10, 100, 70), 10)));
    // Inside: open ground.
    assert_eq!(pixel(&bmp, 50, 40), [G[2], G[1], G[0], 0]);
    assert_eq!(
        pixel(&bmp, 20, 40),
        [G[2], G[1], G[0], 0],
        "the straight side"
    );
    // The very corner, outside the curve: what was drawn there, the toolkit's.
    assert_eq!(pixel(&bmp, 20, 10), [200, 200, 200, 255]);
    assert_eq!(pixel(&bmp, 99, 69), [200, 200, 200, 255]);
    // On the curve: between the two, the alpha the share outside, the colour the ground laid
    // over what was there by the share inside.
    let mut edges = 0;
    for y in 10..20 {
        for x in 20..30 {
            let c = rounded_cover((20, 10, 100, 70), 10.0, x, y);
            let px = pixel(&bmp, x as usize, y as usize);
            if c > 0.0 && c < 1.0 {
                edges += 1;
                let want_a = (255.0 * (1.0 - c)).round() as u8;
                assert_eq!(px[3], want_a, "at {x},{y}");
                let want_g = (200.0 * (1.0 - c) + f32::from(G[1]) * c).round() as u8;
                assert_eq!(px[1], want_g, "at {x},{y}");
            }
        }
    }
    assert!(edges > 5, "the curve has blended pixels");
    // Every pixel the frame calls open is inside the curve, and every pixel inside it is open.
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots
        .place_rounded(id, (20, 10, 100, 70), G, 10)
        .expect("placed");
    slots.plan((120, 80), &[(0, 0, 120, 80)], true);
    for y in 0..80 {
        for x in 0..120 {
            let c = rounded_cover((20, 10, 100, 70), 10.0, x, y);
            assert_eq!(
                open_at(&bmp, &slots, x.into(), y.into()),
                c >= 1.0,
                "at {x},{y}"
            );
        }
    }
}

#[test]
fn a_rounded_slot_of_no_radius_is_the_square_slot_pixel_for_pixel() {
    let square = {
        let mut gfx = crate::gfx::Gfx::new();
        let mut bmp = Bitmap::new(120, 80);
        bmp.clear([200, 200, 200]);
        let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
        let slot = crate::gfx::Rect::new(20.0, 10.0, 80.0, 60.0);
        assert!(paint_slot(&mut p, (0, 0, 120, 80), slot, G).is_some());
        bmp
    };
    for r in [0.0, 0.4, -3.0, f32::NAN, f32::INFINITY] {
        let (bmp, out) = painted_rounded(r);
        if r.is_infinite() {
            // Held to half the shorter side.
            assert_eq!(out, Some(((20, 10, 100, 70), 30)));
            continue;
        }
        assert_eq!(out, Some(((20, 10, 100, 70), 0)), "radius {r}");
        assert_eq!(bmp.pixels, square.pixels, "radius {r}");
    }
    // A slot of nonsense paints nothing, rounded or not.
    let mut gfx = crate::gfx::Gfx::new();
    let mut bmp = Bitmap::new(20, 20);
    let mut p = crate::gfx::Painter::new(&mut bmp, &mut gfx, 1.0);
    let bad = crate::gfx::Rect::new(f32::NAN, 0.0, 10.0, 10.0);
    assert_eq!(
        paint_slot_rounded(&mut p, (0, 0, 20, 20), bad, G, 4.0),
        None
    );
}

/// What noting the open pixels adds to keying a whole-frame upload of a large slot: prints
/// both, milliseconds a frame. Run by hand (`--ignored --nocapture`, release).
#[test]
#[ignore]
fn note_open_cost() {
    let (w, h) = (2560u32, 1440u32);
    let slot: WideRect = (100, 80, 2460, 1360);
    let mut bmp = Bitmap::new(w, h);
    bmp.clear([96, 96, 96]);
    // Open ground with a card and a shadowed band over part of it.
    for y in slot.1..slot.3 {
        for x in slot.0..slot.2 {
            let i = (y as usize * w as usize + x as usize) * 4;
            let a = if (900..1300).contains(&x) && (300..700).contains(&y) {
                255
            } else if (300..340).contains(&y) {
                90
            } else {
                0
            };
            bmp.pixels[i + 3] = a;
        }
    }
    let mut slots = Slots::default();
    let id = slots.create().expect("a layer");
    slots.place(id, slot, G).expect("placed");
    let plan = slots.plan((w, h), &[(0, 0, w, h)], true);
    let dev: DevRect = (slot.0 as u32, slot.1 as u32, slot.2 as u32, slot.3 as u32);
    let mut scratch = Vec::new();
    let n = 40;
    let t = std::time::Instant::now();
    for _ in 0..n {
        for up in &plan.uploads {
            std::hint::black_box(keyed(&bmp, up.rect, G, &mut scratch));
        }
    }
    let key = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
    let t = std::time::Instant::now();
    for _ in 0..n {
        for up in &plan.uploads {
            slots.note_open(up.slot, up.rect, &bmp);
        }
    }
    let note = t.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
    println!(
        "slot {}x{}: keyed {key:.3} ms, note_open {note:.3} ms a frame ({} blocks)",
        dev.2 - dev.0,
        dev.3 - dev.1,
        plan.uploads.len()
    );
    assert_eq!(slots.open_layer_at(200, 200), Some((id, slot)));
}

#[test]
fn a_row_s_open_bits_are_written_a_word_at_a_time_as_bit_by_bit() {
    // Against the plain way: one bit a pixel, set or cleared, on pseudo-random rows that
    // start and end anywhere in a word, over bits that held anything before.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        seed >> 33
    };
    for _ in 0..400 {
        let len = 1 + (next() % 300) as usize;
        let words = 8;
        let start = (next() % (words as u64 * 64 - len as u64).max(1)) as usize;
        let px: Vec<[u8; 4]> = (0..len)
            .map(|_| {
                [
                    0,
                    0,
                    0,
                    if next() % 3 == 0 {
                        0
                    } else {
                        (next() % 256) as u8
                    },
                ]
            })
            .collect();
        let before: Vec<u64> = (0..words).map(|_| next() << 31 ^ next()).collect();
        let mut fast = before.clone();
        note_row(&mut fast, start, &px);
        let mut plain = before;
        for (k, p) in px.iter().enumerate() {
            let i = start + k;
            if i / 64 < plain.len() {
                if p[3] == 0 {
                    plain[i / 64] |= 1 << (i % 64);
                } else {
                    plain[i / 64] &= !(1 << (i % 64));
                }
            }
        }
        assert_eq!(fast, plain, "start {start}, len {len}");
    }
    // Past the end: nothing written, no panic.
    let mut short = vec![0u64; 1];
    note_row(&mut short, 60, &[[0, 0, 0, 0]; 10]);
    assert_eq!(short, vec![0xf000_0000_0000_0000]);
}

#[test]
fn a_hold_lasts_at_most_max_hold_from_the_draw() {
    let now = std::time::Instant::now();
    let soon = now + std::time::Duration::from_millis(100);
    assert_eq!(hold_limit(soon, now), soon);
    let far = now + std::time::Duration::from_secs(3600);
    assert_eq!(hold_limit(far, now), now + MAX_HOLD);
    assert_eq!(MAX_HOLD, std::time::Duration::from_millis(500));
    // An instant already past is kept: the hold is due at once.
    let past = now
        .checked_sub(std::time::Duration::from_millis(5))
        .unwrap_or(now);
    assert_eq!(hold_limit(past, now), past);
}

#[test]
fn opening_a_rounded_slot_computes_the_curve_only_in_its_corners_and_matches_every_pixel() {
    // Against the plain way: the cover of every pixel of the cut.
    fn plain(bmp: &mut Bitmap, d: WideRect, cut: WideRect, r: f32, ground: Rgb) {
        let (w, h) = (bmp.width as i32, bmp.height as i32);
        let stride = bmp.width as usize;
        let g = [ground[2], ground[1], ground[0]];
        for y in cut.1.clamp(0, h)..cut.3.clamp(0, h) {
            for x in cut.0.clamp(0, w)..cut.2.clamp(0, w) {
                let cover = rounded_cover(d, r, x, y);
                if cover <= 0.0 {
                    continue;
                }
                let i = (y as usize * stride + x as usize) * 4;
                let px = &mut bmp.pixels[i..i + 4];
                if cover >= 1.0 {
                    px[..3].copy_from_slice(&g);
                    px[3] = 0;
                    continue;
                }
                for c in 0..3 {
                    let v = f32::from(px[c]) * (1.0 - cover) + f32::from(g[c]) * cover;
                    px[c] = v.round().clamp(0.0, 255.0) as u8;
                }
                px[3] = (f32::from(px[3]) * (1.0 - cover)).round() as u8;
            }
        }
    }
    let d: WideRect = (20, 10, 100, 70);
    for r in [1u32, 4, 10, 30] {
        for cut in [d, (0, 0, 120, 80), (25, 12, 60, 40), (90, 60, 130, 90)] {
            let mut a = Bitmap::new(120, 80);
            a.clear([200, 150, 100]);
            let mut b = a.clone();
            open_rounded(&mut a, d, cut, r as f32, G);
            plain(&mut b, d, cut, r as f32, G);
            assert!(a.pixels == b.pixels, "radius {r}, cut {cut:?}");
        }
    }
}

#[test]
fn a_layer_s_id_is_found_by_its_place_and_no_place_past_the_last_names_one() {
    let mut slots = Slots::default();
    let a = slots.create().expect("a");
    let b = slots.create().expect("b");
    assert_eq!(slots.id_at(0), Some(a));
    assert_eq!(slots.id_at(1), Some(b));
    assert_eq!(slots.id_at(2), None);
    slots.remove(a);
    assert_eq!(slots.id_at(0), Some(b));
    assert_eq!(slots.id_at(1), None);
}

#[test]
fn a_content_press_s_button_is_appkit_s_number_and_any_other_number_is_none() {
    use crate::host::Button;
    let want = [
        Button::Left,
        Button::Right,
        Button::Middle,
        Button::Back,
        Button::Forward,
    ];
    for (n, b) in want.into_iter().enumerate() {
        assert_eq!(content_button(n as u8), Some(b));
    }
    for n in 5..=u8::MAX {
        assert_eq!(content_button(n), None);
    }
}
