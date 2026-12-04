//! A treemap: a rectangle cut into tiles whose areas are proportional to weights (the disk
//! space of programs, the bytes of folders), with the hit test, the keyboard moves and the
//! drawing of one tile. Roadmap TK-11, built for Purge's Footprint view.
//!
//! **The model.** [`layout`] takes the area, a list of `(key, weight)` pairs and [`Options`],
//! and gives the [`Tile`]s, largest first. It is a pure function of numbers: it draws nothing,
//! remembers nothing and reads no clock, so a resize needs no telling, only another call.
//! [`tile_at`] finds the tile under a point, [`nav`] moves a cursor from tile to tile with the
//! arrow keys (or in size order), and [`position`] turns the caller's selected key into an
//! index into the tiles. The tiles are the model: every answer is a function of the slice.
//!
//! **Two layouts.** [`Layout::Squarified`] (the default) is the algorithm of Bruls, Huizing and
//! van Wijk, which keeps tiles close to square. [`Layout::Balanced`] is the binary split of
//! Purge's mockup: cut the list where the first part's weight is nearest to half, cut the
//! rectangle in that ratio across its longer side, and recurse. Both put the tiles in the same
//! order, and both leave the tiles with no gaps and no overlap before the gap option is applied.
//!
//! **Order.** The tiles are in size order: weight largest first, equal weights in the order the
//! caller gave them, whatever their place on screen. That is the order of the keyboard's
//! [`Nav::Next`] and of the accessibility list ([`crate::a11y`]'s `tile_list`). The Rest tile,
//! when there is one, is always last, even when it outweighs some tiles: both layouts run over
//! the sorted real tiles followed by it, and do not sort again.
//!
//! **Rest.** [`Options::group_below`] folds the many small items into one tile: an item whose
//! weight is under that share of the total goes into it, and the tile forms only when two or
//! more items qualify (one small item keeps its own tile, as a "1 smaller program" tile would
//! say nothing). The Rest tile has no key; it lists its members ([`Tile::members`]) and the
//! caller uses [`REST_KEY`] wherever it needs one for it (selection, accessibility).
//!
//! **Pixels.** The model never sees the painter, so [`Options::snap`] is how it keeps to the
//! device grid: give it `1.0 / scale`. Each inner edge is computed once and snapped once, so two
//! neighbours share it; the outer edges are the area's own. The gap is cut out of the tiles at
//! the inner edges (half each side, to whole steps), never out of the area's rim: a caller that
//! wants a margin to the rim passes a smaller area.
//!
//! **Drawing.** [`draw_tile`] draws one tile: the fill, a hatched band along the bottom for a
//! share of the tile (Purge's "expected leftovers"; the stripes are TK-12's
//! [`Hatch`](crate::gfx::Hatch)), a label and a value that are left out when they do not fit,
//! and the hover and selection rings. It returns whether the label was drawn, so the caller
//! knows when a tooltip is needed. The ink is chosen for contrast ([`ink_on`]), and under high
//! contrast the caller's fill is replaced by the palette's own colours.
//!
//! **Deliberately not here.** No animation. No press state, so nothing to do on a lost press: a
//! caller that shows a tile pressed clears it on `Event::PressLost`, as `dropdown_input` does.
//! No stored selection or hover: the caller keeps the selected key, because the list view and
//! the treemap share one selection, and passes it in each draw. No nested or hierarchical
//! treemap. No layout of zero or unknown sizes: a weight that is zero, negative, NaN or infinite
//! is dropped, and the caller lists such items elsewhere. No focus ring: it lies outside the
//! tile, so the caller draws [`focus::draw_ring`](crate::focus::draw_ring) after all the tiles.
//! No text shadow under the label (Purge's mockup has one): the ink is picked to read without it.
//!
//! **Tests and sheets.** `cargo test -p mdshared-ui treemap`. The sheets a person looks at are
//! `cargo test --release -p mdshared-ui treemap_sheet -- --ignored`, which write PNGs under
//! `$TK11_SPECIMEN_DIR` (or `target/specimen/tk11`); the layout's speed is
//! `cargo test --release -p mdshared-ui treemap_speed -- --ignored --nocapture`.

mod draw;
mod geometry;

pub use draw::{TileLook, draw_tile, tile_fill};

use crate::cover::contrast;
use crate::gfx::{Rect, Rgb};
use crate::theme::Palette;

/// The key to use for the Rest tile where a key is needed (the caller's selection, the
/// accessibility list's item key). No real item can have it: keys are indices of the caller's
/// items.
pub const REST_KEY: usize = usize::MAX;

