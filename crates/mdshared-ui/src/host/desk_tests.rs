//! The book of windows and the one wake-up, without a window.

use std::time::{Duration, Instant};

use super::*;

/// A book with `n` windows without owners; their keys.
fn book(n: usize) -> (Book, Vec<WindowKey>) {
    let mut b = Book::default();
    let keys = (0..n)
        .map(|_| {
            let k = b.next_key();
            b.add(k, None, false);
            k
        })
        .collect();
    (b, keys)
}

fn owned(b: &mut Book, owner: WindowKey, modal: bool) -> WindowKey {
    let k = b.next_key();
    b.add(k, Some(owner), modal);
    k
}

/// Closes everything asked for; the order it went in.
fn drain(b: &mut Book) -> Vec<WindowKey> {
    std::iter::from_fn(|| {
        let k = b.next_closing()?;
        b.remove(k);
        Some(k)
    })
    .collect()
}

#[test]
fn the_first_window_has_the_first_key_and_a_key_is_never_given_again() {
    let (mut b, keys) = book(2);
    assert_eq!(keys[0], WindowKey::FIRST);
    assert!(b.close(keys[1]));
    assert_eq!(drain(&mut b), [keys[1]]);
    let next = b.next_key();
    assert!(next > keys[1]);
    assert!(!b.is_open(keys[1]) && !b.close(keys[1]));
}

#[test]
fn closing_a_window_closes_what_it_owns_first_and_leaves_the_others() {
    let (mut b, k) = book(2);
    let dialog = owned(&mut b, k[0], true);
    let nested = owned(&mut b, dialog, true);
    let tool = owned(&mut b, k[0], false);
    assert!(b.close(k[0]));
    // About to close counts as closed for whoever asks.
    assert_eq!(b.keys().collect::<Vec<_>>(), [k[1]]);
    assert_eq!(drain(&mut b), [tool, nested, dialog, k[0]]);
    assert!(b.is_open(k[1]));
    assert_eq!(b.len(), 1);
}

#[test]
fn a_modal_window_blocks_its_owner_alone_and_only_while_it_is_there_to_answer() {
    let (mut b, k) = book(2);
    let dialog = owned(&mut b, k[0], true);
    assert!(b.blocked(k[0]) && !b.blocked(dialog) && !b.blocked(k[1]));
    // A dialog over the dialog blocks that one too; the owner's owner stays blocked.
    let nested = owned(&mut b, dialog, true);
    assert!(b.blocked(k[0]) && b.blocked(dialog) && !b.blocked(nested));
    assert_eq!(b.front_of(k[0]), nested);
    assert_eq!(b.front_of(k[1]), k[1]);
    // Hidden by the application it must not lock the window under it; minimized it still does.
    b.set_away(nested, Away::Hidden);
    assert!(!b.blocked(dialog));
    b.set_away(nested, Away::Minimized);
    assert!(b.blocked(dialog));
    // One about to close no longer blocks.
    b.close(nested);
    assert!(!b.blocked(dialog) && b.blocked(k[0]));
    // An owned window that is not modal never blocks, nor does a modal one without an owner.
    let mut plain = Book::default();
    let a = plain.next_key();
    plain.add(a, None, true);
    owned(&mut plain, a, false);
    assert!(!plain.blocked(a));
}

#[test]
fn a_window_is_away_with_any_of_its_owners() {
    let (mut b, k) = book(1);
    let dialog = owned(&mut b, k[0], true);
    let nested = owned(&mut b, dialog, true);
    assert_eq!(b.owner_away(nested), Away::No);
    b.set_away(k[0], Away::Minimized);
    assert_eq!(b.owner_away(dialog), Away::Minimized);
    assert_eq!(b.owner_away(nested), Away::Minimized);
    assert_eq!(
        b.owner_away(k[0]),
        Away::No,
        "its own state is not its owner's"
    );
    // Hidden counts for more: nobody but the host takes the window off the screen then.
    b.set_away(dialog, Away::Hidden);
    assert_eq!(b.owner_away(nested), Away::Hidden);
    assert_eq!(b.chain(nested), [k[0], dialog, nested]);
    assert_eq!(b.root(nested), k[0]);
    assert_eq!(b.root(k[0]), k[0]);
}

#[test]
fn the_oldest_open_window_stands_for_the_application() {
    let (mut b, k) = book(3);
    assert_eq!(b.app_key(), Some(k[0]));
    b.close(k[0]);
    assert_eq!(b.app_key(), Some(k[1]), "one about to close does not");
    b.close(k[1]);
    b.close(k[2]);
    assert_eq!(b.app_key(), None);
}

/// Every window closes exactly once, never before one it owns, whatever was asked in whatever
/// order.
#[test]
fn random_closes_always_take_the_owned_window_first() {
    let mut seed = 0x2545_f491_u32;
    let mut roll = |n: usize| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 16) as usize % n
    };
    for _ in 0..200 {
        let mut b = Book::default();
        let mut keys: Vec<WindowKey> = Vec::new();
        let mut owner_of = Vec::new();
        for _ in 0..8 {
            let k = b.next_key();
            let owner = (!keys.is_empty() && roll(3) > 0).then(|| keys[roll(keys.len())]);
            b.add(k, owner, roll(2) == 0);
            keys.push(k);
            owner_of.push((k, owner));
        }
        let asked = keys[roll(keys.len())];
        // A second, plain way to say who must go: walk up from each window.
        let owner = |k| owner_of.iter().find(|(x, _)| *x == k).unwrap().1;
        let falls = |mut k| loop {
            if k == asked {
                break true;
            }
            match owner(k) {
                Some(o) => k = o,
                None => break false,
            }
        };
        let want: Vec<WindowKey> = keys.iter().copied().filter(|k| falls(*k)).collect();
        b.close(asked);
        let went = drain(&mut b);
        let mut sorted = went.clone();
        sorted.sort();
        assert_eq!(sorted, want);
        for (i, k) in went.iter().enumerate() {
            assert!(went[..i].iter().all(|earlier| owner(*k) != Some(*earlier)));
        }
    }
}

#[test]
fn the_loop_waits_for_the_earliest_window() {
    let now = Instant::now();
    let at = |ms| Some(now + Duration::from_millis(ms));
    assert_eq!(earliest([]), None);
    assert_eq!(earliest([None, None]), None);
    // Whichever window it belongs to, and whether or not the others wait for anything.
    assert_eq!(earliest([at(500), at(20), None]), at(20));
    assert_eq!(earliest([None, at(700), at(900)]), at(700));
    assert_eq!(earliest([at(5), None, at(600)]), at(5));
}
