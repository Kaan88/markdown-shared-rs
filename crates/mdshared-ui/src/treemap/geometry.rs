//! The two ways of cutting a rectangle into pieces of given weights, in exact `f64` edges and
//! with no snapping, gap or key in them: [`squarify`] and [`balance`]. Both take the weights
//! already scaled so that the largest is 1, in the order the pieces are to be placed, and give
//! back one `[x0, y0, x1, y1]` for each, in the same order.
//!
//! The edges are computed once and shared: the right edge of a piece and the left edge of its
//! neighbour are the same number, and the outer edges are the area's own, so that the pieces
//! tile the area with no sliver between them whatever the rounding.

/// `[x0, y0, x1, y1]`.
pub(super) type Edges = [f64; 4];

/// The squarified layout of Bruls, Huizing and van Wijk: the pieces go in rows laid along the
/// shorter side of what is left of the area, and a row takes the next piece for as long as that
/// does not make the worst aspect ratio in the row worse. A piece of no weight, or what is left
/// of an area with no room, gets an empty rectangle at the corner where it would have started.
pub(super) fn squarify(area: Edges, g: &[f64]) -> Vec<Edges> {
    let n = g.len();
    let mut out = vec![[area[0], area[1], area[0], area[1]]; n];
    let total: f64 = g.iter().sum();
    let (w0, h0) = (area[2] - area[0], area[3] - area[1]);
    if !(total > 0.0 && w0 > 0.0 && h0 > 0.0) {
        return out;
    }
    let scale = w0 * h0 / total;
    let areas: Vec<f64> = g.iter().map(|v| v * scale).collect();
    let (mut x0, mut y0) = (area[0], area[1]);
    let mut i = 0;
    while i < n {
        let (w, h) = (area[2] - x0, area[3] - y0);
        if !(w > 0.0 && h > 0.0) {
            for e in &mut out[i..] {
                *e = [x0, y0, x0, y0];
            }
            break;
        }
        if areas[i] <= 0.0 {
            out[i] = [x0, y0, x0, y0];
            i += 1;
            continue;
        }
        let side = w.min(h);
        // The row grows while the worst ratio does not get worse.
        let (mut sum, mut big, mut small) = (areas[i], areas[i], areas[i]);
        let mut j = i + 1;
        while j < n && areas[j] > 0.0 {
            let a = areas[j];
            let (s2, b2, l2) = (sum + a, big.max(a), small.min(a));
            if worst(s2, b2, l2, side) <= worst(sum, big, small, side) {
                (sum, big, small) = (s2, b2, l2);
                j += 1;
            } else {
                break;
            }
        }
        // The last row takes all that is left, so no rounding leaves a strip.
        let last = j == n;
        if w >= h {
            // A column on the left, its pieces stacked.
            let x1 = if last { area[2] } else { x0 + sum / h };
            let mut cum = 0.0;
            let mut top = y0;
            for k in i..j {
                cum += areas[k];
                let bottom = if k + 1 == j {
                    area[3]
                } else {
                    y0 + h * (cum / sum)
                };
                out[k] = [x0, top, x1, bottom];
                top = bottom;
            }
            x0 = x1;
        } else {
            // A band along the top, its pieces side by side.
            let y1 = if last { area[3] } else { y0 + sum / w };
            let mut cum = 0.0;
            let mut left = x0;
            for k in i..j {
                cum += areas[k];
                let right = if k + 1 == j {
                    area[2]
                } else {
                    x0 + w * (cum / sum)
                };
                out[k] = [left, y0, right, y1];
                left = right;
            }
            y0 = y1;
        }
        i = j;
    }
    out
}

/// The worst aspect ratio (at least 1) of a row of total `sum`, largest `big` and smallest
/// `small` area, laid along a side of length `side`.
fn worst(sum: f64, big: f64, small: f64, side: f64) -> f64 {
    let (s2, side2) = (sum * sum, side * side);
    (side2 * big / s2).max(s2 / (side2 * small))
}

/// The balanced binary split: cut the pieces, in the order given, into a first part and the rest
/// where the first part's weight comes closest to half, then cut the rectangle across its longer
/// side (see `flip`) in the ratio of the two weights, and do the same to each half. A part of one
/// piece is that piece's rectangle.
///
/// The part is grown from the first piece for as long as adding the next piece brings its weight
/// strictly nearer to half of the total, and always leaves at least one piece for the rest. The
/// cut is side by side when `w * flip >= h`, measured as fractions of the whole area's width and
/// height, so the first cut of a whole area is always side by side for a `flip` of 1 or more,
/// and a wide area is not cut differently from a square one.
///
/// The stack is explicit: weights that halve at every step make a tree as deep as the list is
/// long.
pub(super) fn balance(area: Edges, g: &[f64], flip: f64) -> Vec<Edges> {
    let n = g.len();
    let mut out = vec![[area[0], area[1], area[0], area[1]]; n];
    let (aw, ah) = (area[2] - area[0], area[3] - area[1]);
    if n == 0 || !(aw > 0.0 && ah > 0.0) {
        return out;
    }
    let mut stack = vec![(0, n, area)];
    while let Some((lo, hi, e)) = stack.pop() {
        if hi - lo == 1 {
            out[lo] = e;
            continue;
        }
        let part_of = &g[lo..hi];
        let sum: f64 = part_of.iter().sum();
        if sum <= 0.0 {
            for slot in &mut out[lo..hi] {
                *slot = [e[0], e[1], e[0], e[1]];
            }
            continue;
        }
        let len = hi - lo;
        let (mut k, mut part) = (1, part_of[0]);
        while k < len - 1 && (part + part_of[k] - sum / 2.0).abs() < (part - sum / 2.0).abs() {
            part += part_of[k];
            k += 1;
        }
        let f = part / sum;
        let (w, h) = (e[2] - e[0], e[3] - e[1]);
        if (w / aw) * flip >= h / ah {
            let s = e[0] + w * f;
            stack.push((lo, lo + k, [e[0], e[1], s, e[3]]));
            stack.push((lo + k, hi, [s, e[1], e[2], e[3]]));
        } else {
            let s = e[1] + h * f;
            stack.push((lo, lo + k, [e[0], e[1], e[2], s]));
            stack.push((lo + k, hi, [e[0], s, e[2], e[3]]));
        }
    }
    out
}