/// How the tiles are placed in the area. Non-exhaustive: more layouts may follow.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[non_exhaustive]
pub enum Layout {
    /// Bruls, Huizing and van Wijk's squarified layout: rows of tiles along the shorter side of
    /// what is left, each row as long as it keeps the worst aspect ratio from getting worse.
    #[default]
    Squarified,
    /// The balanced binary split of Purge's mockup. The cut is side by side when the part's
    /// width times `flip` is at least its height, both as fractions of the whole area's, so the
    /// first cut is side by side whatever the area's shape. A `flip` that is not finite or is
    /// negative is 1.7, the mockup's.
    Balanced {
        /// The factor of the width in the test for a side-by-side cut.
        flip: f32,
    },
}

/// The settings of a [`layout`]. Build one with [`Options::new`] and the builder methods; the
/// fields are private so that more can be added.
#[derive(Clone, Copy, PartialEq, Debug)]
#[non_exhaustive]
pub struct Options {
    layout: Layout,
    gap: f32,
    group_below: f32,
    snap: f32,
}

impl Default for Options {
    fn default() -> Options {
        Options::new()
    }
}

impl Options {
    /// Squarified, no gap, no Rest, edges snapped to whole logical pixels.
    pub const fn new() -> Options {
        Options {
            layout: Layout::Squarified,
            gap: 0.0,
            group_below: 0.0,
            snap: 1.0,
        }
    }

    /// The layout. The default is [`Layout::Squarified`].
    pub const fn layout(mut self, layout: Layout) -> Options {
        self.layout = layout;
        self
    }

    /// The space left between neighbouring tiles, in logical px; none at the area's rim. It is
    /// snapped to the [`snap`](Self::snap) step, and is at least one step when it is above zero.
    /// NaN, infinite or negative is 0.
    pub const fn gap(mut self, gap: f32) -> Options {
        self.gap = gap;
        self
    }

    /// The share of the total weight under which an item goes into the Rest tile: 0.01 puts
    /// every item under 1% of the total there. NaN or 0 or less turns it off; above 1 is 1. The
    /// tile forms only when two or more items qualify.
    pub const fn group_below(mut self, share: f32) -> Options {
        self.group_below = share;
        self
    }

    /// The step of the pixel grid the inner edges are snapped to, in logical px: 1 (the
    /// default) for whole logical pixels, `1.0 / scale` for device pixels, 0 to keep the exact
    /// edges. Negative or not finite counts as 0, as [`Flex::snap`](crate::layout::Flex::snap)
    /// has it. Edges are snapped in the window's coordinates, so give the area's real place.
    pub const fn snap(mut self, step: f32) -> Options {
        self.snap = step;
        self
    }

    fn clean_snap(&self) -> f64 {
        clean(self.snap)
    }

    fn clean_gap(&self) -> f64 {
        clean(self.gap)
    }

    fn clean_share(&self) -> f64 {
        let s = f64::from(self.group_below);
        if s.is_nan() { 0.0 } else { s.min(1.0) }
    }
}

/// `v` as a non-negative finite step or length, or 0.
fn clean(v: f32) -> f64 {
    if v.is_finite() && v > 0.0 {
        f64::from(v)
    } else {
        0.0
    }
}

/// One tile of a treemap. Non-exhaustive, so more can be added; the fields are read, and the
/// caller does not build one.
#[derive(Clone, PartialEq, Debug)]
#[non_exhaustive]
pub struct Tile {
    /// Where the tile is, in the window's logical px, with the gap already cut out. An empty
    /// rectangle (no width or no height) means the tile has no room: the area was empty or not
    /// finite, or the tile was thinner than a snap step. It stays in the list so that the
    /// keyboard and the accessibility tree still reach it; it is never hit.
    pub rect: Rect,
    /// The caller's key for the item, or `None` for the Rest tile.
    pub key: Option<usize>,
    /// The item's weight, or for the Rest tile the sum of its members'.
    pub weight: f64,
    /// For the Rest tile, the keys it holds, largest first; empty for any other tile.
    pub members: Vec<usize>,
    /// The tile's width as a share of the area's width, from the exact edges, before the gap
    /// and the snap; 0 when the area is empty. For the caller's rule that a tile under so many
    /// per cent of the area shows no label ([`TileLook::min_label_share`]).
    pub share_w: f32,
    /// The tile's height as a share of the area's height, as `share_w`.
    pub share_h: f32,
}

impl Tile {
    /// Whether this is the Rest tile.
    pub fn is_rest(&self) -> bool {
        self.key.is_none()
    }

