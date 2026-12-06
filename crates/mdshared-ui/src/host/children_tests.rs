//! Regressions in the Windows reveal plan, using fake children and a memory bitmap.

use super::*;

impl Children {
    pub(in crate::host) fn with_fake_adapters(n: usize) -> Self {
        struct Adapter;
        impl SetBounds for Adapter {
            fn set_device_bounds(&self, _: DeviceBounds) -> bool {
                unreachable!("planning does not call the adapter")
            }
        }

        let mut children = Self::with_fakes(n);
        for child in &mut children.children {
            child.adapter = Some(Rc::new(Adapter));
        }
        children
    }
}

fn shown(x: i32, y: i32, width: i32, height: i32) -> Placement {
    Placement::Shown(DeviceBounds {
        x,
        y,
        width,
        height,
    })
}

#[test]
fn both_kinds_of_child_copy_bits_by_default_and_can_opt_in_to_strips() {
    let client = (200, 100);
    let slot = Rect::new(30.0, 10.0, 40.0, 30.0);
    for mut children in [Children::with_fakes(1), Children::with_fake_adapters(1)] {
        let with_adapter = children.children[0].adapter.is_some();
        let id = children.ids()[0];
        children.children[0].frame.applied = Some(shown(10, 10, 40, 30));
        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        assert_eq!(plan.reveal.rects, [(30, 10, 70, 40)]);
        assert!(
            plan.reveal.strips.is_empty(),
            "with adapter: {with_adapter}"
        );
        assert!(plan.reveal.copy_bits(0));

        children
            .set_order(id, PresentOrder::RevealWithStrips)
            .unwrap();
        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        assert_eq!(plan.reveal.rects, [(30, 10, 70, 40)]);
        assert_eq!(plan.reveal.strips, [(0, (10, 10, 30, 40))]);
        assert!(!plan.reveal.copy_bits(0));

        children.keep_order_once(id).unwrap();
        children.place(id, slot, Visibility::Shown).unwrap();
        let plan = children.plan(1.0, client);
        assert!(plan.reveal.is_empty());
        assert!(plan.reveal.copy_bits(0));
    }
}

#[test]
fn an_adapter_that_opts_out_gets_no_strip_while_the_other_still_does() {
    let mut children = Children::with_fake_adapters(2);
    let ids = children.ids();
    children
        .set_order(ids[0], PresentOrder::MoveThenPresent)
        .unwrap();
    children
        .set_order(ids[1], PresentOrder::RevealWithStrips)
        .unwrap();
    for (i, x) in [0, 100].into_iter().enumerate() {
        children.children[i].frame.applied = Some(shown(x, 0, 40, 30));
        children
            .place(
                ids[i],
                Rect::new(x as f32, 0.0, 20.0, 30.0),
                Visibility::Shown,
            )
            .unwrap();
    }
    let plan = children.plan(1.0, (200, 100));
    assert_eq!(plan.reveal.rects, [(100, 0, 120, 30)]);
    assert_eq!(plan.reveal.strips, [(1, (120, 0, 140, 30))]);
    assert!(plan.reveal.copy_bits(0) && !plan.reveal.copy_bits(1));
}

#[test]
fn children_that_swap_slots_leave_no_exposed_strips() {
    let mut children = Children::with_fake_adapters(2);
    let ids = children.ids();
    children.children[0].frame.applied = Some(shown(10, 10, 40, 30));
    children.children[1].frame.applied = Some(shown(50, 10, 40, 30));
    for (id, x) in ids.into_iter().zip([50.0, 10.0]) {
        children
            .set_order(id, PresentOrder::RevealWithStrips)
            .unwrap();
        children
            .place(id, Rect::new(x, 10.0, 40.0, 30.0), Visibility::Shown)
            .unwrap();
    }
    let plan = children.plan(1.0, (200, 100));
    assert!(plan.reveal.strips.is_empty(), "{:?}", plan.reveal.strips);
    assert!(plan.reveal.copy_bits(0) && plan.reveal.copy_bits(1));
}

#[test]
fn a_movers_strip_covers_the_overlap_with_a_leaving_child_and_lifts_both() {
    let mut children = Children::with_fake_adapters(2);
    let ids = children.ids();
    children.children[0].frame.applied = Some(shown(10, 10, 40, 30));
    children.children[1].frame.applied = Some(shown(40, 10, 40, 30));
    children
        .set_order(ids[0], PresentOrder::RevealWithStrips)
        .unwrap();
    children
        .place(ids[0], Rect::new(10.0, 10.0, 20.0, 30.0), Visibility::Shown)
        .unwrap();
    children
        .place(ids[1], Rect::default(), Visibility::Hidden)
        .unwrap();
    let plan = children.plan(1.0, (200, 100));
    assert_eq!(plan.reveal.strips, [(0, (30, 10, 50, 40))]);
    assert!(!plan.reveal.copy_bits(0) && plan.reveal.copy_bits(1));
    let bmp = Bitmap::new(200, 100);
    let mut pass = 0;
    let result = children.reveal_with(&plan, &bmp, None, |_, lifted, pieces| {
        match pass {
            0 => assert_eq!(lifted, &[&children.children[1].native]),
            1 => {
                assert_eq!(lifted.len(), 2);
                assert!(lifted.contains(&&children.children[0].native));
                assert!(lifted.contains(&&children.children[1].native));
                assert_eq!(pieces[0].0, (30, 10, 50, 40));
            }
            _ => unreachable!(),
        }
        pass += 1;
        Some(true)
    });
    assert_eq!((result, pass), (Some(true), 2));
}

#[cfg(windows)]
#[test]
fn a_reveal_skips_a_child_whose_handles_no_longer_resolve() {
    let children = Children::with_fakes(3);
    let plan = Plan::new(vec![(1, None, shown(0, 0, 5, 5))], (10, 10));
    let bmp = Bitmap::new(10, 10);
    let first = &children.children[0].native;
    let second = &children.children[1].native;
    for wrote in [true, false] {
        let mut visited = Vec::new();
        let result = children.reveal_with(&plan, &bmp, None, |native, lifted, pieces| {
            visited.push(*native);
            if native == first {
                native.reveal(lifted, pieces)
            } else {
                // Simulate the result of writing through a resolved pair of handles.
                Some(wrote)
            }
        });
        assert_eq!(visited, [*first, *second]);
        assert_eq!(result, Some(wrote));
    }
}
