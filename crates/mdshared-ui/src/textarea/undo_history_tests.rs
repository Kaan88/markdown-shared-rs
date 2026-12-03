//! Step ids and undo events of the history, with no text area around it.

use super::*;
use crate::textarea::test_util::Lcg;
use DropReason::*;
use UndoEvent::*;

fn id(n: u64) -> StepId {
    StepId::new(n).expect("a nonzero id")
}

fn edit(at: usize, removed: &str, inserted: &str) -> Step {
    Step::many(
        vec![Edit {
            at,
            removed: removed.to_owned(),
            inserted: inserted.to_owned(),
        }],
        (at, at),
        (at, at),
    )
}

/// Types one letter after the ones typed before it, which joins the run.
fn typed(h: &mut History, at: usize) {
    h.record(edit(at, "", "a"), Kind::Typing);
}

fn other(h: &mut History, bytes: usize) {
    h.record(edit(0, "", &"x".repeat(bytes)), Kind::Other);
}

fn reporting() -> History {
    let mut h = History::default();
    h.set_reports(true);
    h
}

/// Undoes the last step the way a text area does.
fn undo(h: &mut History) -> bool {
    let Some(step) = h.take_undo() else {
        return false;
    };
    h.undone(step);
    true
}

fn redo(h: &mut History) -> bool {
    let Some(step) = h.take_redo() else {
        return false;
    };
    h.redone(step);
    true
}

#[test]
fn ids_start_at_one_grow_and_a_joined_typing_run_keeps_its_id() {
    let mut h = reporting();
    assert_eq!(h.undo_head(), None);
    typed(&mut h, 0);
    typed(&mut h, 1);
    typed(&mut h, 2);
    assert_eq!(h.undo_ids(), [1], "three letters, one step, one id");
    assert_eq!(h.undo_head(), Some(id(1)));
    other(&mut h, 3);
    typed(&mut h, 3);
    assert_eq!(h.undo_ids(), [1, 2, 3]);
    assert_eq!(h.undo_head().map(StepId::get), Some(3));
    assert_eq!(
        h.take_events(),
        [
            Started(id(1)),
            Sealed(id(1)),
            Started(id(2)),
            Started(id(3))
        ],
        "joined letters report nothing; the Other step ended the run; the Other step is never open"
    );
    assert_eq!(id(5).get(), 5);
    assert!(id(1) < id(2));
}

#[test]
fn a_cleared_history_reports_every_id_and_never_gives_one_again() {
    let mut h = reporting();
    for _ in 0..4 {
        other(&mut h, 1);
    }
    assert!(undo(&mut h) && undo(&mut h));
    h.take_events();
    assert_eq!((h.undo_ids(), h.redo_ids()), (vec![1, 2], vec![3, 4]));
    h.clear();
    assert_eq!(
        h.take_events(),
        [
            Dropped(id(1), Cleared),
            Dropped(id(2), Cleared),
            Dropped(id(3), Cleared),
            Dropped(id(4), Cleared)
        ],
        "undo ids, then redo ids, each smallest first"
    );
    assert!(h.reports(), "the reports stay on");
    assert_eq!((h.undo_head(), h.redo_head()), (None, None));
    other(&mut h, 1);
    assert_eq!(h.undo_ids(), [5], "the count goes on after a clear");
    h.clear();
    h.clear();
    assert_eq!(
        h.take_events(),
        [Started(id(5)), Dropped(id(5), Cleared)],
        "an empty history drops nothing"
    );
}

#[test]
fn the_501st_step_drops_the_oldest_id_for_the_step_cap() {
    let mut h = reporting();
    for _ in 0..MAX_UNDO_STEPS {
        other(&mut h, 1);
    }
    h.take_events();
    other(&mut h, 1);
    assert_eq!(
        h.take_events(),
        [
            Started(id(MAX_UNDO_STEPS as u64 + 1)),
            Dropped(id(1), StepCap)
        ]
    );
    assert_eq!(h.steps(), MAX_UNDO_STEPS);
    assert_eq!(h.undo_ids()[0], 2);
}

#[test]
fn a_typing_run_that_grows_past_the_byte_cap_drops_the_oldest_step_and_keeps_its_own_id() {
    let mut h = reporting();
    other(&mut h, MAX_UNDO_BYTES / 2);
    other(&mut h, MAX_UNDO_BYTES / 2 - 1);
    typed(&mut h, 0);
    assert_eq!(h.steps(), 3, "exactly at the cap: nothing goes yet");
    h.take_events();
    typed(&mut h, 1);
    assert_eq!(h.steps(), 2, "the joined letter pushed the oldest step out");
    assert_eq!(h.undo_head(), Some(id(3)), "the head is the same step");
    assert_eq!(h.take_events(), [Dropped(id(1), ByteCap)]);
    assert_eq!(h.open_id(), Some(id(3)));
}

#[test]
fn a_new_edit_after_undo_drops_the_redo_ids_with_new_edit() {
    let mut h = reporting();
    for _ in 0..4 {
        other(&mut h, 1);
    }
    assert!(undo(&mut h) && undo(&mut h) && undo(&mut h));
    assert_eq!(h.redo_head(), Some(id(2)), "the one undone last is next");
    h.take_events();
    other(&mut h, 1);
    assert_eq!(
        h.take_events(),
        [
            Dropped(id(2), NewEdit),
            Dropped(id(3), NewEdit),
            Dropped(id(4), NewEdit),
            Started(id(5))
        ]
    );
    assert_eq!(h.undo_ids(), [1, 5]);
    assert_eq!(h.redo_head(), None);
}