    /// How many items the tile stands for: the number of members of the Rest tile, 1 for any
    /// other.
    pub fn count(&self) -> usize {
        if self.is_rest() {
            self.members.len()
        } else {
            1
        }
    }

    /// Whether the tile has room: its rectangle has a width and a height.
    pub fn has_room(&self) -> bool {
        self.rect.w > 0.0 && self.rect.h > 0.0
    }
}

/// An item that survived the cleaning, with its weight scaled so that the largest is 1.
struct Item {
    key: usize,
    weight: f64,
    g: f64,
}

/// The tiles of `items` (a key and a weight each) laid out in `area`, in size order: weight
/// largest first, equal weights in the order given, the Rest tile (if [`Options::group_below`]
/// made one) last. The area's tiles tile it, apart from the gap.
///
/// Items whose weight is zero, negative, NaN or infinite are dropped, as is everything when
/// there is nothing left, which gives an empty vector. An area with a NaN or infinite place, or
/// a size that is negative, NaN or infinite, is empty: the tiles are all there, with empty
/// rectangles. Weights are scaled by the largest before any arithmetic, so huge or tiny weights
/// do not overflow or vanish together; a weight under about 1e-300 of the largest can still be
/// lost to the arithmetic, and its tile is then empty.
///
/// The keys are the caller's and are not checked; give each item its own.
pub fn layout(area: Rect, items: &[(usize, f64)], opts: &Options) -> Vec<Tile> {
    let mut valid: Vec<(usize, f64)> = items
        .iter()
        .copied()
        .filter(|(_, w)| w.is_finite() && *w > 0.0)
        .collect();
    if valid.is_empty() {
        return Vec::new();
    }
    // A stable sort never looks at geometry, so equal weights keep the order they came in.
    valid.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    let max = valid[0].1;
    let all: Vec<Item> = valid
        .iter()
        .map(|(key, w)| Item {
            key: *key,
            weight: *w,
            g: w / max,
        })
        .collect();
    let total: f64 = all.iter().map(|i| i.g).sum();

    let share = opts.clean_share();
    let small = |i: &Item| share > 0.0 && i.g < share * total;
    let rest_count = all.iter().filter(|i| small(i)).count();
    let (mut real, mut g): (Vec<&Item>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut members = Vec::new();
    let (mut rest_weight, mut rest_g) = (0.0, 0.0);
    for i in &all {
        if rest_count >= 2 && small(i) {
            members.push(i.key);
            rest_weight += i.weight;
            rest_g += i.g;
        } else {
            real.push(i);
            g.push(i.g);
        }
    }
    let has_rest = !members.is_empty();
    if has_rest {
        g.push(rest_g);
    }

    let edges = area_edges(area);
    let placed = match opts.layout {
        Layout::Squarified => geometry::squarify(edges, &g),
        Layout::Balanced { flip } => {
            let flip = if flip.is_finite() && flip >= 0.0 {
                f64::from(flip)
            } else {
                1.7
            };
            geometry::balance(edges, &g, flip)
        }
    };

    let snapper = Snapper::new(opts, edges);
    let mut tiles = Vec::with_capacity(placed.len());
    for (n, e) in placed.iter().enumerate() {
        let (key, weight, members) = if n < real.len() {
            (Some(real[n].key), real[n].weight, Vec::new())
        } else {
            (None, rest_weight, std::mem::take(&mut members))
        };
        let (aw, ah) = (edges[2] - edges[0], edges[3] - edges[1]);
        let share = |len: f64, whole: f64| {
            if whole > 0.0 {
                (len / whole) as f32
            } else {
                0.0
            }
        };
        tiles.push(Tile {
            rect: snapper.rect(*e),
            key,
            weight,
            members,
            share_w: share(e[2] - e[0], aw),
            share_h: share(e[3] - e[1], ah),
        });
    }
    tiles
}

/// The area as exact edges, cleaned as [`Insets::shrink`](crate::layout::Insets::shrink) cleans
/// one: a place that is not finite empties it, a size that is negative or not finite is 0.
fn area_edges(a: Rect) -> geometry::Edges {
    if !(a.x.is_finite() && a.y.is_finite()) {
        return [0.0; 4];
    }
    let (x, y) = (f64::from(a.x), f64::from(a.y));
    [x, y, x + clean(a.w), y + clean(a.h)]
}

/// Turns exact edges into the rectangle of a tile: inner edges snapped and cut for the gap,
/// outer edges kept.
struct Snapper {
    step: f64,
    /// What the gap takes off the end of a tile at an inner edge, and off the start of the next.
    before: f64,
    after: f64,
    area: geometry::Edges,
}

impl Snapper {
    fn new(opts: &Options, area: geometry::Edges) -> Snapper {
        let step = opts.clean_snap();
        let gap = opts.clean_gap();
        let (before, after) = if gap <= 0.0 {
            (0.0, 0.0)
        } else if step > 0.0 {
            // In f32, as the caller's numbers are: 1 px of gap at 1/1.5 is exactly 1.5 steps.
            let steps = f64::from((opts.gap / opts.snap).round().max(1.0));
            let before = (steps / 2.0).floor();
            (before * step, (steps - before) * step)
        } else {
            (gap / 2.0, gap / 2.0)
        };
        Snapper {
            step,
            before,
            after,
            area,
        }
    }

    fn snap(&self, v: f64) -> f64 {
        if self.step > 0.0 {
            (v / self.step).round() * self.step
        } else {
            v
        }
    }

    /// The edge at `v` as the start of a tile (`start`) or its end, given the area's two ends on
    /// that axis.
    fn edge(&self, v: f64, start: bool, lo: f64, hi: f64) -> f64 {
        if start {
            if v > lo {
                (self.snap(v) + self.after).clamp(lo, hi)
            } else {
                v
            }
        } else if v < hi {
            (self.snap(v) - self.before).clamp(lo, hi)
        } else {
            v
        }
    }

    fn rect(&self, e: geometry::Edges) -> Rect {
        let a = self.area;
        let (x0, x1) = (
            self.edge(e[0], true, a[0], a[2]),
            self.edge(e[2], false, a[0], a[2]),
        );
        let (y0, y1) = (
            self.edge(e[1], true, a[1], a[3]),
            self.edge(e[3], false, a[1], a[3]),
        );
        if x1 > x0 && y1 > y0 {
            Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)
        } else {
            // Where an empty tile sits is of no meaning, but it stays inside the area.
            let (x, y) = (x0.clamp(a[0], a[2]), y0.clamp(a[1], a[3]));
            Rect::new(x as f32, y as f32, 0.0, 0.0)
        }
    }
}

