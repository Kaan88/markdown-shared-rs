#![allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)] // the API takes a slice of ranges, and empty and reversed ones are what is tested

use super::support::*;
use super::*;
use std::rc::Rc;

const TEXT: &str = "the same text every time";

fn ask(
    cache: &mut RichLayouts,
    g: &mut crate::gfx::Gfx,
    (id, revision): (u64, u64),
    width: f32,
    scale: f32,
    style: BlockStyle,
) -> Rc<RichBlock> {
    cache.layout(g, id, revision, width, scale, &BlockText::new(TEXT, style))
}

#[test]
fn a_block_asked_for_again_with_the_same_key_is_not_shaped_again() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let a = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    let b = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    assert!(Rc::ptr_eq(&a, &b));
    assert_eq!(c.shapes(), 1);
    assert_eq!(c.len(), 1);
    assert!(!c.is_empty());
}

#[test]
fn each_part_of_the_key_makes_a_miss() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let base = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    let others = [
        ask(&mut c, &mut g, (2, 1), 120.0, 1.0, style()),
        ask(&mut c, &mut g, (1, 1), 121.0, 1.0, style()),
        ask(&mut c, &mut g, (1, 1), 120.0, 1.5, style()),
        ask(&mut c, &mut g, (1, 2), 120.0, 1.0, style()),
    ];
    assert_eq!(c.shapes(), 5, "the base and one new shape for each part");
    for (i, o) in others.iter().enumerate() {
        assert!(!Rc::ptr_eq(&base, o), "part {i}");
    }
    // The newer revision replaced both scales at the same width.
    assert_eq!(c.len(), 3);
    assert!(c.cached(1, 1, 120.0, 1.0).is_none());
    assert!(c.cached(1, 1, 120.0, 1.5).is_none());
    let again = ask(&mut c, &mut g, (1, 2), 120.0, 1.0, style());
    assert!(Rc::ptr_eq(&again, &others[3]));
    assert_eq!(c.shapes(), 5);
}

#[test]
fn a_change_of_style_at_the_same_key_shapes_again_and_replaces_the_old_block() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let light = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    let dark_style = BlockStyle::new(16.0, [240, 240, 240], [130, 170, 255]);
    let dark = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, dark_style);
    assert!(!Rc::ptr_eq(&light, &dark));
    assert_eq!(c.shapes(), 2);
    assert_eq!(c.len(), 1, "the theme that was left is not kept");
    let again = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, dark_style);
    assert!(Rc::ptr_eq(&dark, &again));
    // The size, the weight, the alignment and the line height are style too.
    let bigger = BlockStyle::new(17.0, [10, 10, 10], [0, 0, 200]);
    assert!(!Rc::ptr_eq(
        &ask(&mut c, &mut g, (1, 1), 120.0, 1.0, bigger),
        &again
    ));
    let centred = bigger.align(Align::Center);
    assert!(!Rc::ptr_eq(
        &ask(&mut c, &mut g, (1, 1), 120.0, 1.0, centred),
        &again
    ));
    assert_eq!(c.shapes(), 4);
}

#[test]
fn a_cached_block_is_found_without_a_gfx_and_only_by_its_whole_key() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    assert!(c.cached(1, 1, 120.0, 1.0).is_none());
    let a = ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    assert!(Rc::ptr_eq(&c.cached(1, 1, 120.0, 1.0).unwrap(), &a));
    assert!(c.cached(1, 2, 120.0, 1.0).is_none());
    assert!(c.cached(1, 1, 119.0, 1.0).is_none());
    assert!(c.cached(1, 1, 120.0, 2.0).is_none());
    assert!(c.cached(2, 1, 120.0, 1.0).is_none());
    assert!(c.cached(1, 1, f32::NAN, 1.0).is_none());
}

#[test]
fn forget_drops_every_block_of_one_id_and_clear_drops_all() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let keep = ask(&mut c, &mut g, (2, 1), 120.0, 1.0, style());
    for revision in 1..=3 {
        ask(&mut c, &mut g, (1, revision), 120.0, 1.0, style());
    }
    ask(&mut c, &mut g, (1, 1), 80.0, 2.0, style());
    assert_eq!(c.len(), 3);
    c.forget(1);
    assert_eq!(c.len(), 1);
    assert!(c.cached(1, 2, 120.0, 1.0).is_none());
    assert!(Rc::ptr_eq(&c.cached(2, 1, 120.0, 1.0).unwrap(), &keep));
    c.forget(99);
    assert_eq!(c.len(), 1);
    c.clear();
    assert!(c.is_empty());
    assert!(c.cached(2, 1, 120.0, 1.0).is_none());
}

