//! One row of rich, selectable text: [`RichView`], the model behind a transcript row in a chat
//! or an AI panel. The row is made of pieces the caller lays out itself (paragraphs shaped with
//! parley, the lines of a code block, the cells of a table, buttons), and this model makes them
//! one thing to select, copy, click and scroll.
//!
//! # What the caller does
//!
//! Each frame the caller shapes its pieces (the text of a paragraph, with the colours and
//! decorations it wants, at device size: `size * scale`, as
//! [`Painter::rich_text`](crate::gfx::Painter::rich_text) expects) and gives the view a
//! [`Flow`]: the [`Piece`]s in reading order, each with its key, its rectangle and the links in
//! it, and the [`Scroller`]s some of them sit in. It passes every event of the pointer and the
//! keyboard to the view, with the flow of that frame, and acts on the [`Outcome`]: puts text on
//! the clipboard, opens a link, presses a button, draws again. Nothing here reads the clipboard,
//! a clock or a window, opens a link, or knows whether a link is safe to open.
//!
//! The view keeps no text and no layout: only keys and byte offsets (the selection), which
//! scroller is scrolled how far, and what is pressed, hovered and focused. So the text of a
//! piece may grow between frames, as a streamed reply does, and the selection stays on it; and a
//! selection whose piece is not in the flow any more is dropped. A byte offset that is past the
//! end of its piece's text, or inside a char, is read as the nearest char boundary before it.
//!
//! # Selection
//!
//! The ends of a selection are a piece's key and a byte in it. One click puts the caret at the
//! nearest character edge of the piece under the pointer, two select a word, three the line
//! between line breaks, and Shift extends from the anchor. A drag after a multiple click extends
//! by whole words or logical lines. A drag runs from the press to the
//! piece under the pointer, or to the nearest one when the pointer is between pieces (nearest by
//! the vertical gap, then the horizontal gap), so a drag past the last line lands on the last
//! piece. The pieces between the two ends in the flow's order are selected whole.
//! **Pieces side by side** (the cells of a table) are therefore
//! chosen by the pointer and not by the line they share, which the one-paragraph model of
//! [`SelectableText`] cannot do. A selection does not cross from one scroller to another, or in
//! or out of one, unless [`select_across`](RichView::select_across) is on; a drag started in a
//! scroller stays among its pieces.
//!
//! Ctrl+C answers [`Outcome::Copy`] with the selected parts of the pieces joined with `"\n"`, a
//! piece with no selected text between two others giving an empty line. Ctrl+A selects every
//! text piece of the scroller the selection is in, or of the top level when nothing is
//! selected. The arrow keys are not used: a transcript scrolls with them.
//!
//! # Links and controls
//!
//! A link ([`Span`]) is hit anywhere its text is, on every line it wraps over. A press on one
//! arms it for a single click without Shift, and still places the caret; movement of at most four
//! logical pixels remains a click, and further movement begins a selection drag. A release answers
//! [`Outcome::Activated`]: the click-or-drag rule of [`propgrid`](crate::propgrid). A press on an
//! enabled control (a piece made with [`Piece::control`]) arms it, leaves the selection alone and
//! starts no drag; a release on it activates. A press on either focuses it, and
//! [`cancel`](RichView::cancel) drops a press whose release will never come.
//!
//! **Tab is the caller's.** [`targets`](RichView::targets) lists the links and controls in
//! reading order with where they are, the caller gives them to its own focus order, and says
//! which one has the keyboard with [`set_focused`](RichView::set_focused); Enter and Space then
//! activate it.
//!
//! # Scrolling
//!
//! A [`Scroller`] scrolls across (a code block, a table) or down (details capped in height).
//! Each is scrolled by the wheel ([`wheel`](RichView::wheel)), which takes what the scroller can
//! use and gives back the rest, so a row inside a scrolling transcript scrolls it when its own
//! scrollers cannot. The point of every press and drag is in the flow's coordinates, and the
//! scroll offset is added where a piece sits in a scroller. Reads clamp it to the current range
//! without changing the view. Call [`relayout`](RichView::relayout) when its size or extent
//! changes to persist that clamp; input events also reconcile it.
//!
//! An overflowing scroller has a bar ([`scroll::BarPointer`](crate::scroll::BarPointer): a
//! thumb that is dragged, a track that pages and repeats while held). The band the bar stands in
//! belongs to the bar and not to the text under it, so a press there never places a caret. One
//! pointer holds one bar at a time, so the view keeps one `BarPointer` and the id of the scroller
//! it is on, and gives it a viewport built for that call from the scroller's rectangle, extent
//! and offset. A drag that started in a scroller and goes past its window along its axis scrolls
//! it, a step every 16 ms while the pointer stays out (the text field's rule), and extends the
//! selection as it goes. The view arms one timer for both: [`deadline`](RichView::deadline) is
//! the earlier of the two, and [`tick`](RichView::tick) does what is due.
//!
//! # Drawing
//!
//! [`draw`] paints the row from the same flow: for each piece the selection behind the text, the
//! text ([`Painter::rich_text`](crate::gfx::Painter::rich_text)), its underlines and strikes
//! ([`richtext::draw_decorations`](crate::richtext::draw_decorations)), and a one-pixel underline
//! under a hovered link whose text has none; then the focus rings (when the [`Look`] asks for
//! them), the controls made with [`Piece::button`] and each bar. A piece in a scroller is clipped
//! to its window. Drawing changes nothing and keeps nothing.
//!
//! Deliberately not here: the Tab order, opening an address or deciding whether it is safe, the
//! approval guard of a command, the clipboard, a caret and the arrow keys, the highlight of
//! right-to-left text beyond what a line's one rectangle gives, the UI Automation text pattern,
//! a tint while a link is pressed (the colour is in the layout the caller shaped), and
//! announcing a new message (that is the window's announcement, not this view's).