#[test]
fn an_open_run_is_sealed_once() {
    let mut h = reporting();
    typed(&mut h, 0);
    assert_eq!(h.open_id(), Some(id(1)));
    h.seal();
    h.seal();
    assert_eq!(h.open_id(), None);
    assert_eq!(h.take_events(), [Started(id(1)), Sealed(id(1))]);

    other(&mut h, 1);
    h.seal();
    assert_eq!(
        h.take_events(),
        [Started(id(2))],
        "an Other step is not open"
    );

    // A run ended by the next step: a change of kind, and a word after a space.
    typed(&mut h, 0);
    h.record(edit(1, "z", ""), Kind::Back);
    assert_eq!(
        h.take_events(),
        [Started(id(3)), Sealed(id(3)), Started(id(4))]
    );
    h.record(edit(5, "", "q"), Kind::Typing);
    assert_eq!(
        h.take_events(),
        [Sealed(id(4)), Started(id(5))],
        "Back, then Typing"
    );
    h.record(edit(6, "", " "), Kind::Typing);
    h.record(edit(7, "", "w"), Kind::Typing);
    assert_eq!(
        h.take_events(),
        [Sealed(id(5)), Started(id(6))],
        "the space joined the run; the word after it started a step"
    );
}

#[test]
fn undoing_the_open_run_reports_undone_and_not_sealed_and_a_redone_step_is_not_open() {
    let mut h = reporting();
    typed(&mut h, 0);
    h.take_events();
    assert!(undo(&mut h));
    assert_eq!(h.take_events(), [Undone(id(1))]);
    assert!(redo(&mut h));
    assert_eq!(h.take_events(), [Redone(id(1))]);
    assert_eq!(h.open_id(), None, "a redone step is sealed");
    assert_eq!(h.undo_head(), Some(id(1)));
    h.seal();
    assert_eq!(h.take_events(), [], "nothing is open to seal");
    assert!(!undo(&mut History::default()), "nothing to undo");
}

#[test]
fn with_reports_off_nothing_is_queued_but_the_ids_still_work() {
    let mut h = History::default();
    typed(&mut h, 0);
    other(&mut h, 1);
    undo(&mut h);
    assert!(!h.reports());
    assert_eq!(h.take_events(), []);
    assert_eq!((h.undo_head(), h.redo_head()), (Some(id(1)), Some(id(2))));

    h.set_reports(true);
    assert_eq!(h.take_events(), [], "turning on does not backfill");
    other(&mut h, 1);
    assert_eq!(h.take_events().len(), 2, "a drop of redo and a start");
    h.set_reports(false);
    other(&mut h, 1);
    h.set_reports(true);
    assert_eq!(h.take_events(), []);
    other(&mut h, 1);
    h.set_reports(false);
    assert_eq!(h.take_events(), [], "turning off empties the queue");
    assert_eq!(h.undo_ids(), [1, 3, 4, 5]);
}

/// What the events alone say the history holds.
#[derive(Default)]
struct Model {
    undo: Vec<u64>,
    redo: Vec<u64>,
    started: std::collections::HashSet<u64>,
    dropped: std::collections::HashSet<u64>,
    top: u64,
}

impl Model {
    fn apply(&mut self, e: UndoEvent) {
        match e {
            Started(i) => {
                let n = i.get();
                assert!(n > self.top, "ids strictly grow");
                assert!(self.started.insert(n), "started twice");
                self.top = n;
                self.undo.push(n);
            }
            Sealed(i) => assert_eq!(self.undo.last(), Some(&i.get()), "only the top is sealed"),
            Undone(i) => {
                assert_eq!(self.undo.pop(), Some(i.get()));
                self.redo.push(i.get());
            }
            Redone(i) => {
                assert_eq!(self.redo.pop(), Some(i.get()));
                self.undo.push(i.get());
            }
            Dropped(i, why) => {
                let n = i.get();
                assert!(self.dropped.insert(n), "dropped twice");
                let list = match why {
                    StepCap | ByteCap => {
                        assert_eq!(self.undo.first(), Some(&n), "the oldest goes");
                        &mut self.undo
                    }
                    NewEdit => &mut self.redo,
                    Cleared => {
                        if self.undo.contains(&n) {
                            &mut self.undo
                        } else {
                            &mut self.redo
                        }
                    }
                };
                let at = list.iter().position(|x| *x == n).expect("a held step");
                list.remove(at);
            }
        }
    }
}

#[test]
fn pseudo_random_histories_agree_with_a_model_built_from_their_events_alone() {
    for seed in 0..40u64 {
        let mut g = Lcg(seed * 104_729 + 3);
        let mut h = reporting();
        let mut m = Model::default();
        for _ in 0..1200 {
            match g.below(12) {
                0..=3 => typed(&mut h, g.below(3)),
                4 => typed(&mut h, 99),
                5 => h.record(edit(g.below(3) + 1, "b", ""), Kind::Back),
                6 => h.record(edit(g.below(3), "b", ""), Kind::Forward),
                7 => other(&mut h, 1 + g.below(3)),
                8 => h.seal(),
                9 => {
                    undo(&mut h);
                }
                10 => {
                    redo(&mut h);
                }
                _ => {
                    if g.below(8) == 0 {
                        h.clear();
                    } else {
                        // A run that crosses the cap.
                        for _ in 0..MAX_UNDO_STEPS / 4 {
                            other(&mut h, 1);
                        }
                    }
                }
            }
            for e in h.take_events() {
                m.apply(e);
            }
            assert_eq!(m.undo, h.undo_ids(), "seed {seed}");
            assert_eq!(
                {
                    let mut r = m.redo.clone();
                    r.reverse();
                    r
                },
                h.redo_ids(),
                "seed {seed}"
            );
            if let (Some(u), Some(r)) = (m.undo.last(), m.redo.last()) {
                assert!(u < r, "every undo id is below every redo id");
            }
        }
    }
}
