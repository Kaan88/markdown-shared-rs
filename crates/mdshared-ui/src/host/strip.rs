//! The strip a visible child exposes when it moves or shrinks, as plain rectangle arithmetic.
//!
//! A rectangle here is device px `(x0, y0, x1, y1)`, half open (`x0 <= x < x1`), already cut to
//! the client area; an empty one (`x0 >= x1` or `y0 >= y1`) is never produced. Everything is a
//! pure function of rectangles, so it is tested against a brute-force pixel set with no window.
//!
//! Deliberately not here: which children exist, what is drawn, or any call into the system.
//! [`Children::plan`](super::children::Children) feeds these functions and
//! [`Children::reveal`](super::children::Children) writes what they return.

/// A device rectangle `(x0, y0, x1, y1)`, half open.
pub(super) type R = (u32, u32, u32, u32);

fn is_empty(r: R) -> bool {
    r.0 >= r.2 || r.1 >= r.3
}

/// The part of `a` that is not in `b`, as up to four disjoint rectangles: the band above `b`
/// and the band below it (each as wide as `a`), then what is left of `b`'s rows to its left
/// and to its right. `a` itself when they do not touch; nothing when `b` covers `a`.
pub(super) fn subtract(a: R, b: R) -> Vec<R> {
    if is_empty(a) {
        return Vec::new();
    }
    let (ix0, iy0, ix1, iy1) = (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    if is_empty(b) || ix0 >= ix1 || iy0 >= iy1 {
        return vec![a];
    }
    [
        (a.0, a.1, a.2, iy0),
        (a.0, iy1, a.2, a.3),
        (a.0, iy0, ix0, iy1),
        (ix1, iy0, a.2, iy1),
    ]
    .into_iter()
    .filter(|&r| !is_empty(r))
    .collect()
}

/// `rects` with every rectangle of `cuts` taken out of it, rectangle by rectangle, in order.
pub(super) fn subtract_all(rects: Vec<R>, cuts: &[R]) -> Vec<R> {
    cuts.iter().fold(rects, |rects, &cut| {
        rects.into_iter().flat_map(|r| subtract(r, cut)).collect()
    })
}

/// The strip of `old` a child uncovers by moving or shrinking to `new`: `old` without `new`
/// and without any of `others` (the rectangles other visible children occupy now). `new` is
/// `None` when the child has no rectangle in the client area afterwards, so all of `old`
/// is uncovered. Both are cut to the client area first, so a rectangle partly off the window
/// uncovers only what is inside it. Empty when `new` covers `old` (a child that grows).
pub(super) fn exposed(old: R, new: Option<R>, others: &[R]) -> Vec<R> {
    if is_empty(old) {
        return Vec::new();
    }
    let mut strip = vec![old];
    if let Some(new) = new {
        strip = subtract_all(strip, &[new]);
    }
    subtract_all(strip, others)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn pixels(rects: &[R]) -> Vec<(u32, u32)> {
        let mut all = Vec::new();
        for &(x0, y0, x1, y1) in rects {
            for y in y0..y1 {
                for x in x0..x1 {
                    all.push((x, y));
                }
            }
        }
        all
    }

    fn set(rects: &[R]) -> BTreeSet<(u32, u32)> {
        pixels(rects).into_iter().collect()
    }

    /// Disjoint: no pixel is in two rectangles, and none is empty.
    fn assert_disjoint(rects: &[R], why: &str) {
        assert_eq!(pixels(rects).len(), set(rects).len(), "overlap: {why}");
        assert!(rects.iter().all(|&r| !is_empty(r)), "empty piece: {why}");
    }

    struct Seed(u32);
    impl Seed {
        fn next(&mut self, n: u32) -> u32 {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 8) % n
        }
        fn rect(&mut self, side: u32) -> R {
            let (x0, y0) = (self.next(side), self.next(side));
            (x0, y0, x0 + self.next(side), y0 + self.next(side))
        }
    }

    #[test]
    fn subtract_gives_each_case_its_pieces() {
        let a = (10, 10, 30, 30);
        assert_eq!(subtract(a, (0, 0, 5, 5)), [a], "apart");
        assert_eq!(subtract(a, (30, 10, 40, 30)), [a], "touching is apart");
        assert_eq!(subtract(a, (5, 5, 35, 35)), [], "covered");
        assert_eq!(subtract(a, a), []);
        assert_eq!(
            subtract(a, (10, 10, 20, 30)),
            [(20, 10, 30, 30)],
            "left half"
        );
        assert_eq!(
            subtract(a, (10, 10, 30, 20)),
            [(10, 20, 30, 30)],
            "top half"
        );
        assert_eq!(
            subtract(a, (15, 15, 25, 25)).len(),
            4,
            "a hole leaves a frame of four"
        );
        assert_eq!(subtract(a, (5, 12, 15, 18)).len(), 3);
        assert_eq!(subtract((5, 5, 5, 9), (0, 0, 9, 9)), [], "an empty a");
        assert_eq!(subtract(a, (20, 20, 20, 20)), [a], "an empty b");
    }

    #[test]
    fn subtract_matches_a_pixel_set_for_random_rectangles() {
        let mut seed = Seed(0x9e37_79b9);
        for n in 0..3000 {
            let (a, b) = (seed.rect(14), seed.rect(14));
            let got = subtract(a, b);
            assert_disjoint(&got, &format!("{a:?} - {b:?} (#{n})"));
            let want: BTreeSet<_> = set(&[a]).difference(&set(&[b])).copied().collect();
            assert_eq!(set(&got), want, "{a:?} - {b:?} (#{n})");
        }
    }

    #[test]
    fn exposed_matches_a_pixel_set_for_random_old_new_and_other_children() {
        let mut seed = Seed(0x2545_f491);
        let mut kinds = [0usize; 3];
        for n in 0..4000 {
            let old = seed.rect(16);
            let new = (seed.next(5) != 0).then(|| seed.rect(16));
            let others: Vec<R> = (0..seed.next(4)).map(|_| seed.rect(16)).collect();
            let got = exposed(old, new, &others);
            let why = format!("{old:?} -> {new:?} around {others:?} (#{n})");
            assert_disjoint(&got, &why);
            let mut want = set(&[old]);
            for gone in new.iter().chain(&others) {
                want = want.difference(&set(&[*gone])).copied().collect();
            }
            assert_eq!(set(&got), want, "{why}");
            kinds[got.len().min(2)] += 1;
        }
        assert!(kinds.iter().all(|&k| k > 100), "all kinds seen: {kinds:?}");
    }

    #[test]
    fn a_grown_child_exposes_nothing_and_a_moved_one_an_l_shape() {
        let old = (10, 10, 30, 30);
        assert!(exposed(old, Some((5, 5, 40, 40)), &[]).is_empty(), "grow");
        assert!(exposed(old, Some(old), &[]).is_empty(), "same place");
        assert_eq!(
            exposed(old, Some((10, 10, 25, 30)), &[]),
            [(25, 10, 30, 30)],
            "shrink from the right"
        );
        let l = exposed(old, Some((15, 15, 35, 35)), &[]);
        assert_eq!(set(&l).len(), 20 * 20 - 15 * 15, "an L of two arms: {l:?}");
        assert_eq!(exposed(old, None, &[]), [old], "no rectangle after");
    }

    #[test]
    fn other_children_take_their_area_out_of_the_strip() {
        let old = (0, 0, 40, 20);
        let new = (0, 0, 20, 20);
        assert_eq!(exposed(old, Some(new), &[]), [(20, 0, 40, 20)]);
        assert_eq!(
            exposed(old, Some(new), &[(20, 0, 40, 20)]),
            [],
            "wholly under another"
        );
        assert_eq!(
            exposed(old, Some(new), &[(30, 0, 100, 100)]),
            [(20, 0, 30, 20)]
        );
    }
}
