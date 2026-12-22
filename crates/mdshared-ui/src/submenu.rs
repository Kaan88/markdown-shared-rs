//! Submenus: an item of a menu that opens another menu at its side, and the cascade of menus
//! that makes. Also the geometry of a menu anchored to a rectangle, which keeps a context menu
//! on screen at any corner.
//!
//! A [`Cascade`] is a tree of [`Node`]s (an item and, for an item that opens a submenu, its
//! children) and the menus that are open along one path through it, the root first, each a
//! [`menu::Menu`](crate::menu::Menu) placed [`beside`](crate::menu::Menu::beside) the row that
//! opened it. The application owns the events and the time. It passes the pointer with the
//! time of the event ([`Cascade::pointer`]), a click ([`Cascade::click`]), a key
//! ([`Cascade::key`]) or a wheel turn ([`Cascade::wheel`]), and acts on what comes back: a
//! `bool` that says whether to draw again, or an [`Outcome`] (an item chosen, the cascade to
//! close, a key it did not use). Nothing here reads a clock.
//!
//! Over a list or a page, use [`Cascade::route_pointer`] and [`Cascade::route_wheel`] in place
//! of `pointer` and `wheel`: they also say whether the point is the cascade's. While it is open,
//! give it pointer events first; when it says `over`, do not pass the event on; clear the hover
//! of what is underneath when it opens; and on [`Outcome::Outside`] close it and, as Windows
//! does, keep the press from what is under it. See [`popup`](crate::popup).
//!
//! The hover delay: resting on a row that opens a submenu opens it [`DELAY`] after the
//! pointer came onto the row, and resting on another row of a menu whose submenu is open closes
//! or replaces that submenu after the same delay, so a pointer that only crosses a row changes
//! nothing. The application asks [`Cascade::deadline`] when that is due, wakes then
//! (`ControlFlow::WaitUntil`, or [`Animator::wake_at`]) and calls [`Cascade::tick`].
//!
//! The aim test: a pointer that leaves the row of an open submenu and crosses other rows on
//! its way to the submenu must not close it. While the pointer moves inside the triangle whose
//! point is where it last was not on such a way ([`aims_at`]) and whose base is the near edge
//! of the submenu, the open row stays lit and nothing else is lit; only once the pointer rests
//! there for the delay, or leaves the triangle, does the row under it count.
//!
//! Keys: Up and Down move in the menu that has the keys (the one the pointer was last in, or
//! the one Right went into), closing any submenu of it; Right, Enter and Space on a row that
//! opens a submenu open it at once and move the keys into it; Left and Escape close the
//! innermost submenu and give the keys back to its menu; Escape in the root is
//! [`Outcome::Close`]. Left in the root and Right on a row without a submenu are
//! [`Outcome::Ignored`], so an application with a menu bar moves to the menu beside.
//!
//! A key acts on what is open now: a change the pointer asked for that still waits is made
//! before the key ([`Cascade::key`]), so the key acts on what is lit. An application whose
//! Escape closes only the submenu wants the opposite for Escape and Left, because a waiting
//! close would otherwise run first and take the menu the key meant to land on. It calls
//! [`Cascade::cancel_wait`] before forwarding the key, which drops the wait, lights the row
//! that opened each open submenu again (the pointer had lit another) and gives the keys to the
//! innermost open menu; or it turns on [`Cascade::keys_cancel_wait`], where `key` does that
//! itself for those two keys, and Left closes the innermost open submenu even when the keys are
//! in the menu before it.
//!
//! Rich rows: a cascade made with [`Cascade::new_marked`] from [`MarkedNode`]s holds, at every
//! level, the rows of [`Menu::new_marked`]: danger and heading rows, two-line rows with a
//! lead, inline leads, chips, current and hint-pill rows, radio and multi-check marks. The
//! design is the one that needs no change to [`Node`] (its fields are public, so an
//! application may build it with a literal): a `MarkedNode` is a second node type holding a
//! `MarkedItem`, `Node` converts into it, and [`Cascade::new`] is `new_marked` of the converted
//! nodes, so one code path makes every level's menu. A cascade of plain nodes makes menus with
//! no rich part, which draw and answer as a [`Menu::new`] does (a test compares the pixels).
//! Every geometry reads the menu's own row rectangles, so hit-testing, the keys and the
//! anchor of a submenu use the rows' real heights; a heading is disabled, so the pointer and
//! the keys pass over it and it opens nothing; a two-line row opens a submenu with its arrow at
//! the right, centred on its height. A multi-check row turns over when chosen and
//! [`Cascade::keeps_open`] says the application leaves the cascade open.
//!
//! The geometry, as plain functions of rectangles: [`around`] places a menu by a rectangle or
//! a point (below and to the right, flipped above or to the left where it would not fit) and
//! [`beside`] places a submenu by its row (to the right, flipped to the left, slid up to stay
//! inside the area).
//!
//! Root options, all off by default (a cascade that uses none is placed and drawn as it always
//! was): [`Cascade::min_width`] makes the root at least so wide (a submenu keeps the width its
//! rows give it), [`Cascade::align_right`] lines the root's right edge up with the anchor's and
//! makes its submenus open leftward first, [`Cascade::slide_to_fit`] slides a root up at the
//! bottom edge in place of flipping it above its anchor ([`around_by`], [`RootAlign`],
//! [`RootFit`]), and [`Cascade::high_contrast`] draws every menu's lit row as
//! [`Menu::set_high_contrast`] does.
//!
//! Filtered levels and children that arrive later, both off by default: [`Cascade::root_filter`]
//! and [`MarkedNode::with_filter`] put a filter field at the top of a level ([`Cascade::key_typed`]
//! takes the keys; a filter narrows its own level only), and [`MarkedNode::lazy`],
//! [`Cascade::take_wanted`] and [`Cascade::set_children`] fill a submenu in after it is open,
//! with a placeholder row until they arrive. The notes are in `submenu_levels.rs`'s module
//! documentation (`levels`).
//!
//! [`MarkedNode::folder_picker`] opens a filter and a foldable tree together in one level.
//! A folder's label chooses it and its disclosure changes the tree inside the level.
//!
//! Deliberately not here: right-to-left (submenus open to the right first and the arrow
//! points right); changing the tree of an open cascade other than the children of a row
//! ([`Cascade::set_children`]; otherwise make a new one); a submenu leaving with an animation (it goes at once, as on Windows; only
//! its entrance plays, in [`Cascade::draw_animated`]); scrolling a tall menu by resting on
//! arrows at its ends (the wheel scrolls it); a menu bar (that is
//! [`menu_strip`](crate::menu_strip), which keeps one cascade for the open menu and moves on
//! [`Outcome::Ignored`]); a submenu that opens with no delay at all,
//! other than by [`Cascade::with_delay`] of zero; a filter that searches below its own level.

use std::time::{Duration, Instant};