/// The index of the tile that holds the point, or `None` for a point in a gap, outside every
/// tile, or not finite. Rectangles are half-open: a point on a tile's left or top edge is in it,
/// one on its right or bottom edge is not. A tile with no room is never hit. The tiles do not
/// overlap, so there is at most one.
pub fn tile_at(tiles: &[Tile], x: f32, y: f32) -> Option<usize> {
    if !(x.is_finite() && y.is_finite()) {
        return None;
    }
    tiles
        .iter()
        .position(|t| t.has_room() && t.rect.contains(x, y))
}

/// A key that moves the cursor between tiles. Non-exhaustive.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Nav {
    /// To the neighbour on that side (see [`nav`]).
    Left,
    Right,
    Up,
    Down,
    /// The first tile in size order (the largest) and the last (the Rest tile, if any).
    Home,
    End,
    /// The next tile and the previous one in size order, stopping at the ends.
    Next,
    Prev,
}

/// How far an edge may be from the cursor's edge and still count as beyond it, in logical px:
/// snapping leaves neighbours sharing an edge, and exact layouts leave them within rounding.
const NEAR: f32 = 0.25;

/// Where `key` moves the cursor from `cursor`, as an index into `tiles`. `None` when there are
/// no tiles. With no cursor the forward keys (Right, Down, Home, Next) give the first tile and
/// the others the last, as [`grid::Grid::nav`](crate::grid::Grid::nav) does; a cursor past the
/// end counts as the last tile.
///
/// `Home`, `End`, `Next` and `Prev` go by size order and count tiles with no room too, so a
/// keyboard still reaches every tile of an empty area. An arrow looks only at tiles with room
/// that lie wholly beyond the cursor tile's edge on that side (within a quarter of a pixel)
/// and picks, in turn: one whose span on the other axis overlaps the cursor tile's over one
/// that does not, the nearest edge, the largest overlap, the nearest centre on the other axis,
/// then the earliest in size order. With none beyond, the cursor stays, as a grid's does at its
/// edge.
///
/// The nearest edge comes before the largest overlap on purpose: ranking by overlap first, as
/// the first draft did, jumps over a thin neighbour for a far tile that overlaps more, and
/// then the thin tile is not reachable by the arrows (found by the reachability test on 500
/// random weights). Whether the arrows reach every tile from the first is tested on fixtures,
/// including 500 random weights, a strip 1000 by 40 and 120 random layouts; it is not a theorem
/// of the ranking.
pub fn nav(tiles: &[Tile], cursor: Option<usize>, nav: Nav) -> Option<usize> {
    let last = tiles.len().checked_sub(1)?;
    let Some(at) = cursor.map(|c| c.min(last)) else {
        return Some(match nav {
            Nav::Right | Nav::Down | Nav::Home | Nav::Next => 0,
            Nav::Left | Nav::Up | Nav::End | Nav::Prev => last,
        });
    };
    Some(match nav {
        Nav::Home => 0,
        Nav::End => last,
        Nav::Next => (at + 1).min(last),
        Nav::Prev => at.saturating_sub(1),
        arrow => neighbour(tiles, at, arrow).unwrap_or(at),
    })
}