mod draw;
mod flow;
#[cfg(feature = "host")]
mod hosted;
mod outcome;
mod scrolling;

pub use draw::{Look, draw};
pub use flow::{Axis, BAR_BAND, Flow, Piece, Scroller, Span};
pub use outcome::{Outcome, Target, TargetAt, Wheeled};

use self::flow::{Geo, union};
use super::{bounds, content_end, edge_table, logical_line, offset_in_line, word_at};
use crate::controls::button;
use crate::cursor::Cursor;
use crate::gfx::{Line, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Item;
use crate::scroll::BarPointer;
use crate::viewport::wheel_delta;
use std::ops::Range;
use std::time::Instant;

/// The name of the timer a hosted view sets for its own deadlines (edge scrolling while a drag
/// is held past the window of a scroller, the repeat of a held bar). Give each view of a window
/// its own with [`RichView::timer_name`] only when two of them may hold a drag at once: a view
/// that did not set the timer neither cancels it nor answers to it.
pub const RICH_TIMER: &str = "mdshared-ui.seltext.rich";

/// Whether the view's timer is set. It says nothing about what the view shows, so it never tells
/// two views apart (the view's `PartialEq` is how a host sees that an event changed something).
#[cfg(feature = "host")]
#[derive(Clone, Copy, Debug)]
struct Armed(bool);

#[cfg(feature = "host")]
impl PartialEq for Armed {
    fn eq(&self, _: &Armed) -> bool {
        true
    }
}

/// What the host timer needs after an event.
#[cfg(feature = "host")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Timer {
    /// Set it for this instant.
    Set(Instant),
    /// Cancel it: the last deadline went away.
    Cancel,
    /// Leave it.
    Keep,
}

/// An end of a selection: a piece's key and a byte of its text.
type End = (u64, usize);

/// A drag that is held, and the scroller it started in (the top level when `None`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    scroller: Option<u64>,
    /// Where the pointer was last seen, for the scrolling a drag past a scroller's edge does.
    at: (f32, f32),
    start: (f32, f32),
    clicks: u32,
}

/// The model of one row of rich, selectable text. See the [module](self) for what it does and
/// what the caller does.
///
/// It is plain state: clone it to compare before and after an event.
#[derive(Clone, Debug, PartialEq)]
pub struct RichView {
    anchor: Option<End>,
    caret: Option<End>,
    /// The word or line two or three clicks selected, so a Shift+click extends from its far
    /// edge.
    unit: Option<(u64, Range<usize>)>,
    drag: Option<Drag>,
    /// The link or control a press is on, armed to activate on its release.
    arm: Option<Target>,
    hovered: Option<Target>,
    focused: Option<Target>,
    /// How far each scroller was scrolled, by id.
    offsets: Vec<(u64, f32)>,
    /// The pointer's part in the bars: one for the whole row, since a pointer holds one bar at a
    /// time, and the scroller whose bar it is on or holds.
    bar: BarPointer,
    bar_owner: Option<u64>,
    /// When a drag past a scroller's edge scrolls it again.
    edge: Option<Instant>,
    /// Whether this view set its host timer and has not been told it fired.
    #[cfg(feature = "host")]
    armed: Armed,
    across: bool,
    timer: &'static str,
}

impl Default for RichView {
    fn default() -> RichView {
        RichView::new()
    }
}