use crate::anim::{Animator, AsId, fluent, pop};
use crate::gfx::{Painter, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::{AccessMatch, Around, Item, Look, MENU_DROP, Menu};
use crate::scroll::BarOutcome;
use crate::theme::Palette;

#[path = "submenu_marks.rs"]
mod marks;
pub use marks::MarkedNode;

#[path = "submenu_levels.rs"]
mod levels;
pub use levels::ChildrenWanted;

#[path = "submenu_picker.rs"]
pub(crate) mod picker;
#[cfg(feature = "host")]
pub use picker::host::FolderPickerInput;
pub use picker::{FolderPicker, FolderRow};

#[path = "submenu_glass.rs"]
mod glass;

#[path = "submenu_place.rs"]
mod place;
pub use place::{RootAlign, RootFit, around_by};

/// How long the pointer rests on a row before its submenu opens, or on another row before the
/// open submenu closes or gives way: Windows' own default (`SPI_GETMENUSHOWDELAY`).
pub const DELAY: Duration = Duration::from_millis(400);

/// The gap between a menu and a submenu beside it, in logical px.
pub const GAP: f32 = 2.0;

/// How far from the edges of its area a placed menu stays, in logical px.
pub const MARGIN: f32 = 4.0;

/// How much the base of the aim triangle reaches past the submenu's top and bottom, so a
/// pointer aimed at its first or last row is not cut off by a pixel.
const SLACK: f32 = 6.0;

/// The longest delay [`Cascade::with_delay`] takes.
const LONGEST: Duration = Duration::from_secs(10);

/// Where [`around`] or [`beside`] put a menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// The menu's rectangle: as tall as the menu, or as tall as the area allows for a menu that
    /// is taller (it then scrolls).
    pub rect: Rect,
    /// The menu went to the left: flipped by `around`, or on the left side by `beside`.
    pub left: bool,
    /// The menu went above its anchor (`around` only).
    pub above: bool,
}

/// The part of `area` a menu may use: the area less [`MARGIN`] on every side, never of a
/// negative size.
fn room(area: Rect) -> Rect {
    Rect::new(
        area.x + MARGIN,
        area.y + MARGIN,
        (area.w - 2.0 * MARGIN).max(0.0),
        (area.h - 2.0 * MARGIN).max(0.0),
    )
}

/// A size as given, with NaN and negative sizes taken as none.
fn size(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.max(0.0) }
}

/// Whether `len` from `start` lies within `lo..hi`.
fn fits(start: f32, len: f32, lo: f32, hi: f32) -> bool {
    start >= lo && start + len <= hi
}

/// `start` moved as little as it takes to put `len` from it within `lo..hi`; the low end wins
/// when it cannot.
fn push_in(start: f32, len: f32, lo: f32, hi: f32) -> f32 {
    start.min(hi - len).max(lo)
}

/// Places a menu `w` by `h` by `anchor`, inside `area` less [`MARGIN`]: below the anchor with
/// its left edge at the anchor's left. Where it would cross the bottom of the area it goes
/// above the anchor (its bottom at the anchor's top), and where it would cross the right it
/// goes to the left (its right edge at the anchor's right). A point is an anchor of no size.
///
/// On an axis where it fits on neither side, the menu goes to the side with more room and is
/// pushed inside the area, over the anchor; a menu taller than the area is as tall as the area
/// (and scrolls), one wider is as wide. NaN and negative sizes are none; an area too small for
/// its margins has no room, and the menu is put at its inner corner with no size.
pub fn around(w: f32, h: f32, anchor: Rect, area: Rect) -> Placement {
    around_by(w, h, anchor, area, RootAlign::Left, RootFit::Flip)
}

/// The least height [`around_clear`] cuts a menu to beside its anchor: one row and the menu's
/// padding. With less room on both sides it places the menu as [`around`] does, over the anchor.
const MIN_CLEAR: f32 = 48.0;

/// [`around`], except that a menu never covers `anchor` vertically: where it fits neither below
/// nor above, it goes to the side with more room and is cut to that room (it scrolls), its edge
/// against the anchor's, instead of being pushed over the anchor. Left and right are as in
/// [`around`]. An anchor partly outside the area still gets a menu inside it: the result is
/// pushed in as a last resort. For a drop-down's list, which must not hide its field, unless
/// less than [`MIN_CLEAR`] would show on either side: then it is placed as [`around`] places it.
pub(crate) fn around_clear(w: f32, h: f32, anchor: Rect, area: Rect) -> Placement {
    let placed = around(w, h, anchor, area);
    let room = room(area);
    let h = size(h);
    let (lo, hi) = (room.y, room.bottom());
    if fits(anchor.bottom(), h, lo, hi) || fits(anchor.y - h, h, lo, hi) {
        return placed;
    }
    let (below, above) = ((hi - anchor.bottom()).max(0.0), (anchor.y - lo).max(0.0));
    let up = above > below;
    let shown = h.min(if up { above } else { below }).min(room.h);
    if shown < h.min(MIN_CLEAR) {
        // Not even a row fits on either side: a sliver, or nothing, that still takes every
        // key. Cover the anchor instead, as a plain menu does.
        return placed;
    }
    let y = if up {
        anchor.y - shown
    } else {
        anchor.bottom()
    };
    Placement {
        rect: Rect::new(
            placed.rect.x,
            push_in(y, shown, lo, hi),
            placed.rect.w,
            shown,
        ),
        left: placed.left,
        above: up,
    }
}

/// Places a submenu `w` by `h` beside `item`, the row that opens it as wide as its menu,
/// inside `area` less [`MARGIN`]: [`GAP`] px to the right of it, or to the left first when
/// `leftward`, with its first row level with the item (the menu's padding above the item's
/// top). It goes to the other side when it would leave the area there, and to the side with
/// more room, pushed inside the area over its menu, when it fits on neither. It slides up as far
/// as it takes to end inside the area, and never above the area's top; a submenu taller than
/// the area is as tall as the area and scrolls. NaN and negative sizes are none.
pub fn beside(w: f32, h: f32, item: Rect, area: Rect, leftward: bool) -> Placement {
    beside_with(w, h, item, area, leftward, &Look::ROUNDED)
}

/// [`beside`] for a submenu drawn in `look` ([`Menu::with_look`]): `look.gap` from its menu
/// in place of [`GAP`], and its first row level with the item by `look.pad` in place of the
/// rounded look's padding. The look's sizes are made [`sane`](Look::sane) first.
pub fn beside_with(
    w: f32,
    h: f32,
    item: Rect,
    area: Rect,
    leftward: bool,
    look: &Look,
) -> Placement {
    let look = look.sane();
    beside_at(w, h, item, area, leftward, look.gap, item.y - look.pad)
}

/// The geometry under [`beside_with`], with the two numbers a look gives it passed plainly:
/// `gap` between `item` and the menu, and `top`, where the menu's top edge goes before it is
/// slid inside the area. [`overlay::beside`](crate::overlay::beside) places a bubble with it,
/// with a `top` that centres the bubble on its anchor.
pub(crate) fn beside_at(
    w: f32,
    h: f32,
    item: Rect,
    area: Rect,
    leftward: bool,
    gap: f32,
    top: f32,
) -> Placement {
    let room = room(area);
    let w = size(w).min(room.w);
    let shown = size(h).min(room.h);
    let (lo, hi) = (room.x, room.right());
    let right = (item.right() + gap, false);
    let left = (item.x - gap - w, true);
    let order = if leftward {
        [left, right]
    } else {
        [right, left]
    };
    let (x, went_left) = order
        .into_iter()
        .find(|&(x, _)| fits(x, w, lo, hi))
        .unwrap_or_else(|| {
            let more_left = item.x - lo > hi - item.right();
            let x = if more_left { left.0 } else { right.0 };
            (push_in(x, w, lo, hi), more_left)
        });
    let y = push_in(top, shown, room.y, room.bottom());
    Placement {
        rect: Rect::new(x, y, w, shown),
        left: went_left,
        above: false,
    }
}

