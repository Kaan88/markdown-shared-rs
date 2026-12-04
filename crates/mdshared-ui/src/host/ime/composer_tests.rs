//! A scripted window's input method events through the host's own reduction and the styled
//! block's `Composer`, in the orders the systems send them, and the area the host sends to the
//! system as the caller scrolls.

use super::*;
use crate::gfx::Gfx;
use crate::richtext::block::{BlockStyle, BlockText, Composition, RichLayouts};
use crate::richtext::ime::{Composer, ImeOutcome, candidate_area};
use mdshared_text::fixed_fonts;
use std::ops::Range;
use std::path::{Path, PathBuf};

fn script(
    ime: &mut InputMethod,
    c: &mut Composer,
    at: (u64, Range<usize>),
    events: impl IntoIterator<Item = Ime>,
) -> Vec<ImeOutcome> {
    events
        .into_iter()
        .filter_map(|e| ime.event(e))
        .map(|e| c.route(true, &e, at.clone()))
        .collect()
}

fn managed() -> InputMethod {
    let mut ime = InputMethod::default();
    ime.set_focus(Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
    ime.changes(1.0);
    ime
}

#[test]
fn windows_order_escape_disable_and_commit_first_through_the_hosts_events() {
    let at = (1u64, 2usize..2);
    // Enabled, composing, the empty preedit, the commit
    let (mut ime, mut c) = (managed(), Composer::new());
    let out = script(
        &mut ime,
        &mut c,
        at.clone(),
        [
            Ime::Enabled,
            Ime::Preedit("か".into(), Some((3, 3))),
            Ime::Preedit("かな".into(), Some((6, 6))),
            Ime::Preedit(String::new(), None),
            Ime::Commit("家".into()),
        ],
    );
    assert_eq!(out[0], ImeOutcome::Unused);
    assert_eq!(out[1], ImeOutcome::Composing);
    assert_eq!(out[2], ImeOutcome::Composing);
    assert!(matches!(out[3], ImeOutcome::Ended { .. }));
    assert_eq!(
        out[4],
        ImeOutcome::Committed {
            block: 1,
            replace: 2..2,
            text: "家".into()
        }
    );
    // Escape: the empty preedit and nothing else
    let out = script(
        &mut ime,
        &mut c,
        at.clone(),
        [
            Ime::Preedit("か".into(), None),
            Ime::Preedit(String::new(), None),
        ],
    );
    assert!(matches!(out[1], ImeOutcome::Ended { .. }));
    // Disabled in the middle of a composition
    let out = script(
        &mut ime,
        &mut c,
        at.clone(),
        [Ime::Preedit("か".into(), None), Ime::Disabled],
    );
    assert!(matches!(out[1], ImeOutcome::Ended { .. }));
    // a commit before the empty preedit
    let out = script(
        &mut ime,
        &mut c,
        at.clone(),
        [
            Ime::Preedit("か".into(), None),
            Ime::Commit("家".into()),
            Ime::Preedit(String::new(), None),
        ],
    );
    assert!(matches!(out[1], ImeOutcome::Committed { .. }));
    assert_eq!(out[2], ImeOutcome::Unused);
    // a commit with no preedit: a dead key
    let out = script(&mut ime, &mut c, at.clone(), [Ime::Commit("é".into())]);
    assert!(matches!(out[0], ImeOutcome::Committed { .. }));
    // events after the application cleared the focus never reach the composer
    ime.set_focus(None);
    ime.changes(1.0);
    let out = script(
        &mut ime,
        &mut c,
        at,
        [Ime::Preedit("か".into(), None), Ime::Commit("x".into())],
    );
    assert!(out.is_empty());
}

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../mdshared-text/testdata/fonts")
        .join(name)
}

#[test]
fn the_area_sent_follows_a_scroll_and_a_scale_and_an_unchanged_frame_sends_nothing() {
    let files = [
        data("fixed-regular.ttf"),
        data("fixed-semibold.ttf"),
        data("fixed-symbol.ttf"),
    ];
    let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
    let mut g = Gfx::with_fonts(&fixed_fonts(&paths).expect("the test fonts load"));
    let text = "one two three";
    let comp = Composition::new(1, 3..3, Preedit::new("ab".into(), None).unwrap());
    let view = Rect::new(0.0, 0.0, 400.0, 300.0);
    let mut ime = managed();
    let mut layouts = RichLayouts::new();
    // one frame: the block at (20, 40 - scroll); what mdmail sends
    let mut frame = |ime: &mut InputMethod, scale: f32, scroll: f32| {
        let b = layouts.compose(
            &mut g,
            1,
            1,
            300.0,
            scale,
            &BlockText::new(text, BlockStyle::default()),
            &comp,
        );
        let a = b.ime_area().unwrap();
        let client = Rect::new(20.0 + a.x, 40.0 - scroll + a.y, a.w, a.h);
        ime.set_focus(candidate_area(client, view));
        ime.changes(scale).1
    };
    let first = frame(&mut ime, 1.0, 0.0).expect("the first frame sends an area");
    assert!(
        frame(&mut ime, 1.0, 0.0).is_none(),
        "an unchanged frame sends nothing"
    );
    let scrolled = frame(&mut ime, 1.0, 12.0).expect("a scroll sends a new area");
    assert_eq!(scrolled.position.x, first.position.x);
    assert_eq!(scrolled.position.y, first.position.y - 12);
    assert_eq!(scrolled.size, first.size);
    assert!(frame(&mut ime, 1.0, 12.0).is_none());
    // scrolled far out of view: held at the edge, and the next frame is quiet again
    let out = frame(&mut ime, 1.0, 5000.0).expect("held at the top edge");
    assert_eq!(out.position.y, 0);
    assert!(
        frame(&mut ime, 1.0, 6000.0).is_none(),
        "still the same place"
    );
    // a scale change sends the area again in device px
    let at15 = frame(&mut ime, 1.5, 0.0).expect("a new scale sends the area again");
    assert!(at15.position.x > first.position.x);
    assert!(at15.size.width >= first.size.width);
}