/// The best tile beyond tile `at` in the direction of `arrow`, by the ranking of [`nav`].
fn neighbour(tiles: &[Tile], at: usize, arrow: Nav) -> Option<usize> {
    let c = tiles[at].rect;
    let horizontal = matches!(arrow, Nav::Left | Nav::Right);
    // The span of a rectangle on the axis the arrow moves along and on the other one.
    let (c_main, c_cross) = if horizontal {
        ((c.x, c.right()), (c.y, c.bottom()))
    } else {
        ((c.y, c.bottom()), (c.x, c.right()))
    };
    let mut best: Option<(usize, [f32; 4])> = None;
    for (j, t) in tiles.iter().enumerate() {
        if j == at || !t.has_room() {
            continue;
        }
        let r = t.rect;
        let (main, cross) = if horizontal {
            ((r.x, r.right()), (r.y, r.bottom()))
        } else {
            ((r.y, r.bottom()), (r.x, r.right()))
        };
        let gap = match arrow {
            Nav::Right | Nav::Down => main.0 - c_main.1,
            _ => c_main.0 - main.1,
        };
        if gap < -NEAR {
            continue;
        }
        let overlap = (cross.1.min(c_cross.1) - cross.0.max(c_cross.0)).max(0.0);
        let apart = ((cross.0 + cross.1) - (c_cross.0 + c_cross.1)).abs() / 2.0;
        // Smaller is better, so the overlap is negated.
        let touching = if overlap > 0.0 { 0.0 } else { 1.0 };
        let rank = [touching, gap.max(0.0), -overlap, apart];
        let better = best.is_none_or(|(_, b)| {
            rank.iter()
                .zip(b.iter())
                .find_map(|(a, b)| ((a - b).abs() > 1e-3).then_some(a < b))
                .unwrap_or(false)
        });
        if better {
            best = Some((j, rank));
        }
    }
    best.map(|(j, _)| j)
}

/// The index of the tile for the caller's `key`: the Rest tile for [`REST_KEY`], else the tile
/// whose key it is. `None` for no key, a key with no tile of its own (an item in the Rest tile
/// or one that was dropped) or an empty list. This is how the caller maps its selection to the
/// cursor of [`nav`].
pub fn position(tiles: &[Tile], key: Option<usize>) -> Option<usize> {
    let key = key?;
    if key == REST_KEY {
        return tiles.iter().position(Tile::is_rest);
    }
    tiles.iter().position(|t| t.key == Some(key))
}

/// The colour to write on tiles whose ground may be any of `grounds` (the fill, and the same
/// fill under the hatch's tint and stripes): the first of white, the palette's `text`, the
/// palette's `page` and black that reaches 4.5:1 against every ground
/// ([`cover::contrast`](crate::cover::contrast)). White comes first because it is what the
/// mockup writes; the palette's colours come next so that a light palette's dark text is
/// there for a light fill. When none reaches it, whichever of black and white has the larger
/// worst-case contrast. No grounds gives white.
pub fn ink_on(pal: &Palette, grounds: &[Rgb]) -> Rgb {
    const WHITE: Rgb = [255, 255, 255];
    const BLACK: Rgb = [0, 0, 0];
    let worst = |ink: Rgb| {
        grounds
            .iter()
            .map(|g| contrast(ink, *g))
            .fold(f32::INFINITY, f32::min)
    };
    if let Some(c) = [WHITE, pal.text, pal.page, BLACK]
        .into_iter()
        .find(|c| worst(*c) >= 4.5)
    {
        return c;
    }
    if worst(BLACK) >= worst(WHITE) {
        BLACK
    } else {
        WHITE
    }
}

#[cfg(test)]
mod draw_tests;
#[cfg(test)]
mod sheet;
#[cfg(test)]
mod tests;