/// The aim test: whether a pointer that was at `from` and is now at `to` is on its way to
/// `target`, an open submenu. True when `to` lies in the triangle (edges included) whose point
/// is `from` and whose base is the edge of `target` nearer `from`, reaching a few px past its
/// top and bottom. False for an empty target and for any coordinate that is not finite.
pub fn aims_at(from: (f32, f32), to: (f32, f32), target: Rect) -> bool {
    let finite = [
        from.0, from.1, to.0, to.1, target.x, target.y, target.w, target.h,
    ]
    .iter()
    .all(|v| v.is_finite());
    if !finite || target.w <= 0.0 || target.h <= 0.0 {
        return false;
    }
    let near = if target.cx() >= from.0 {
        target.x
    } else {
        target.right()
    };
    let top = (near, target.y - SLACK);
    let bottom = (near, target.bottom() + SLACK);
    let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let d = [
        cross(from, top, to),
        cross(top, bottom, to),
        cross(bottom, from, to),
    ];
    let negative = d.iter().any(|&v| v < 0.0);
    let positive = d.iter().any(|&v| v > 0.0);
    !(negative && positive)
}

/// One item of a cascade: the menu item, and the items of the submenu it opens. An item with no
/// children is an ordinary item; one with children opens them and is never chosen itself.
#[derive(Clone, Debug)]
pub struct Node<T> {
    pub item: Item<T>,
    pub children: Vec<Node<T>>,
}

impl<T> Node<T> {
    /// An item that opens nothing.
    pub fn new(item: Item<T>) -> Node<T> {
        Node {
            item,
            children: Vec::new(),
        }
    }

    /// An item that opens a submenu of `children`.
    pub fn submenu(item: Item<T>, children: Vec<Node<T>>) -> Node<T> {
        Node { item, children }
    }

    /// Whether the item opens a submenu: it has children.
    pub fn opens(&self) -> bool {
        !self.children.is_empty()
    }
}

impl<T> From<Item<T>> for Node<T> {
    fn from(item: Item<T>) -> Node<T> {
        Node::new(item)
    }
}

/// What a click or a key did to a [`Cascade`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    /// Taken, and nothing changed that is drawn.
    Nothing,
    /// Taken; draw again.
    Changed,
    /// An item was chosen, by a click, Enter, Space or its access key. The application acts on
    /// it and closes the cascade.
    Chosen(T),
    /// Escape with no submenu open: the application closes the cascade.
    Close,
    /// A click outside every open menu: the application closes the cascade (and may pass the
    /// click on to what is under it).
    Outside,
    /// A key the cascade does not use: Left in the root, Right on a row without a submenu, a
    /// letter that is no access key, Tab. The application may move to the next menu of a menu
    /// bar, or handle the key as it would without a menu.
    Ignored,
}

/// A change the pointer asked for, due once it has rested: at `due`, the menu at `level` is
/// lit at `row` and the submenu of that row is the one open (none for `None` or a row that
/// opens nothing).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pending {
    level: usize,
    row: Option<usize>,
    due: Instant,
}

/// A menu with submenus, and the menus of it that are open. See the module's documentation
/// for the delay, the aim test and the keys.
///
/// Levels count from the root, 0. The menu at level `k + 1` is the submenu of the row
/// `path()[k]` of the menu at level `k`, and that row stays lit while it is open.
pub struct Cascade<T> {
    nodes: Vec<MarkedNode<T>>,
    anchor: Rect,
    /// The open menus, the root first; never empty.
    menus: Vec<Menu<T>>,
    /// For each open submenu, the row of the menu before it that opened it.
    path: Vec<usize>,
    /// The level that has the keys.
    focus: usize,
    pending: Option<Pending>,
    /// The point of the aim triangle: where the pointer last was not on its way to a submenu.
    apex: Option<(f32, f32)>,
    /// Where the pointer last was.
    last: Option<(f32, f32)>,
    delay: Duration,
    access: bool,
    access_visible: bool,
    keys_cancel_wait: bool,
    picker_escape_closed: bool,
    picker_tab_forwarded: bool,
    #[cfg(feature = "host")]
    hosted_picker_session: Option<std::sync::Arc<()>>,
    look: Look,
    /// Whether the item last chosen keeps the cascade open ([`Cascade::keeps_open`]).
    keep_open: bool,
    /// The least width of the root menu ([`Cascade::min_width`]); zero for none.
    min_w: f32,
    /// Which edge of the anchor the root lines up with ([`Cascade::align_right`]).
    align: RootAlign,
    /// What the root does at the bottom edge ([`Cascade::slide_to_fit`]).
    fit: RootFit,
    /// Every menu draws its lit row as under high contrast ([`Cascade::high_contrast`]).
    high_contrast: bool,
    /// The placeholder of the root's filter field ([`Cascade::root_filter`]).
    root_filter: Option<String>,
    /// Rows whose children the application is asked for ([`Cascade::take_wanted`]).
    wanted: Vec<ChildrenWanted<T>>,
    /// The keys, not the pointer, moved into the menu that has them last.
    by_key: bool,
}

impl<T: Clone> Cascade<T> {
    /// A cascade of `nodes` whose root menu is anchored to `anchor` and kept on screen at any
    /// corner ([`around`]): a context menu on a selection, a drop-down under a button. Only the
    /// root is open.
    pub fn new(nodes: Vec<Node<T>>, anchor: Rect) -> Cascade<T> {
        Self::new_marked(nodes.into_iter().map(MarkedNode::from).collect(), anchor)
    }

    /// A cascade of `nodes` opened at the point `x`, `y` (where a right-click was).
    pub fn at(nodes: Vec<Node<T>>, x: f32, y: f32) -> Cascade<T> {
        Cascade::new(nodes, Rect::new(x, y, 0.0, 0.0))
    }

    /// Reads the labels of every menu of the cascade for access keys
    /// ([`Menu::access_keys`]); off by default. Called on a cascade that is open, it closes
    /// its submenus.
    pub fn access_keys(mut self, on: bool) -> Self {
        self.access = on;
        self.reset();
        self
    }

    /// Whether the marked letters are drawn underlined, in every open menu and in those opened
    /// later ([`Menu::set_access_visible`]).
    pub fn set_access_visible(&mut self, on: bool) {
        self.access_visible = on;
        for menu in &mut self.menus {
            menu.set_access_visible(on);
        }
    }

    /// The same cascade with another hover delay (default [`DELAY`]); a delay longer than ten
    /// seconds is ten seconds.
    pub fn with_delay(mut self, delay: Duration) -> Self {
        self.delay = delay.min(LONGEST);
        self
    }

    /// Draws every menu of the cascade in `look` ([`Menu::with_look`]; default
    /// [`Look::ROUNDED`]), its submenus `look.gap` from their menus. Called on a cascade that is
    /// open, it closes its submenus.
    pub fn with_look(mut self, look: Look) -> Self {
        self.look = look.sane();
        self.reset();
        self
    }