/// The byte `at` of `text` as a char boundary that lies in it: past the end is the end, inside a
/// char is the start of that char.
fn clamp_byte(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The index of the line of `lines` that `y` falls in: the first whose box ends below it, or
/// the last. `None` with no lines.
fn line_at_y(lines: &[Line], y: f32) -> Option<usize> {
    if lines.is_empty() {
        return None;
    }
    Some(
        lines
            .iter()
            .position(|l| y < l.y + l.height)
            .unwrap_or(lines.len() - 1),
    )
}

/// The caret edge nearest `(x, y)` of a piece, in the piece's own coordinates.
fn hit(lines: &[Line], text: &str, x: f32, y: f32) -> usize {
    line_at_y(lines, y).map_or(0, |i| offset_in_line(&lines[i], text, x))
}

/// The start of the cluster under `(x, y)`: the one whose stops span `x` on the line at `y`, or
/// the nearest when none does, never a line break (as the single paragraph does for two and
/// three clicks).
fn char_at(lines: &[Line], text: &str, x: f32, y: f32) -> usize {
    let Some(i) = line_at_y(lines, y) else {
        return 0;
    };
    let line = &lines[i];
    let limit = content_end(text, line.range.clone());
    let edges: Vec<(usize, f32)> = bounds(line, text)
        .filter(|&(i, b)| line.edges[i] && b <= limit)
        .map(|(i, b)| (b, line.stops[i]))
        .collect();
    if edges.len() < 2 {
        return line.range.start;
    }
    let x = if x.is_nan() { 0.0 } else { x };
    let mut best = (edges[0].0, f32::INFINITY);
    for w in edges.windows(2) {
        let ((a, xa), (_, xb)) = (w[0], w[1]);
        let (lo, hi) = (xa.min(xb), xa.max(xb));
        if lo <= x && x < hi {
            return a;
        }
        let d = (x - (lo + hi) / 2.0).abs();
        if d < best.1 {
            best = (a, d);
        }
    }
    best.0
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for RichView {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl RichView {
    /// A view with nothing selected, pressed or scrolled, that keeps a selection inside the
    /// scroller it started in and sets its timer under [`RICH_TIMER`].
    pub fn new() -> RichView {
        RichView {
            anchor: None,
            caret: None,
            unit: None,
            drag: None,
            arm: None,
            hovered: None,
            focused: None,
            offsets: Vec::new(),
            bar: BarPointer::new(),
            bar_owner: None,
            edge: None,
            #[cfg(feature = "host")]
            armed: Armed(false),
            across: false,
            timer: RICH_TIMER,
        }
    }

    /// Whether a selection may run from one scroller into another, or in and out of one. Off by
    /// default: the pieces of a code block are selected among themselves, and a drag that
    /// started in one stays there. With it on, a drag may end in any piece and Ctrl+A selects
    /// the whole flow.
    pub fn select_across(mut self, on: bool) -> RichView {
        self.across = on;
        self
    }

    /// The name of the timer a hosted view sets, [`RICH_TIMER`] unless changed.
    pub fn timer_name(mut self, name: &'static str) -> RichView {
        self.timer = name;
        self
    }

    /// The name of the timer this view sets.
    pub fn timer(&self) -> &'static str {
        self.timer
    }

    fn geo<'v, 'a>(&'v self, flow: &'v Flow<'a>) -> Geo<'v, 'a> {
        Geo {
            flow,
            offsets: &self.offsets,
        }
    }

    // ---- questions ------------------------------------------------------------------------

    /// Whether anything is selected, by the ends as they were set: a selection whose piece has
    /// since lost its text may come out empty from [`selected_text`](Self::selected_text).
    pub fn has_selection(&self) -> bool {
        self.anchor.is_some() && self.anchor != self.caret
    }

    /// The two ends of the selection, ordered by their place in the flow and not by key, each a
    /// piece's key and a byte of its text held to a char boundary. `None` when nothing is
    /// selected, or an end's piece is not in the flow.
    pub fn selection(&self, flow: &Flow) -> Option<(End, End)> {
        let ((i, a), (j, b)) = self.ordered(flow)?;
        (i != j || a != b).then(|| ((flow.pieces[i].key, a), (flow.pieces[j].key, b)))
    }

    /// The ends of the selection as (piece index, byte), the earlier first.
    fn ordered(&self, flow: &Flow) -> Option<((usize, usize), (usize, usize))> {
        let end = |e: End| {
            let i = flow.index_of(e.0)?;
            let piece = &flow.pieces[i];
            piece.is_text().then(|| (i, clamp_byte(piece.str(), e.1)))
        };
        let (a, b) = (end(self.anchor?)?, end(self.caret?)?);
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// The selected text: the selected part of each text piece between the ends, joined with
    /// `"\n"`. The empty string when nothing is selected. Pieces in other scrollers than the
    /// first end's are left out unless [`select_across`](Self::select_across) is on.
    pub fn selected_text(&self, flow: &Flow) -> String {
        let parts: Vec<&str> = self
            .parts(flow)
            .into_iter()
            .map(|(i, r)| flow.pieces[i].str().get(r).unwrap_or(""))
            .collect();
        parts.join(
            "
",
        )
    }

    /// The selected part of each text piece the selection covers, by the piece's index in the
    /// flow, in reading order: what a copy joins and what the drawing highlights. A piece
    /// between the ends that is empty is listed with an empty range; pieces of another scroller
    /// than the first end's are left out unless [`select_across`](Self::select_across) is on.
    pub(super) fn parts(&self, flow: &Flow) -> Vec<(usize, Range<usize>)> {
        let Some(((i, a), (j, b))) = self.ordered(flow) else {
            return Vec::new();
        };
        if i == j && a == b {
            return Vec::new();
        }
        let home = flow.pieces[i].scroller;
        let mut parts = Vec::new();
        for (k, piece) in flow.pieces.iter().enumerate().take(j + 1).skip(i) {
            if !piece.is_text() || !(self.across || piece.scroller == home) {
                continue;
            }
            let from = if k == i { a } else { 0 };
            let to = if k == j { b } else { piece.str().len() };
            parts.push((k, from..to));
        }
        parts
    }

    /// Selects every text piece of the scroller the selection is in, or of the top level when
    /// nothing is selected; with [`select_across`](Self::select_across) on, every text piece of
    /// the flow. Returns whether there was a text piece to select.
    pub fn select_all(&mut self, flow: &Flow) -> bool {
        if !flow.usable() {
            return false;
        }
        let home = self
            .ordered(flow)
            .and_then(|((i, _), _)| flow.pieces[i].scroller);
        let mut mine = flow
            .pieces
            .iter()
            .filter(|p| p.is_text() && (self.across || p.scroller == home));
        let (Some(first), last) = (mine.next(), mine.next_back()) else {
            return false;
        };
        let last = last.unwrap_or(first);
        self.anchor = Some((first.key, 0));
        self.caret = Some((last.key, last.str().len()));
        self.unit = None;
        true
    }

    /// Drops the selection.
    pub fn clear_selection(&mut self) {
        self.anchor = None;
        self.caret = None;
        self.unit = None;
        self.drag = None;
    }

    /// The link or control under the pointer as of the last move, if any.
    pub fn hovered(&self) -> Option<Target> {
        self.hovered
    }

    /// The target the caller says has the keyboard.
    pub fn focused(&self) -> Option<Target> {
        self.focused
    }

    /// Says which target has the keyboard, or `None` for none. Enter and Space activate it.
    pub fn set_focused(&mut self, target: Option<Target>) {
        self.focused = target;
    }

    /// The saved offset of scroller `id`, as last set, moved or reconciled by
    /// [`relayout`](Self::relayout) or an input event. Drawing and hit testing clamp this value
    /// to the current flow without changing the saved value.
    pub fn offset(&self, scroller: u64) -> f32 {
        self.offsets
            .iter()
            .find(|(id, _)| *id == scroller)
            .map_or(0.0, |(_, o)| *o)
    }

    /// Scrolls the scroller `id` to `to` px. A negative number is the start, a number that is not
    /// a number changes nothing; a number past the end is held to it when the flow is read.
    pub fn set_offset(&mut self, scroller: u64, to: f32) {
        if to.is_nan() {
            return;
        }
        let to = to.max(0.0);
        match self.offsets.iter_mut().find(|(id, _)| *id == scroller) {
            Some((_, o)) => *o = to,
            None => self.offsets.push((scroller, to)),
        }
    }

    /// The links and controls of the flow in reading order: what the caller's focus order
    /// holds. A disabled control and a link with no place are not listed.
    pub fn targets(&self, flow: &Flow) -> Vec<TargetAt> {
        let mut out = Vec::new();
        if !flow.usable() {
            return out;
        }
        let geo = self.geo(flow);
        for (i, piece) in flow.pieces.iter().enumerate() {
            let Some(placed) = geo.placed(i) else {
                continue;
            };
            if !piece.is_text() {
                if !piece.enabled {
                    continue;
                }
                let at = Rect::new(placed.origin.0, placed.origin.1, piece.rect.w, piece.rect.h);
                out.push(TargetAt {
                    target: Target::Control { piece: piece.key },
                    rects: placed.visible.into_iter().collect(),
                    bounds: placed.visible.unwrap_or(at),
                });
                continue;
            }
            for span in piece.valid_spans() {
                let rects = geo.link_rects(i, &span.range);
                let Some(bounds) =
                    union(&rects).or_else(|| union(&geo.link_rects_uncut(i, &span.range)))
                else {
                    continue;
                };
                out.push(TargetAt {
                    target: Target::Link {
                        piece: piece.key,
                        id: span.id,
                    },
                    rects,
                    bounds,
                });
            }
        }
        out
    }

    /// The link or enabled control at `(x, y)`.
    fn target_at(&self, flow: &Flow, x: f32, y: f32) -> Option<Target> {
        let geo = self.geo(flow);
        let i = geo.piece_at(x, y)?;
        let piece = &flow.pieces[i];
        if !piece.is_text() {
            return piece
                .enabled
                .then_some(Target::Control { piece: piece.key });
        }
        piece
            .valid_spans()
            .into_iter()
            .find(|s| geo.link_rects(i, &s.range).iter().any(|r| r.contains(x, y)))
            .map(|s| Target::Link {
                piece: piece.key,
                id: s.id,
            })
    }

    /// Whether `target` is still in the flow, and enabled if a control.
    fn alive(&self, flow: &Flow, target: Target) -> bool {
        flow.index_of(target.piece()).is_some_and(|i| {
            let piece = &flow.pieces[i];
            match target {
                Target::Control { .. } => !piece.is_text() && piece.enabled,
                Target::Link { id, .. } => piece.valid_spans().iter().any(|s| s.id == id),
            }
        })
    }

    /// The cursor to show at `(x, y)`: the hand over a link, the arrow over a control, the text
    /// cursor over text and `None` where the view has no opinion (the caller's own cursor).
    pub fn cursor_at(&self, flow: &Flow, x: f32, y: f32) -> Option<Cursor> {
        if !flow.usable() || !x.is_finite() || !y.is_finite() {
            return None;
        }
        if self.bar_hit(flow, x, y).is_some() {
            return Some(Cursor::Default);
        }
        let geo = self.geo(flow);
        let i = geo.piece_at(x, y)?;
        match self.target_at(flow, x, y) {
            Some(Target::Link { .. }) => Some(Cursor::Hand),
            Some(Target::Control { .. }) => Some(Cursor::Default),
            None if flow.pieces[i].is_text() => Some(Cursor::Text),
            None => Some(Cursor::Default),
        }
    }

    /// The items of a context menu for the row: Copy, disabled while nothing is selected, and
    /// Select all, disabled while the flow has no text. Their ids are the
    /// [`Action`](super::Action)s to carry out, as for [`SelectableText::context_menu_items`](super::SelectableText::context_menu_items);
    /// Select all is [`select_all`](Self::select_all).
    ///
    /// Unlike a single paragraph's menu this takes the flow, because the text to copy is in the
    /// pieces and not in the model.
    pub fn context_menu_items(&self, flow: &Flow) -> Vec<Item<super::Action>> {
        let text = self.selected_text(flow);
        vec![
            Item::new(super::Action::Copy(text.clone()), "Copy")
                .hint("Ctrl+C")
                .enabled(!text.is_empty()),
            Item::new(super::Action::SelectAll, "Select all")
                .hint("Ctrl+A")
                .enabled(
                    flow.pieces
                        .iter()
                        .any(|p| p.is_text() && !p.str().is_empty()),
                ),
        ]
    }

    // ---- events ---------------------------------------------------------------------------

    /// Clamps saved scroller offsets to this flow and drops what it no longer has: a selection
    /// whose piece is gone, or an arm on a link that is not there.
    fn sync(&mut self, flow: &Flow) {
        for (id, offset) in &mut self.offsets {
            if let Some(scroller) = flow.scrollers.iter().find(|sc| sc.id == *id) {
                *offset = offset.min(scroller.max_offset());
            }
        }
        if self.anchor.is_some() && self.ordered(flow).is_none() {
            self.clear_selection();
        }
        if let Some((key, _)) = &self.unit
            && flow.index_of(*key).is_none()
        {
            self.unit = None;
        }
        if let Some(t) = self.arm
            && !self.alive(flow, t)
        {
            self.arm = None;
        }
    }

    /// Persists the offsets clamped to this layout's scroller sizes and content extents.
    /// Drawing and hit testing use clamped values without changing this view. Call this on
    /// relayout to keep them if content grows again. Events also reconcile the offsets. A
    /// missing scroller retains its offset so it can return later.
    pub fn relayout(&mut self, flow: &Flow) {
        self.sync(flow);
    }

    /// A press of the main button at `(x, y)` in the flow's coordinates. `clicks` counts the
    /// presses of a multiple click (1, 2, 3 or more); `now` is the clock for what a press may
    /// start that has a deadline (the repeat of a held bar, the scrolling of a drag past a
    /// scroller's edge), which the next pull request fills in. See the [module](self) for what a
    /// press on text, a link and a control does. A press on no piece drops the selection.
    pub fn press(
        &mut self,
        flow: &Flow,
        x: f32,
        y: f32,
        mods: Mods,
        clicks: u32,
        now: Instant,
    ) -> Outcome {
        self.drag = None;
        self.arm = None;
        self.edge = None;
        if !flow.usable() || !x.is_finite() || !y.is_finite() {
            return Outcome::Unused;
        }
        self.sync(flow);
        if let Some(outcome) = self.bar_press(flow, x, y, now) {
            return outcome;
        }
        let (found, placed) = {
            let geo = self.geo(flow);
            let found = geo.piece_at(x, y);
            (found, found.and_then(|i| geo.placed(i)))
        };
        let Some(i) = found else {
            let had = self.has_selection();
            self.clear_selection();
            return if had {
                Outcome::Redraw
            } else {
                Outcome::Unused
            };
        };
        let piece = &flow.pieces[i];
        let Some((_, text)) = piece.text_of() else {
            // A control: armed, never a selection or a drag.
            if !piece.enabled {
                return Outcome::Taken;
            }
            let target = Target::Control { piece: piece.key };
            self.arm = Some(target);
            self.focused = Some(target);
            return Outcome::Redraw;
        };
        let link = self.target_at(flow, x, y);
        if let Some(t) = link {
            self.focused = Some(t);
            if clicks <= 1 && !mods.shift {
                self.arm = Some(t);
            }
        }
        let origin = placed.map_or((0.0, 0.0), |p| p.origin);
        let lines = piece.lines(flow.scale);
        let (lx, ly) = (x - origin.0, y - origin.1);
        if clicks >= 2 {
            let at = char_at(&lines, text, lx, ly);
            let unit = if clicks >= 3 {
                logical_line(text, at)
            } else {
                word_at(text, at, &edge_table(&lines, text))
            };
            self.anchor = Some((piece.key, unit.start));
            self.caret = Some((piece.key, unit.end));
            self.unit = Some((piece.key, unit));
            self.drag = Some(Drag {
                scroller: piece.scroller,
                at: (x, y),
                start: (x, y),
                clicks,
            });
            return Outcome::Redraw;
        }
        let at = hit(&lines, text, lx, ly);
        let home = self
            .ordered(flow)
            .and_then(|((a, _), _)| flow.pieces.get(a))
            .map(|p| p.scroller);
        let extends = mods.shift
            && self.anchor.is_some()
            && (self.across || home.is_none_or(|h| h == piece.scroller))
            && self.ordered(flow).is_some();
        if extends {
            self.extend_to(flow, i, at);
        } else {
            self.anchor = Some((piece.key, at));
            self.caret = Some((piece.key, at));
            self.unit = None;
        }
        self.drag = Some(Drag {
            scroller: piece.scroller,
            at: (x, y),
            start: (x, y),
            clicks: 1,
        });
        Outcome::Redraw
    }

    /// Moves the caret to byte `at` of piece `i`, keeping the anchor, or, with a word or a line
    /// two or three clicks selected, keeping that selected.
    fn extend_to(&mut self, flow: &Flow, i: usize, at: usize) {
        let key = flow.pieces[i].key;
        self.caret = Some((key, at));
        let Some((ukey, range)) = self.unit.clone() else {
            return;
        };
        let Some(u) = flow.index_of(ukey) else {
            return;
        };
        let text = flow.pieces[u].str();
        let (from, to) = (
            (u, clamp_byte(text, range.start)),
            (u, clamp_byte(text, range.end)),
        );
        let pos = (i, at);
        if pos < from {
            self.anchor = Some((ukey, to.1));
        } else if pos > to {
            self.anchor = Some((ukey, from.1));
        } else {
            self.anchor = Some((ukey, from.1));
            self.caret = Some((ukey, to.1));
        }
    }

    /// The text piece a drag at `(x, y)` lands in: the one that shows there, else the nearest by
    /// the vertical gap and then the horizontal gap, among the pieces of the drag's scroller
    /// (all of them with [`select_across`](Self::select_across)).
    fn drag_piece(&self, flow: &Flow, drag: Drag, x: f32, y: f32) -> Option<usize> {
        let geo = self.geo(flow);
        let mut best: Option<(usize, (f32, f32))> = None;
        for (i, piece) in flow.pieces.iter().enumerate() {
            if !piece.is_text() || !(self.across || piece.scroller == drag.scroller) {
                continue;
            }
            let Some(r) = geo.placed(i).and_then(|p| p.visible) else {
                continue;
            };
            let gap = (
                (r.y - y).max(y - r.bottom()).max(0.0),
                (r.x - x).max(x - r.right()).max(0.0),
            );
            if best.is_none_or(|(_, g)| gap < g) {
                best = Some((i, gap));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The pointer moved to `(x, y)`: it updates the hovered link or control, extends a held
    /// drag, and drops an armed link after the pointer moves more than four logical pixels.
    pub fn pointer_move(&mut self, flow: &Flow, x: f32, y: f32, now: Instant) -> Outcome {
        if !flow.usable() || !x.is_finite() || !y.is_finite() {
            return Outcome::Unused;
        }
        self.sync(flow);
        let before = self.moved_state();
        if let Some(outcome) = self.bar_move(flow, x, y) {
            return outcome;
        }
        self.hovered = self.target_at(flow, x, y);
        if let Some(drag) = self.drag {
            if matches!(self.arm, Some(Target::Link { .. }))
                && (x - drag.start.0).hypot(y - drag.start.1) <= 4.0
            {
                return if before != self.moved_state() {
                    Outcome::Redraw
                } else {
                    Outcome::Taken
                };
            }
            if matches!(self.arm, Some(Target::Link { .. })) {
                self.arm = None;
            }
            self.extend_drag(flow, drag.scroller, x, y);
            let previous = self.edge_side(flow, drag);
            let drag = Drag { at: (x, y), ..drag };
            self.drag = Some(drag);
            let side = self.edge_side(flow, drag);
            if side == 0 {
                self.edge = None;
            } else if side != previous || self.edge.is_none_or(|due| now >= due) {
                self.edge_step(flow, now);
            }
        }
        if let Some(t @ Target::Link { .. }) = self.arm
            && (self.has_selection() || self.target_at(flow, x, y) != Some(t))
        {
            self.arm = None;
        }
        if before != self.moved_state() {
            Outcome::Redraw
        } else if self.drag.is_some() || self.arm.is_some() {
            Outcome::Taken
        } else {
            Outcome::Unused
        }
    }

    /// What a move can change, to tell whether to draw again.
    #[allow(clippy::type_complexity)] // a tuple compared with itself, nothing more
    fn moved_state(
        &self,
    ) -> (
        Option<Target>,
        Option<Target>,
        Option<End>,
        Option<End>,
        Vec<(u64, f32)>,
        (bool, bool),
    ) {
        (
            self.hovered,
            self.arm,
            self.anchor,
            self.caret,
            self.offsets.clone(),
            self.bar.active(),
        )
    }

    /// Extends the selection of a held drag to the piece at `(x, y)`.
    fn extend_drag(&mut self, flow: &Flow, scroller: Option<u64>, x: f32, y: f32) {
        let Some(i) = self.drag_piece(
            flow,
            Drag {
                scroller,
                at: (x, y),
                start: (x, y),
                clicks: 1,
            },
            x,
            y,
        ) else {
            return;
        };
        let origin = self.geo(flow).placed(i).map_or((0.0, 0.0), |p| p.origin);
        let piece = &flow.pieces[i];
        let lines = piece.lines(flow.scale);
        let lx = x - origin.0;
        let ly = y - origin.1;
        let clicks = self.drag.map_or(1, |d| d.clicks);
        let at = if clicks >= 2 {
            let at = char_at(&lines, piece.str(), lx, ly);
            let range = if clicks >= 3 {
                logical_line(piece.str(), at)
            } else {
                word_at(piece.str(), at, &edge_table(&lines, piece.str()))
            };
            let anchor = self
                .unit
                .as_ref()
                .and_then(|(key, r)| flow.index_of(*key).map(|j| (j, r.start)));
            if anchor.is_some_and(|a| (i, range.start) < a) {
                range.start
            } else {
                range.end
            }
        } else {
            hit(&lines, piece.str(), lx, ly)
        };
        self.extend_to(flow, i, at);
    }

    /// The main button went up at `(x, y)`: ends a drag, and activates an armed link within four
    /// logical pixels of its press when the press point still hits it in this flow, or an armed
    /// control when the pointer is still on it.
    pub fn release(&mut self, flow: &Flow, x: f32, y: f32) -> Outcome {
        let drag = self.drag.take();
        let held = drag.is_some();
        let arm = self.arm.take();
        self.edge = None;
        if !flow.usable() || !x.is_finite() || !y.is_finite() {
            self.bar.cancel();
            return Outcome::Unused;
        }
        self.sync(flow);
        if let Some(outcome) = self.bar_release(flow, x, y) {
            return outcome;
        }
        if let Some(t) = arm
            && self.alive(flow, t)
            && match t {
                Target::Link { .. } => drag.is_some_and(|d| {
                    (x - d.start.0).hypot(y - d.start.1) <= 4.0
                        && self.target_at(flow, d.start.0, d.start.1) == Some(t)
                }),
                Target::Control { .. } => self.target_at(flow, x, y) == Some(t),
            }
            && (matches!(t, Target::Control { .. }) || !self.has_selection())
        {
            self.focused = Some(t);
            return Outcome::Activated(t);
        }
        if held || arm.is_some() {
            Outcome::Taken
        } else {
            Outcome::Unused
        }
    }

    /// The pointer left the window: nothing is hovered. Returns whether that changed anything.
    pub fn leave(&mut self) -> bool {
        let bar = self.bar.leave();
        self.bar_owner = None;
        self.hovered.take().is_some() || bar
    }

    /// A press that will never be released (the window lost the keyboard): drops the arm and the
    /// drag and keeps the selection. Returns whether there was anything to drop.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        let had = self.drag.is_some() || self.arm.is_some() || self.edge.is_some();
        self.drag = None;
        self.arm = None;
        self.edge = None;
        let held = self.bar.cancel();
        self.bar_owner = None;
        had || held
    }

    /// A key, for a row that has the keyboard. Ctrl+C answers [`Outcome::Copy`] of the selected
    /// text (and is [`Outcome::Unused`] with nothing selected); Ctrl+A selects all (see
    /// [`select_all`](Self::select_all)); Enter and Space, with neither Ctrl nor Alt, activate
    /// the [focused](Self::set_focused) link or control, as [`link::key`](crate::link::key) and
    /// [`button::key`] say. Alt refuses every key, and any other key, the arrows included, is
    /// [`Outcome::Unused`].
    pub fn key(&mut self, flow: &Flow, key: &KeyName, mods: Mods) -> Outcome {
        if mods.alt || !flow.usable() {
            return Outcome::Unused;
        }
        self.sync(flow);
        match key {
            KeyName::Char('c') if mods.ctrl => {
                let text = self.selected_text(flow);
                if text.is_empty() {
                    Outcome::Unused
                } else {
                    Outcome::Copy(text)
                }
            }
            KeyName::Char('a') if mods.ctrl => {
                if self.select_all(flow) {
                    Outcome::Redraw
                } else {
                    Outcome::Unused
                }
            }
            KeyName::Enter | KeyName::Space => {
                let Some(t) = self.focused.filter(|t| self.alive(flow, *t)) else {
                    return Outcome::Unused;
                };
                let pressed = match t {
                    Target::Link { .. } => crate::link::key(key, mods),
                    Target::Control { .. } => button::key(key, mods),
                };
                if pressed {
                    Outcome::Activated(t)
                } else {
                    Outcome::Unused
                }
            }
            _ => Outcome::Unused,
        }
    }

    /// A turn of the wheel at `(x, y)`, `(dx, dy)` in the sign and px of
    /// [`Event::Wheel`](crate::host::Event::Wheel) (a notch away from the user is positive and
    /// scrolls up). Over a scroller that overflows: an across scroller takes the sideways part
    /// whole, and a vertical wheel with `shift` held is sideways ([`wheel_delta`]), leaving
    /// `(0, dy)` of the rest; a down scroller takes the vertical part only when it moves,
    /// otherwise the whole turn is the rest. Anywhere else, and over a scroller that fits, the
    /// whole turn is the rest, for the caller to scroll the transcript with. A turn that is not
    /// a number is nothing. A [`Feed`](crate::feed::Feed) takes the vertical remainder as
    /// `feed.scroll_by(-f64::from(rest.1))`: the host's wheel sign is positive toward the top.
    pub fn wheel(&mut self, flow: &Flow, x: f32, y: f32, dx: f32, dy: f32, shift: bool) -> Wheeled {
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        let (dx, dy) = (clean(dx), clean(dy));
        let all = Wheeled {
            moved: false,
            rest: (dx, dy),
        };
        if !flow.usable() || !x.is_finite() || !y.is_finite() {
            return all;
        }
        self.sync(flow);
        let Some(sc) = self.geo(flow).scroller_at(x, y).filter(|s| s.overflows()) else {
            return all;
        };
        let (across, down) = wheel_delta(f64::from(dx), f64::from(dy), shift);
        let (across, down) = (across as f32, down as f32);
        let before = self.geo(flow).offset(sc);
        let shifted = |v: f32| (before - v).clamp(0.0, sc.max_offset());
        match sc.axis {
            Axis::Across => {
                let to = shifted(across);
                self.set_offset(sc.id, to);
                Wheeled {
                    moved: to != before,
                    rest: (0.0, down),
                }
            }
            Axis::Down => {
                let to = shifted(down);
                if to == before {
                    return all;
                }
                self.set_offset(sc.id, to);
                Wheeled {
                    moved: true,
                    rest: (across, 0.0),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "rich/bar_tests.rs"]
mod bar_tests;
#[cfg(test)]
#[path = "rich/draw_tests.rs"]
mod draw_tests;
#[cfg(all(test, feature = "host"))]
#[path = "rich/host_tests.rs"]
mod host;
#[cfg(test)]
#[path = "rich/scroll_tests.rs"]
mod scroll_tests;
#[cfg(test)]
#[path = "rich/tests.rs"]
mod tests;