#[test]
fn the_cache_turns_over_by_the_megabyte_and_a_block_asked_for_again_survives() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let kept = ask(&mut c, &mut g, (0, 1), 300.0, 1.0, style());
    let big = "word ".repeat(80_000); // 400 KB
    let t = BlockText::new(&big, style());
    for id in 1..=8u64 {
        c.layout(&mut g, id, 1, 300.0, 1.0, &t);
        // Drawn every frame: asked for again, it moves to the newest generation.
        assert!(Rc::ptr_eq(
            &ask(&mut c, &mut g, (0, 1), 300.0, 1.0, style()),
            &kept
        ));
    }
    assert_eq!(
        c.shapes(),
        9,
        "the small block was shaped once, the big ones once each"
    );
    assert!(
        c.cached(1, 1, 300.0, 1.0).is_none(),
        "a block not asked for again is gone after two turnovers"
    );
    assert!(c.cached(8, 1, 300.0, 1.0).is_some());
    assert!(c.len() < 9);
}

#[test]
fn empty_blocks_count_toward_cache_turnover_and_hits_keep_their_layout() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let empty = BlockText::new("", style());
    let keep = c.layout(&mut g, 0, 1, 100.0, 1.0, &empty);
    for id in 1..=4096 {
        c.layout(&mut g, id, 1, 100.0, 1.0, &empty);
        assert!(Rc::ptr_eq(
            &keep,
            &c.layout(&mut g, 0, 1, 100.0, 1.0, &empty)
        ));
    }
    assert_eq!(c.shapes(), 4097);
    assert!(c.cached(1, 1, 100.0, 1.0).is_none());
    assert!(c.cached(4096, 1, 100.0, 1.0).is_some());
}

#[test]
fn a_new_revision_discards_earlier_revisions_at_its_width_in_both_generations() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    ask(&mut c, &mut g, (1, 1), 120.0, 1.0, style());
    let other_width = ask(&mut c, &mut g, (1, 1), 121.0, 1.0, style());
    // Exceed the turnover budget without shaping a megabyte of glyphs.
    let big = "a".repeat(1 << 20);
    c.layout(&mut g, 2, 1, 0.0, 1.0, &BlockText::new(&big, style()));
    ask(&mut c, &mut g, (1, 1), 120.0, 2.0, style());
    assert!(c.cached(1, 1, 120.0, 1.0).is_some());
    assert!(c.cached(1, 1, 120.0, 2.0).is_some());

    let newest = ask(&mut c, &mut g, (1, 2), 120.0, 1.5, style());
    assert!(c.cached(1, 1, 120.0, 1.0).is_none());
    assert!(c.cached(1, 1, 120.0, 2.0).is_none());
    assert!(Rc::ptr_eq(
        &newest,
        &ask(&mut c, &mut g, (1, 2), 120.0, 1.5, style())
    ));
    assert!(Rc::ptr_eq(
        &other_width,
        &ask(&mut c, &mut g, (1, 1), 121.0, 1.0, style())
    ));
}

#[test]
fn a_width_or_scale_that_is_not_a_usable_number_gives_a_block_of_no_height() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let bad = [
        (f32::NAN, 1.0),
        (0.0, 1.0),
        (-5.0, 1.0),
        (100.0, f32::NAN),
        (100.0, 0.0),
        (100.0, -1.0),
        (100.0, f32::INFINITY),
        (f32::NAN, f32::NAN),
    ];
    for (w, s) in bad {
        let t = BlockText::new("some text", style());
        let b = c.layout(&mut g, 1, 1, w, s, &t);
        assert_eq!(b.height(), 0.0, "width {w} scale {s}");
        assert_eq!(b.width(), 0.0);
        assert!(b.lines().is_empty());
        assert_eq!(b.text_len(), 9);
        assert_eq!(b.hit_test(f32::NAN, 3.0), Caret::default());
        assert_eq!(b.hit_exact(1.0, 1.0), None);
        let r = b.caret_rect(Caret::at(4));
        assert!(r.x.is_finite() && r.w > 0.0 && r.h == 0.0);
        assert_eq!(b.caret_line_box(Caret::at(4)).h, 0.0);
        assert!(b.range_rects(&[0..5]).iter().all(Vec::is_empty));
        assert_eq!(b.line_of(Caret::at(3)), 0);
    }
    assert_eq!(c.shapes(), 0, "nothing was shaped for any of them");
}

#[test]
fn an_infinite_width_does_not_wrap_and_a_huge_scale_still_shapes() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    let long = "word ".repeat(200);
    let t = BlockText::new(&long, style());
    let flat = c.layout(&mut g, 1, 1, f32::INFINITY, 1.0, &t);
    assert_eq!(flat.lines().len(), 1);
    let wrapped = c.layout(&mut g, 1, 1, 200.0, 1.0, &t);
    assert!(wrapped.lines().len() > 5);
    let zoomed = c.layout(&mut g, 1, 1, 200.0, 4.0, &t);
    let drift = (zoomed.height() - wrapped.height()).abs();
    assert!(
        drift < wrapped.height() * 0.2,
        "logical sizes do not depend on the scale: {drift}"
    );
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "another length")]
fn the_same_key_with_a_text_of_another_length_panics_in_a_debug_build() {
    let mut g = gfx();
    let mut c = RichLayouts::new();
    c.layout(&mut g, 1, 1, 100.0, 1.0, &BlockText::new("one", style()));
    c.layout(
        &mut g,
        1,
        1,
        100.0,
        1.0,
        &BlockText::new("one more", style()),
    );
}