    /// Whether Escape and Left act on what is open now instead of on what the pointer last
    /// asked for; off by default. On, [`key`](Self::key) does for those two keys what
    /// [`cancel_wait`](Self::cancel_wait) does, and Left closes the innermost open submenu even
    /// when the keys are in the menu before it, where it is [`Outcome::Ignored`] otherwise;
    /// either key leaves the rows that opened the menus still open lit. With the switch off, a
    /// close the pointer asked for less than [`DELAY`] ago runs first, and Escape then finds
    /// the root alone open and is [`Outcome::Close`], which takes the whole menu.
    pub fn keys_cancel_wait(mut self, on: bool) -> Self {
        self.keys_cancel_wait = on;
        self
    }

    /// Makes the root menu at least `w` logical px wide, as a drop-down's list is at least as
    /// wide as its button ([`Menu::min_width`]). The widest row still widens it, the menu's
    /// own limit (420 px) and the area still narrow it, and a width that is not finite or not
    /// positive asks for nothing, which is the default. Only the root: a submenu keeps the
    /// width its rows give it, because a submenu is not under a control whose width it
    /// should match. Called on a cascade that is open, it closes its submenus.
    pub fn min_width(mut self, w: f32) -> Self {
        self.min_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
        self.reset();
        self
    }

    /// Lines the root menu's right edge up with the anchor's right edge ([`RootAlign::Right`]):
    /// a menu from a button at the window's right. Where it would not fit that way it goes to
    /// the right of the anchor's left edge. The root counts as opened to the left
    /// ([`Menu::opened_left`]), so its submenus open leftward first and flip to the right where
    /// there is no room, as submenus of a flipped menu always did. Off by default. Called on a
    /// cascade that is open, it closes its submenus.
    pub fn align_right(mut self) -> Self {
        self.align = RootAlign::Right;
        self.reset();
        self
    }

    /// Places the root with `align` ([`RootAlign`]); `RootAlign::Left` is the default.
    pub fn align(mut self, align: RootAlign) -> Self {
        self.align = align;
        self.reset();
        self
    }

    /// Where the root would cross the bottom of the area, slides it up just far enough to fit
    /// instead of putting it above the anchor ([`RootFit::Slide`]): a context menu opened with
    /// [`Cascade::at`] keeps its top-left at the pointer until the area's bottom stops it. Off by
    /// default, where the root flips above the anchor. Submenus already slide up. Called on a
    /// cascade that is open, it closes its submenus.
    pub fn slide_to_fit(mut self) -> Self {
        self.fit = RootFit::Slide;
        self.reset();
        self
    }

    /// Places the root with `fit` ([`RootFit`]); `RootFit::Flip` is the default.
    pub fn fit(mut self, fit: RootFit) -> Self {
        self.fit = fit;
        self.reset();
        self
    }

    /// Draws the lit row of every menu of the cascade as Windows does under high contrast
    /// ([`Menu::set_high_contrast`]): filled with the palette's `accent`, its label, mark and
    /// hint in `on_accent`, at once. Pass the host's `Cx::high_contrast` or
    /// [`platform::system_high_contrast`](crate::platform::system_high_contrast), with the
    /// palette of [`Tokens::high_contrast`](crate::tokens::Tokens::high_contrast) or the
    /// system colours. Applies to the menus open now and to those opened later; off by
    /// default, which draws as before.
    pub fn high_contrast(mut self, on: bool) -> Self {
        self.set_high_contrast(on);
        self
    }

    /// [`high_contrast`](Self::high_contrast) on a cascade already made, for a host whose
    /// contrast setting changes while the cascade is open. Nothing closes.
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
        for menu in &mut self.menus {
            menu.set_high_contrast(on);
        }
    }

    /// Moves the rectangle the root hangs from to `anchor`, for an owner whose control moved
    /// under an open cascade (the title of an in-window menu bar after a resize). Nothing
    /// closes and nothing is lit differently; the next placement uses it. The same anchor
    /// again changes nothing.
    ///
    /// An open folder picker keeps its first anchor only while its placement area and scale
    /// stay the same ([`place_in`](Self::place_in)); a new root anchor forgets that anchor,
    /// so the picker follows its row to the root's new place at the next placement.
    pub(crate) fn set_anchor(&mut self, anchor: Rect) {
        if self.anchor == anchor {
            return;
        }
        self.anchor = anchor;
        let around = if self.align == RootAlign::Left && self.fit == RootFit::Flip {
            Around::Below(anchor)
        } else {
            Around::By(anchor, self.align, self.fit)
        };
        self.menus[0].set_around(around);
        for menu in &mut self.menus[1..] {
            if let Some(picker) = &mut menu.picker {
                picker.anchor_space = None;
            }
        }
    }

    fn reset(&mut self) {
        self.picker_escape_closed = false;
        self.picker_tab_forwarded = false;
        self.menus = vec![self.root()];
        self.path.clear();
        self.focus = 0;
        self.pending = None;
    }

    fn root(&self) -> Menu<T> {
        let mut menu = self
            .menu_of(&self.nodes, self.root_filter.as_deref())
            .min_width(self.min_w);
        if self.align == RootAlign::Left && self.fit == RootFit::Flip {
            // The placement every cascade had before the options: the same call.
            return menu.around(self.anchor);
        }
        menu.set_around(Around::By(self.anchor, self.align, self.fit));
        menu
    }

    fn menu_of(&self, nodes: &[MarkedNode<T>], filter: Option<&str>) -> Menu<T> {
        let items = nodes.iter().map(|n| n.item.clone());
        let rows = nodes.iter().enumerate().filter(|(_, n)| n.opens());
        self.build(items, rows.map(|(i, _)| i), filter)
    }

    /// The menu of `items`, `rows` of which open submenus, with the cascade's options.
    fn build(
        &self,
        items: impl IntoIterator<Item = crate::menu::MarkedItem<T>>,
        rows: impl IntoIterator<Item = usize>,
        filter: Option<&str>,
    ) -> Menu<T> {
        let mut menu = Menu::new_marked(items, 0.0, 0.0, false)
            .access_keys(self.access)
            .submenu_rows(rows)
            .with_look(self.look);
        if let Some(placeholder) = filter {
            menu = menu.with_filter(placeholder);
        }
        menu.set_access_visible(self.access_visible);
        menu.set_high_contrast(self.high_contrast);
        menu
    }

    /// The nodes of the menu at the end of `path`.
    fn nodes_at(&self, path: &[usize]) -> &[MarkedNode<T>] {
        let mut nodes = &self.nodes[..];
        for &i in path {
            nodes = nodes.get(i).map_or(&[][..], |n| &n.children[..]);
        }
        nodes
    }

    /// How many menus are open: 1 for the root alone.
    pub fn depth(&self) -> usize {
        self.menus.len()
    }

    /// The open menu at `level`, for its [`rect`](Menu::rect), its rows and its highlight.
    pub fn menu(&self, level: usize) -> Option<&Menu<T>> {
        self.menus.get(level)
    }

    /// The open menu at `level`, to change: an item's `enabled` or `checked` while it is open.
    /// Its items stay the ones of the tree; a different number of them is the application's
    /// mistake, which picks nothing stale ([`Menu::chosen`]) but may light the wrong row.
    pub fn menu_mut(&mut self, level: usize) -> Option<&mut Menu<T>> {
        self.menus.get_mut(level)
    }

    /// The rows that opened the open submenus, from the root: empty when only the root is
    /// open.
    pub fn path(&self) -> &[usize] {
        &self.path
    }

    /// The level of the menu that has the keys.
    pub fn focus(&self) -> usize {
        self.focus
    }

    /// When a change the pointer asked for is due ([`tick`](Self::tick)): the application
    /// wakes then. `None` when nothing waits.
    pub fn deadline(&self) -> Option<Instant> {
        self.pending.map(|p| p.due)
    }

    /// Drops a change the pointer asked for that still waits, without making it: nothing is
    /// opened or closed, and [`deadline`](Self::deadline) is `None` afterwards. Returns true
    /// when something was waiting and is dropped, false when nothing was waiting, in which
    /// case nothing at all is touched.
    ///
    /// The menus go back onto their open path: the pointer had lit the row it moved onto,
    /// though that row's submenu never opened, so the row that opened each open submenu is lit
    /// again, and the keys go to the innermost open menu. What is drawn changes when the
    /// pointer had lit another row; nothing else does.
    ///
    /// The application calls it before a key that must act on what is open now: a submenu is
    /// open and a close of it waits because the pointer moved onto another row of its menu, or
    /// onto that menu's padding, less than [`DELAY`] ago. Without it [`key`](Self::key) makes
    /// the close first: Escape then finds only the root open and is [`Outcome::Close`], which
    /// takes the whole menu, and Left with the keys in the root is [`Outcome::Ignored`], which
    /// a menu bar takes as "move to the menu beside". After it, both close the innermost
    /// submenu only.
    ///
    /// [`keys_cancel_wait`](Self::keys_cancel_wait) has `key` do this itself for those two keys.
    pub fn cancel_wait(&mut self) -> bool {
        if self.pending.take().is_none() {
            return false;
        }
        let last = self.menus.len() - 1;
        self.hold_path(last);
        self.focus = last;
        true
    }

    /// Whether `x`, `y` is in any open menu (as last placed).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.menus.iter().any(|m| m.contains(x, y))
    }

    /// The deepest open menu under the point: submenus are drawn over the menus before them.
    fn level_at(&self, x: f32, y: f32) -> Option<usize> {
        (0..self.menus.len())
            .rev()
            .find(|&k| self.menus[k].contains(x, y))
    }

    /// The enabled row of the menu at `level` under the point.
    fn row_at(&self, level: usize, x: f32, y: f32) -> Option<usize> {
        let menu = &self.menus[level];
        let (x, y) = menu.pointer_position(x, y)?;
        if !menu.body_contains(x, y) {
            return None;
        }
        (0..menu.items.len())
            .find(|&i| menu.row_rect(i).contains(x, y))
            .filter(|&i| menu.items[i].enabled && !menu.hidden(i))
    }

    /// Whether row `row` of the menu at `level` opens a submenu now: it has children and is
    /// enabled.
    fn opens(&self, level: usize, row: usize) -> bool {
        let enabled = self.menus[level].items.get(row).is_some_and(|i| i.enabled);
        enabled
            && self
                .nodes_at(&self.path[..level])
                .get(row)
                .is_some_and(|n| n.opens())
    }

    /// Closes every submenu after `level`.
    fn close_after(&mut self, level: usize) {
        self.menus.truncate(level + 1);
        self.path.truncate(level);
        self.focus = self.focus.min(level);
    }

    /// Opens the submenu of row `row` of the menu at `level`, closing whatever was open after
    /// that menu. False, and nothing closed, when the row opens nothing.
    fn open(&mut self, level: usize, row: usize) -> bool {
        if !self.opens(level, row) {
            return false;
        }
        self.close_after(level);
        self.path.push(row);
        let path = self.path.clone();
        self.on_open(&path);
        let mut menu = self.submenu_at(&path);
        menu.set_around(Around::Beside(Rect::default(), false));
        self.menus.push(menu);
        if self.menus[level + 1].picker.is_some() {
            self.focus = level + 1;
        }
        self.menus[level].hover = Some(row);
        true
    }

    /// Lights the rows that opened the submenus, in the menus before `level`.
    fn hold_path(&mut self, level: usize) {
        for j in 0..level.min(self.path.len()) {
            self.menus[j].hover = Some(self.path[j]);
        }
    }

    /// What is drawn of the state: which submenus are open and which rows are lit.
    fn lit(&self) -> (Vec<usize>, Vec<(Option<usize>, bool)>) {
        (
            self.path.clone(),
            self.menus
                .iter()
                .map(|m| (m.hover, m.pointer_hover_fill_only()))
                .collect(),
        )
    }

    /// Asks for the menu at `level` to be lit at `row`, with the submenu of that row open,
    /// once the delay has passed. Asked again for the same, it keeps the time first asked, so
    /// a pointer moving within a row does not put its submenu off.
    fn schedule(&mut self, level: usize, row: Option<usize>, now: Instant) {
        if self
            .pending
            .is_some_and(|p| p.level == level && p.row == row)
        {
            return;
        }
        self.pending = Some(Pending {
            level,
            row,
            due: now.checked_add(self.delay).unwrap_or(now),
        });
    }

    /// The pointer moved to `x`, `y` at `now`. Lights the row under it at once, and asks for
    /// the submenu of that row (or for the open submenu to close) after the delay; on its way
    /// to an open submenu it lights nothing new (the aim test). Outside every menu it lights
    /// nothing in the innermost menu and changes nothing else. Returns true if what is drawn
    /// changed. The menus must have been placed ([`place_in`](Self::place_in), or a draw).
    pub fn pointer(&mut self, x: f32, y: f32, now: Instant) -> bool {
        self.by_key = false;
        let before = self.lit();
        let point = (x, y);
        let hit = self.level_at(x, y);
        let mut picker_changed = false;
        if let Some(k) = self.folder_picker_level() {
            let row = (hit == Some(k)).then(|| self.row_at(k, x, y)).flatten();
            let picker = self.menus[k].picker.as_mut().expect("folder picker level");
            picker_changed = picker.pointer != row;
            picker.pointer = row;
            if hit == Some(k) {
                self.focus = k;
                self.hold_path(k);
                self.pending = None;
                self.apex = Some(point);
                self.last = Some(point);
                return picker_changed || before != self.lit();
            }
        }
        match hit {
            None => {
                self.pending = None;
                let last = self.menus.len() - 1;
                if self.menus[last].picker.is_none() {
                    self.menus[last].set_pointer_hover(None);
                }
                self.hold_path(last);
                self.apex = Some(point);
            }
            Some(k) => {
                if self.pending.is_some_and(|p| p.level != k) {
                    self.pending = None;
                }
                self.focus = self.folder_picker_level().unwrap_or(k);
                self.hold_path(k);
                let row = self.row_at(k, x, y);
                let open = self.path.get(k).copied();
                let aimed = match (open, self.apex) {
                    (Some(_), Some(apex)) => aims_at(apex, point, self.menus[k + 1].pointer_rect()),
                    _ => false,
                };
                if aimed && row != open {
                    // On its way to the submenu: the row that opened it stays lit, and the row
                    // under the pointer counts only once the pointer rests on it.
                    self.menus[k].set_pointer_hover(open);
                    self.pending = Some(Pending {
                        level: k,
                        row,
                        due: now.checked_add(self.delay).unwrap_or(now),
                    });
                } else {
                    self.apex = Some(point);
                    self.menus[k].set_pointer_hover(row);
                    let branch = row.is_some_and(|r| self.opens(k, r));
                    if (row.is_some() && row == open) || (open.is_none() && !branch) {
                        self.pending = None;
                    } else {
                        self.schedule(k, row, now);
                    }
                }
            }
        }
        self.last = Some(point);
        picker_changed || before != self.lit()
    }

    /// Makes the change the pointer asked for if it is due at `now`: opens, closes or replaces
    /// a submenu. Returns true if what is drawn changed. Call it when the
    /// [`deadline`](Self::deadline) has come; earlier it does nothing.
    pub fn tick(&mut self, now: Instant) -> bool {
        let Some(p) = self.pending else {
            return false;
        };
        if now < p.due {
            return false;
        }
        self.pending = None;
        self.apply(p)
    }

    /// Makes the change `p` asked for, now. Returns true if what is drawn changed.
    fn apply(&mut self, p: Pending) -> bool {
        if p.level >= self.menus.len() {
            return false;
        }
        if p.row.is_some() && p.row == self.path.get(p.level).copied() {
            let menu = &mut self.menus[p.level];
            let before = menu.pointer_hover_fill_only();
            menu.set_pointer_hover(p.row);
            return before != menu.pointer_hover_fill_only();
        }
        let before = self.lit();
        self.close_after(p.level);
        self.menus[p.level].set_pointer_hover(p.row);
        if p.row.is_some_and(|r| self.open(p.level, r)) {
            // The submenu opened under a resting pointer: the aim starts from there.
            self.apex = self.last;
        }
        before != self.lit()
    }

    /// A click at `x`, `y` (on the button's release, or its press, as the application's other
    /// menus do). On a row that opens a submenu it opens it at once and is [`Outcome::Changed`]
    /// (or [`Outcome::Nothing`] when it is open already); on another enabled row it is
    /// [`Outcome::Chosen`]; on a disabled row, a separator or the padding it is
    /// [`Outcome::Nothing`]; outside every menu it is [`Outcome::Outside`]. A change the
    /// pointer asked for and that still waits is made first. A chosen item closes the submenus
    /// after its menu, for an application that keeps the cascade open (a check mark turned on).
    pub fn click(&mut self, x: f32, y: f32) -> Outcome<T> {
        self.by_key = false;
        if let Some(k) = self.folder_picker_level()
            && self.level_at(x, y) == Some(k)
        {
            let restored = self.cancel_wait();
            self.focus = k;
            let out = self.picker_click(k, x, y);
            return if restored && matches!(out, Outcome::Nothing) {
                Outcome::Changed
            } else {
                out
            };
        }
        let applied = self.pending.take().is_some_and(|p| self.apply(p));
        let nothing = if applied {
            Outcome::Changed
        } else {
            Outcome::Nothing
        };
        let Some(k) = self.level_at(x, y) else {
            return Outcome::Outside;
        };
        self.focus = self.folder_picker_level().unwrap_or(k);
        self.hold_path(k);
        if self.menus[k].picker.is_some() {
            return self.picker_click(k, x, y);
        }
        let Some(row) = self.row_at(k, x, y) else {
            return nothing;
        };
        if self.opens(k, row) {
            if self.path.get(k) == Some(&row) {
                return nothing;
            }
            self.menus[k].set_pointer_hover(Some(row));
            self.open(k, row);
            self.apex = Some((x, y));
            return Outcome::Changed;
        }
        self.close_after(k);
        self.menus[k].set_pointer_hover(Some(row));
        self.choose(k).map_or(Outcome::Nothing, Outcome::Chosen)
    }

    /// Chooses the lit row of the menu at `level`: its id, with a multi-check row's mark turned
    /// over ([`Menu::activate`]), and [`keeps_open`](Self::keeps_open) set for it. `None`, and
    /// `keeps_open` false, with no row lit or a disabled one.
    fn choose(&mut self, level: usize) -> Option<T> {
        let row = self.menus[level].hover;
        let chosen = self.menus[level].activate();
        self.keep_open = chosen.as_ref().is_some_and(|(_, keep)| *keep);
        if self.keep_open
            && let Some(row) = row
        {
            // The mark turned over in the open menu; the tree the menu was built from keeps it
            // too, so a submenu closed with Left and opened again shows it.
            let on = self.menus[level].items[row].checked;
            let mut nodes = &mut self.nodes;
            for &i in &self.path[..level] {
                nodes = match nodes.get_mut(i) {
                    Some(n) => &mut n.children,
                    None => return chosen.map(|(id, _)| id),
                };
            }
            if let Some(n) = nodes.get_mut(row) {
                n.item.set_checked_mark(on);
            }
        }
        chosen.map(|(id, _)| id)
    }

    /// Whether the item the last [`Outcome::Chosen`] named keeps the cascade open: it is a
    /// multi-check row ([`Item::multi_check`](crate::menu::Item::multi_check)), whose mark has
    /// turned over. The application leaves the cascade open then; for every other item, and
    /// before anything was chosen, it is false.
    pub fn keeps_open(&self) -> bool {
        self.keep_open
    }

    /// Opens the submenu of the lit row of the menu at `level`, if it has one, and gives it the
    /// keys with its first enabled row lit.
    fn enter(&mut self, level: usize) -> Option<Outcome<T>> {
        let row = self.menus[level].hover?;
        if !self.opens(level, row) {
            return None;
        }
        if self.path.get(level) != Some(&row) {
            self.open(level, row);
        }
        self.focus = level + 1;
        self.by_key = true;
        let sub = &mut self.menus[level + 1];
        if sub.hover.is_none() {
            sub.step(true);
        } else {
            sub.set_keyboard_hover(sub.hover);
        }
        Some(Outcome::Changed)
    }

    /// A key, for the menu that has the keys. Up, Down, Home and End move its highlight (and
    /// close its submenu); Right, Enter and Space open the lit row's submenu and move into it;
    /// Enter and Space on another row choose it; Left and Escape close the innermost submenu;
    /// Escape with none open is [`Outcome::Close`]; a letter is an access key
    /// ([`access_keys`](Self::access_keys)), which chooses its item or opens its submenu.
    /// Anything else is [`Outcome::Ignored`]. A key waits for nothing: a change the pointer
    /// asked for and that still waits is made first, so the key acts on what is lit, except
    /// that under [`keys_cancel_wait`](Self::keys_cancel_wait) Escape and Left drop it instead
    /// ([`cancel_wait`](Self::cancel_wait)), which puts the lit rows back on the open path.
    pub fn key(&mut self, key: &KeyName) -> Outcome<T> {
        self.key_typed(key, Mods::default(), None, false)
    }

    /// For an editor's context menu. Activation follows the current highlight even if a
    /// submenu is waiting to close, and shared access keys cycle until the user chooses.
    /// An activation key that finds nothing leaves the pending pointer action in place.
    pub(crate) fn context_key(&mut self, key: &KeyName) -> Outcome<T> {
        let level = self.focus;
        let outcome = match key {
            KeyName::Char(c) => {
                let matched = self.menus[level].cycle_access_key(*c);
                self.choose_access(level, matched)
            }
            KeyName::Enter | KeyName::Space => self.activate_highlight(level),
            _ => return self.key(key),
        };
        if matches!(outcome, Outcome::Changed | Outcome::Chosen(_)) {
            self.pending = None;
        }
        outcome
    }

    fn activate_highlight(&mut self, level: usize) -> Outcome<T> {
        match self.menus[level].hover {
            None => Outcome::Nothing,
            Some(_) => self
                .enter(level)
                .unwrap_or_else(|| self.choose(level).map_or(Outcome::Nothing, Outcome::Chosen)),
        }
    }

    /// Acts on an access key after its menu has moved the highlight.
    fn choose_access(&mut self, level: usize, matched: Option<AccessMatch<T>>) -> Outcome<T> {
        let Some(matched) = matched else {
            return Outcome::Ignored;
        };
        if self.path.get(level) != self.menus[level].hover.as_ref() {
            self.close_after(level);
        }
        match matched {
            AccessMatch::Unique(id) => self
                .enter(level)
                .unwrap_or_else(|| Outcome::Chosen(self.choose(level).unwrap_or(id))),
            AccessMatch::Highlighted => Outcome::Changed,
        }
    }

    /// [`key`](Self::key) for a cascade with a filtered level ([`Cascade::root_filter`],
    /// [`MarkedNode::with_filter`]): `mods` are the modifiers held, `typed` the text the key
    /// produced and `repeat` the event's repeat flag, as [`Menu::filter_key`] takes them. With
    /// no filtered level in the menu that has the keys this is `key`, whatever the extra
    /// arguments.
    ///
    /// In a filtered level the filter has the key first. Typing edits the query, narrows the
    /// rows of that level only and lets the lit row go (its submenu closes); Down lights the
    /// first match, Up and Down move among the matches, Up from the first returns to the
    /// field, and Enter in the field lights the first match and chooses it, or opens its
    /// submenu. Escape empties a query ([`Outcome::Changed`]) before it does what it does in
    /// any cascade (closes the innermost submenu, or is [`Outcome::Close`] in the root). Left
    /// moves the caret in a field that holds text; with the field empty, or a row lit, it is
    /// the cascade's Left. Right opens the lit row's submenu, as always. Letters never choose
    /// by access key in a filtered level, they are typed. When `typed` is `None` a letter key
    /// is taken as the text it names.
    /// A folder picker leaves a fresh Tab or Shift+Tab to the caller for focus traversal.
    /// Keep routing its repeats here even if the traversal closed the picker level.
    pub fn key_typed(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Outcome<T> {
        if !repeat {
            self.picker_tab_forwarded = false;
        } else if self.picker_tab_forwarded && picker::is_focus_tab(key, mods) {
            return Outcome::Nothing;
        }
        if self.picker_escape_closed && *key == KeyName::Escape {
            if repeat {
                return Outcome::Nothing;
            }
            self.picker_escape_closed = false;
        }
        if let Some(k) = self.folder_picker_level() {
            return self.picker_key_typed(k, key, mods, typed, repeat);
        }
        let closing = matches!(key, KeyName::Escape | KeyName::Left);
        if self.keys_cancel_wait && closing {
            self.cancel_wait();
        } else if let Some(p) = self.pending.take() {
            self.apply(p);
        }
        if let Some(k) = self.folder_picker_level() {
            if matches!(key, KeyName::Enter | KeyName::Space | KeyName::Right) {
                return Outcome::Changed;
            }
            return self.picker_key_typed(k, key, mods, typed, repeat);
        }
        let k = self.focus.min(self.menus.len() - 1);
        self.focus = k;
        if let Some(out) = self.filter_key(k, key, mods, typed, repeat) {
            return out;
        }
        match key {
            KeyName::Up | KeyName::Down => {
                self.close_after(k);
                self.menus[k].step(*key == KeyName::Down);
                Outcome::Changed
            }
            KeyName::Home | KeyName::End => {
                self.close_after(k);
                // From no highlight, a step forward lands on the first enabled row and a step
                // back on the last.
                self.menus[k].set_keyboard_hover(None);
                self.menus[k].step(*key == KeyName::Home);
                Outcome::Changed
            }
            KeyName::Right => self.enter(k).unwrap_or(Outcome::Ignored),
            KeyName::Enter | KeyName::Space => self.activate_highlight(k),
            KeyName::Left if self.keys_cancel_wait && self.menus.len() > 1 => {
                self.close_after(self.menus.len() - 2);
                self.hold_path(self.menus.len() - 1);
                Outcome::Changed
            }
            KeyName::Left if k > 0 => {
                self.close_after(k - 1);
                Outcome::Changed
            }
            KeyName::Escape if self.menus.len() > 1 => {
                self.close_after(self.menus.len() - 2);
                if self.keys_cancel_wait {
                    self.hold_path(self.menus.len() - 1);
                }
                Outcome::Changed
            }
            KeyName::Escape => Outcome::Close,
            KeyName::Char(c) => {
                let matched = self.menus[k].access_key(*c).map(AccessMatch::Unique);
                self.choose_access(k, matched)
            }
            _ => Outcome::Ignored,
        }
    }

    /// The wheel turned by `dy` logical px over `x`, `y`: scrolls the menu under the point
    /// ([`Menu::scroll_by`]); an ordinary submenu follows its row at the next placement.
    /// An open folder picker keeps its anchor until its placement area or scale changes.
    /// Returns true if a menu moved.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if !dy.is_finite() {
            return false;
        }
        match self.level_at(x, y) {
            Some(k) => self.menus[k].scroll_by(dy),
            None => false,
        }
    }

    /// The mouse on the scrollbar of a menu taller than its room: a press on it is the bar's, not
    /// a click. The calls forward to the menu under the point ([`Menu::bar_press`]), and to the
    /// menu that holds the thumb wherever the pointer is. Give them the events before
    /// [`pointer`](Self::pointer), [`click`](Self::click) and [`wheel`](Self::wheel): when the
    /// outcome is `over`, do not pass the event on. See [`menu`](crate::menu::Menu::bar_press).
    pub fn bar_press(&mut self, x: f32, y: f32, now: Instant) -> BarOutcome {
        match self.level_at(x, y) {
            Some(k) => self.menus[k].bar_press(x, y, now),
            None => BarOutcome::default(),
        }
    }

    /// The pointer moved: the held thumb follows it, else the bar under it is hovered and the
    /// bars of the other menus are not. `over` while a bar has the pointer.
    pub fn bar_pointer(&mut self, x: f32, y: f32) -> BarOutcome {
        let held = self.menus.iter().position(Menu::bar_held);
        let under = held.or_else(|| self.level_at(x, y));
        let mut out = BarOutcome::default();
        for k in 0..self.menus.len() {
            if Some(k) == under {
                out = self.menus[k].bar_pointer(x, y);
            } else {
                out.changed |= self.menus[k].bar_leave();
            }
        }
        out
    }

    /// The left button went up: lets go of the thumb or track held, `over` if one was.
    pub fn bar_release(&mut self, x: f32, y: f32) -> BarOutcome {
        let mut out = BarOutcome::default();
        for menu in &mut self.menus {
            let o = menu.bar_release(x, y);
            out.over |= o.over;
            out.changed |= o.changed;
            out.scrolled |= o.scrolled;
        }
        out
    }

    /// Lets go of every bar press, for a window that lost the mouse in the middle of a drag
    /// (winit sends no release then). The menus stay where they are. True if something was held.
    pub fn bar_cancel(&mut self) -> bool {
        self.menus
            .iter_mut()
            .fold(false, |had, menu| menu.bar_cancel() | had)
    }

    /// The pointer left every menu: no bar is hovered. A held thumb stays held.
    pub fn bar_leave(&mut self) -> bool {
        self.menus
            .iter_mut()
            .fold(false, |had, menu| menu.bar_leave() | had)
    }

    /// When a held track pages again, or `None`: wake then and call [`bar_tick`](Self::bar_tick).
    pub fn bar_deadline(&self) -> Option<Instant> {
        self.menus.iter().filter_map(Menu::bar_deadline).min()
    }

    /// Pages the held track again if its repeat is due at `now`.
    pub fn bar_tick(&mut self, now: Instant) -> BarOutcome {
        let mut out = BarOutcome::default();
        for menu in &mut self.menus {
            let o = menu.bar_tick(now);
            out.over |= o.over;
            out.changed |= o.changed;
            out.scrolled |= o.scrolled;
        }
        out
    }

    /// Places every open menu inside `area`: the root by its anchor, each submenu beside the
    /// row that opened it (kept within its menu when that row is scrolled out of view), and to
    /// the left when the menu before it went to the left. An open folder picker keeps its
    /// initial anchor until its placement area or scale changes. Called by the draws; call it
    /// before to know the menus' rectangles.
    pub fn place_in(&mut self, p: &mut Painter, area: Rect) {
        self.menus[0].place_in(p, area);
        for k in 1..self.menus.len() {
            let space = (area, p.scale);
            let anchor_changed = self.menus[k]
                .picker
                .as_mut()
                .is_none_or(|picker| picker.anchor_space.replace(space) != Some(space));
            if anchor_changed {
                let parent = &self.menus[k - 1];
                let outer = parent.rect();
                let row = parent.row_rect(self.path[k - 1]);
                let y = row.y.min(outer.bottom() - row.h).max(outer.y);
                let item = Rect::new(outer.x, y, outer.w, row.h);
                let leftward = parent.opened_left();
                self.menus[k].set_around(Around::Beside(item, leftward));
            }
            self.menus[k].place_in(p, area);
        }
    }

    /// Everything the open menus draw, their shadows included: 18 px round them all for the
    /// toolkit's shadow, and as far as each soft shadow reaches.
    fn bounds(&self) -> Rect {
        let mut r = self.menus[0].rect();
        for m in &self.menus[1..] {
            r = union(r, m.rect());
        }
        let mut r = r.inset(-18.0);
        for m in &self.menus {
            if m.look().shadow && m.look().soft_shadow {
                r = union(r, m.shadow_bounds());
            }
        }
        r
    }

    fn drop(&self) -> f32 {
        if self.menus[0].opened_above() {
            MENU_DROP
        } else {
            -MENU_DROP
        }
    }

    /// Places the menus inside `area` and draws them, each over the one before.
    pub fn draw_in(&mut self, p: &mut Painter, pal: &Palette, area: Rect) {
        self.draw_in_with(p, pal, area, None, |_, _| {});
    }

    /// [`draw_in`](Self::draw_in) with `after_root` run once the root menu is drawn and before
    /// any submenu is: what belongs to the root and must lie under its submenus, the tab of a
    /// root joined to its control. `tab` is where that is drawn, for the frosted submenus
    /// over it.
    pub(crate) fn draw_in_with(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        tab: Option<Rect>,
        after_root: impl FnOnce(&mut Painter, &Menu<T>),
    ) {
        self.place_in(p, area);
        let mut after_root = Some(after_root);
        for level in 0..self.menus.len() {
            glass::under(p, &mut self.menus, level, tab);
            self.menus[level].draw_in(p, pal, area);
            if let Some(after) = after_root.take() {
                after(p, &self.menus[level]);
            }
        }
    }

    /// Draws the whole cascade as it opens or closes, `t` from 0 (gone) to 1 (there): faded and
    /// moved as one, the way [`Menu::draw_in_presence`] draws a menu. At 1 this is
    /// [`draw_in`](Self::draw_in), pixel for pixel.
    pub fn draw_in_presence(&mut self, p: &mut Painter, pal: &Palette, area: Rect, t: f32) {
        self.place_in(p, area);
        let (bounds, drop) = (self.bounds(), self.drop());
        let menus = &mut self.menus;
        pop(p, bounds, t, (0.0, drop), |p| {
            for level in 0..menus.len() {
                glass::under(p, menus, level, None);
                menus[level].draw_in(p, pal, area);
            }
        });
    }

    /// Everything [`draw_in_presence`](Self::draw_in_presence) and
    /// [`draw_animated`](Self::draw_animated) touch at any `t`, as last placed: every open menu,
    /// their shadows, the drop, a submenu's slide and a device pixel round them
    /// ([`crate::anim::pop_bounds`]). The damage to mark while the cascade opens or closes, and
    /// on the frame after it closed.
    pub fn presence_bounds(&self) -> Rect {
        let mut r = crate::anim::pop_bounds(self.bounds(), (0.0, self.drop()));
        for menu in &self.menus[1..] {
            let dx = if menu.opened_left() {
                MENU_DROP
            } else {
                -MENU_DROP
            };
            let b = crate::anim::pop_bounds(menu.shadow_bounds(), (dx, 0.0));
            r = union(r, b);
        }
        r
    }

    /// [`draw_in_presence`](Self::draw_in_presence), with each submenu entering on its own as
    /// it opens: it fades in and slides [`MENU_DROP`] px out from its menu, by
    /// [`fluent::ENTER`], asked of `anim` under `id` and the submenu's path. A submenu that
    /// closes goes at once. Once every entrance has played this is `draw_in_presence`, pixel for
    /// pixel; with reduced motion it always is.
    pub fn draw_animated(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        t: f32,
        anim: &mut Animator,
        id: impl AsId,
    ) {
        self.place_in(p, area);
        let id = id.as_id();
        let shown: Vec<f32> = (1..self.menus.len())
            .map(|k| anim.presence(id.with(&self.path[..k]), true, fluent::ENTER, fluent::EXIT))
            .collect();
        let (bounds, drop) = (self.bounds(), self.drop());
        let menus = &mut self.menus;
        pop(p, bounds, t, (0.0, drop), |p| {
            for k in 0..menus.len() {
                // Read where the submenu comes to rest, outside its own slide.
                glass::under(p, menus, k, None);
                let menu = &mut menus[k];
                if k == 0 {
                    menu.draw_in(p, pal, area);
                    continue;
                }
                let dx = if menu.opened_left() {
                    MENU_DROP
                } else {
                    -MENU_DROP
                };
                let b = menu.shadow_bounds();
                pop(p, b, shown[k - 1], (dx, 0.0), |p| {
                    menu.draw_in(p, pal, area)
                });
            }
        });
    }
}

/// The smallest rectangle holding `a` and `b`.
fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

#[cfg(test)]
#[path = "submenu_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "submenu_rich_tests.rs"]
mod rich_tests;

#[cfg(test)]
#[path = "submenu_place_tests.rs"]
mod place_tests;
