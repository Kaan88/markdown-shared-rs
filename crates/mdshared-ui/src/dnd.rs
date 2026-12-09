//! Drag and drop inside a window, as a model: a drag that starts only once the pointer has moved
//! past a threshold, the drag image's place and opacity, the target under the pointer (which
//! lights up), the insert position between rows of a [`rows::Rows`](crate::rows::Rows), a
//! [`sections::Sections`](crate::sections::Sections) or a [`grid::Grid`](crate::grid::Grid)
//! ([`place`]), the scrolling of a view while the pointer is held near its edge
//! ([`AutoScroll`]), and the state of files dragged in from the system ([`FileHover`]).
//!
//! **Who owns what.** The application owns the events, the payload and the drawing. It tells a
//! [`Drag`] about a press on something draggable ([`Drag::press`], naming the thing with its
//! own source value `S`: an index, a list of ids), each pointer move ([`Drag::move_to`]), the
//! target it finds under the pointer ([`Drag::set_target`], a value `T` of its own: a
//! [`place::Spot`] in a list, a folder's id) and the release ([`Drag::release`]), which answers
//! a plain click, a drop on a target, or a drop outside any target, which cancels. Escape, and
//! [`host::Event::PressLost`](crate::host::Event::PressLost), go to [`Drag::cancel`]. The
//! model hands back the application's own values; it never moves anything itself.
//!
//! One drag, in an application's event handler:
//!
//! ```text
//! Press   { x, y, .. }  => if let Some(i) = rows.row_at(area, x, y) {
//!                              drag.press(x, y, i, rows.rect(area, i));
//!                          }
//! PointerMove { x, y }  => if drag.move_to(x, y) != Step::Nothing {
//!                              let spot = place::in_rows(&rows, area, x, y, false);
//!                              drag.set_target(spot);
//!                              // scroll near the edges, see AutoScroll
//!                              cx.request_redraw(area);
//!                          }
//! Release { .. }        => match drag.release() {
//!                              Release::Click(i) => select(i),
//!                              Release::Drop { source, target } => move_row(source, target.place),
//!                              Release::Cancel(_) | Release::Nothing => {}
//!                          }
//! Key(k) if k.name == Some(KeyName::Escape) => { drag.cancel(); }
//! ```
//!
//! **Time.** Nothing here reads the clock: [`AutoScroll::tick`] is given the instant, and the
//! application asks the host for the next tick ([`Cx::wake_at`](crate::host::Cx::wake_at) at
//! `now + `[`FRAME`]) only while it answers that the view moved, so a drag held still away from
//! the edges costs nothing. The lit target's fade ([`lit`]) is a value of the window's
//! [`Animator`], which keeps it still under reduced motion.
//!
//! **Files from the system** arrive as host events
//! ([`FileHovered`](crate::host::Event::FileHovered),
//! [`FileHoverCancelled`](crate::host::Event::FileHoverCancelled),
//! [`FileDropped`](crate::host::Event::FileDropped)), one per file and with no position (unless the host's
//! `Config::file_drop_points` is on: then one `FilesDropped` per drop, with the client point on
//! Windows): winit
//! 0.30 does not say where the pointer is during a system drag, and on Windows the system runs
//! its own loop then, so no pointer move comes either. The whole window is the target.
//! [`FileHover`] keeps whether files are over the window, for a window that lights up.
//!
//! Deliberately not here: dragging out to other applications (roadmap L8, which needs each
//! system's drag source), the drawing of the drag image itself (the application draws its row
//! between [`begin_image`] and [`end_image`]), a drop's effect on the data (moving, copying,
//! the modifier keys that choose between them), springs that move the other rows aside, and
//! targets that are not rectangles. A drag image that is not the pressed row (a card saying
//! "3 messages") is placed by [`Drag::card_image`] beside the pointer; the application still
//! draws it.

pub mod place;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::anim::{Animator, AsId, Snapshot, fluent};
use crate::gfx::{Painter, Rect};
use crate::theme::Palette;

pub use place::{Place, Spot};

/// How far, in logical px, the pointer moves across or down from the press before a drag
/// starts: the system's own default on Windows (`SM_CXDRAG`, 4 px at 100%). A movement of this
/// much or less is still a click.
pub const THRESHOLD: f32 = 4.0;

/// The opacity of the drag image over a target, where a release would drop.
pub const IMAGE_OPACITY: f32 = 0.85;

/// The opacity of the drag image away from every target, where a release would cancel: fainter,
/// so the person sees that letting go here does nothing.
pub const IMAGE_OPACITY_NO_TARGET: f32 = 0.5;

const _: () = assert!(IMAGE_OPACITY_NO_TARGET < IMAGE_OPACITY);

/// How far right of and below the pointer a card image's top left corner sits
/// ([`Drag::card_image`]), so the pointer's tip stays visible over what it points at.
pub const CARD_OFFSET: (f32, f32) = (12.0, 16.0);

/// How often an auto-scrolling view asks to be moved: about one frame at 60 Hz.
pub const FRAME: Duration = Duration::from_millis(16);

/// The longest step [`AutoScroll::tick`] takes at once, so a loop that stalled (a dialog, a
/// slow frame) does not jump the view on.
pub const MAX_STEP: Duration = Duration::from_millis(50);

/// What a pointer move did to a [`Drag`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Nothing to do: no press is held, or the pointer is still within the threshold.
    Nothing,
    /// The pointer passed the threshold: the drag began with this move. Find the target.
    Started,
    /// The drag went on: find the target again.
    Moved,
}

/// What a release did to a [`Drag`].
#[derive(Clone, PartialEq, Debug)]
pub enum Release<S, T> {
    /// No press was held.
    Nothing,
    /// The pointer never passed the threshold: it was a click on `S`, for the application to
    /// treat as one.
    Click(S),
    /// The drag ended on `target`.
    Drop { source: S, target: T },
    /// The drag ended away from every target, which cancels it.
    Cancel(S),
}

/// Where to draw the drag image and how strongly: the rectangle the source was given at the
/// press, moved by as much as the pointer has moved since.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Image {
    pub rect: Rect,
    pub opacity: f32,
}

#[derive(Clone, Debug)]
enum State<S, T> {
    Idle,
    /// A press on a source, not yet past the threshold.
    Armed {
        source: S,
        from: (f32, f32),
        rect: Rect,
    },
    Dragging {
        source: S,
        from: (f32, f32),
        rect: Rect,
        at: (f32, f32),
        target: Option<T>,
    },
}

/// One drag inside a window: of a source `S` (the application's: an index, a list of ids) onto
/// a target `T` (the application's: a [`Spot`] in a list, a folder). See the [module](self).
#[derive(Clone, Debug)]
pub struct Drag<S, T> {
    threshold: f32,
    state: State<S, T>,
}

impl<S, T> Default for Drag<S, T> {
    fn default() -> Self {
        Drag::new()
    }
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl<S, T> crate::press::LetGo for Drag<S, T> {
    fn let_go(&mut self) -> bool {
        self.cancel().is_some()
    }
}

impl<S, T> Drag<S, T> {
    /// No drag, with the system's [`THRESHOLD`].
    pub fn new() -> Drag<S, T> {
        Drag {
            threshold: THRESHOLD,
            state: State::Idle,
        }
    }

    /// The same, with a threshold of `px` logical px. A negative one is 0 (any movement
    /// starts the drag); one that is not a number is the default.
    pub fn with_threshold(mut self, px: f32) -> Drag<S, T> {
        self.threshold = if px.is_nan() { THRESHOLD } else { px.max(0.0) };
        self
    }

    /// The threshold in logical px.
    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    /// A press at `(x, y)` on `source`, drawn at `rect` (the drag image follows the pointer from
    /// there). Arms a drag, which starts when the pointer moves past the threshold; any drag
    /// before is dropped without an answer. A press at a point that is not a number arms
    /// nothing. A `rect` that is not finite gives an image of no size at the pointer.
    pub fn press(&mut self, x: f32, y: f32, source: S, rect: Rect) {
        if !(x.is_finite() && y.is_finite()) {
            self.state = State::Idle;
            return;
        }
        let finite = [rect.x, rect.y, rect.w, rect.h]
            .iter()
            .all(|v| v.is_finite());
        let rect = if finite {
            Rect::new(rect.x, rect.y, rect.w.max(0.0), rect.h.max(0.0))
        } else {
            Rect::new(x, y, 0.0, 0.0)
        };
        self.state = State::Armed {
            source,
            from: (x, y),
            rect,
        };
    }

    /// The pointer moved to `(x, y)` with the button still down. Starts the drag once the
    /// pointer is more than the threshold across or down from the press (the system's rule: a
    /// square, not a circle), and from then on follows it. A point that is not a number changes
    /// nothing and answers [`Step::Nothing`].
    pub fn move_to(&mut self, x: f32, y: f32) -> Step {
        if !(x.is_finite() && y.is_finite()) {
            return Step::Nothing;
        }
        match &mut self.state {
            State::Idle => Step::Nothing,
            State::Armed { from, .. } => {
                let (dx, dy) = (x - from.0, y - from.1);
                if dx.abs() <= self.threshold && dy.abs() <= self.threshold {
                    return Step::Nothing;
                }
                let State::Armed { source, from, rect } =
                    std::mem::replace(&mut self.state, State::Idle)
                else {
                    unreachable!("matched above")
                };
                self.state = State::Dragging {
                    source,
                    from,
                    rect,
                    at: (x, y),
                    target: None,
                };
                Step::Started
            }
            State::Dragging { at, .. } => {
                *at = (x, y);
                Step::Moved
            }
        }
    }

    /// The target under the pointer, `None` for none, while a drag is on. Answers whether it
    /// changed, so the application redraws the old target and the new one (the lit one) only
    /// then. Before the drag has started it is ignored and answers false.
    pub fn set_target(&mut self, target: Option<T>) -> bool
    where
        T: PartialEq,
    {
        match &mut self.state {
            State::Dragging { target: t, .. } => {
                if *t == target {
                    false
                } else {
                    *t = target;
                    true
                }
            }
            _ => false,
        }
    }

    /// The button went up: a [`Release::Click`] when the drag never started, a
    /// [`Release::Drop`] on the last target set, a [`Release::Cancel`] when there was none.
    /// The drag is over after it whatever it answers.
    pub fn release(&mut self) -> Release<S, T> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => Release::Nothing,
            State::Armed { source, .. } => Release::Click(source),
            State::Dragging {
                source,
                target: Some(target),
                ..
            } => Release::Drop { source, target },
            State::Dragging { source, .. } => Release::Cancel(source),
        }
    }

    /// Drops the press or the drag without a click or a drop: for Escape, and for
    /// [`host::Event::PressLost`](crate::host::Event::PressLost). Answers the source when there
    /// was one, so the application redraws where the image was.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> Option<S> {
        match std::mem::replace(&mut self.state, State::Idle) {
            State::Idle => None,
            State::Armed { source, .. } | State::Dragging { source, .. } => Some(source),
        }
    }

    /// True between a press on a source and its release, started or not.
    pub fn is_pressed(&self) -> bool {
        !matches!(self.state, State::Idle)
    }

    /// True once the pointer has passed the threshold, until the release or a cancel.
    pub fn is_dragging(&self) -> bool {
        matches!(self.state, State::Dragging { .. })
    }

    /// What is being dragged, once the drag has started.
    pub fn source(&self) -> Option<&S> {
        match &self.state {
            State::Dragging { source, .. } => Some(source),
            _ => None,
        }
    }

    /// The target the last [`set_target`](Self::set_target) named, while dragging.
    pub fn target(&self) -> Option<&T> {
        match &self.state {
            State::Dragging { target, .. } => target.as_ref(),
            _ => None,
        }
    }

    /// True when `target` is the one under the pointer: the one to light up.
    pub fn is_target(&self, target: &T) -> bool
    where
        T: PartialEq,
    {
        self.target() == Some(target)
    }

    /// Where the pointer is, while dragging: what [`AutoScroll`] and the target are asked
    /// again with on a tick, when no move comes.
    pub fn pointer(&self) -> Option<(f32, f32)> {
        match &self.state {
            State::Dragging { at, .. } => Some(*at),
            _ => None,
        }
    }

    /// Where to draw the drag image and its opacity, while dragging; `None` otherwise. The
    /// rectangle is the source's from the press moved with the pointer, so the point of it that
    /// was pressed stays under the pointer. It is [`IMAGE_OPACITY`] over a target and
    /// [`IMAGE_OPACITY_NO_TARGET`] away from them.
    pub fn image(&self) -> Option<Image> {
        match &self.state {
            State::Dragging {
                from,
                rect,
                at,
                target,
                ..
            } => Some(Image {
                rect: Rect::new(
                    rect.x + at.0 - from.0,
                    rect.y + at.1 - from.1,
                    rect.w,
                    rect.h,
                ),
                opacity: if target.is_some() {
                    IMAGE_OPACITY
                } else {
                    IMAGE_OPACITY_NO_TARGET
                },
            }),
            _ => None,
        }
    }
}

impl<S, T> Drag<S, T> {
    /// Where to draw a drag image of the application's own, `w` by `h` (a card that says
    /// "3 messages", not the row that was pressed), and its opacity, while dragging; `None`
    /// otherwise. The card's top left is [`CARD_OFFSET`] right of and below the pointer, so the
    /// pointer's tip is not covered. Near the right or bottom edge of `area` (the window, or
    /// the view the drag stays in) it flips to the left of or above the pointer, and it is
    /// then held inside `area` where it fits. The opacity follows the target as in
    /// [`Drag::image`]. Draw it between [`begin_image`] and [`end_image`] as that image is.
    /// A size that is not a finite positive number is zero.
    pub fn card_image(&self, w: f32, h: f32, area: Rect) -> Option<Image> {
        let opacity = self.image()?.opacity;
        let (px, py) = self.pointer()?;
        let size = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let (w, h) = (size(w), size(h));
        let along = |p: f32, len: f32, off: f32, lo: f32, hi: f32| {
            let mut v = p + off;
            if v + len > hi {
                v = p - off - len;
            }
            if lo.is_finite() && hi.is_finite() && len <= hi - lo {
                // `hi - len` can round below `lo` when the card is as wide as the area, and
                // `clamp` panics on reversed bounds, so the upper bound never drops under `lo`.
                v = v.clamp(lo, (hi - len).max(lo));
            }
            v
        };
        let x = along(px, w, CARD_OFFSET.0, area.x, area.right());
        let y = along(py, h, CARD_OFFSET.1, area.y, area.bottom());
        Some(Image {
            rect: Rect::new(x, y, w, h),
            opacity,
        })
    }
}

// ---- auto-scroll -------------------------------------------------------------------------------

/// The scrolling of a view while a drag holds the pointer near one of its edges: faster the
/// nearer the edge, at the most `max_speed` px a second on the edge and past it. The caller
/// keeps the offset; this keeps only the instant of the last step.
///
/// On each pointer move of a drag, and on each [`Event::Wake`](crate::host::Event::Wake) it
/// asked for:
///
/// ```text
/// let v = auto.speed(area.y, area.bottom(), y);
/// if let Some(s) = auto.tick(now, v, rows.scroll, rows.max_scroll()) {
///     rows.scroll = s;
///     drag.set_target(place::in_rows(&rows, area, x, y, false));
///     cx.wake_at(now + dnd::FRAME);
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct AutoScroll {
    /// How deep, in logical px, the band along each edge is in which the view scrolls. A view
    /// less than twice as deep shares itself between its two bands.
    pub edge: f32,
    /// The speed on the edge and past it, logical px a second.
    pub max_speed: f32,
    last: Option<Instant>,
}

impl Default for AutoScroll {
    fn default() -> Self {
        AutoScroll::new()
    }
}

impl AutoScroll {
    /// A band of 40 px and at most 1600 px a second (about four rows of 24 px a frame at 60
    /// Hz on the edge itself).
    pub fn new() -> AutoScroll {
        AutoScroll {
            edge: 40.0,
            max_speed: 1600.0,
            last: None,
        }
    }

    /// The speed, px a second, of a view running from `start` to `end` along one axis with the
    /// pointer at `at`: negative toward `start` (up, or left), positive toward `end`, 0 away
    /// from both bands. It grows with the square of how deep into the band the pointer is,
    /// so the first few px of the band creep and the edge runs. Past an edge it is the most.
    /// 0 for a view of no size, a band of none, or any value that is not a number.
    pub fn speed(&self, start: f32, end: f32, at: f32) -> f32 {
        let all = [start, end, at, self.edge, self.max_speed];
        if !all.iter().all(|v| v.is_finite()) || end <= start {
            return 0.0;
        }
        let band = self.edge.min((end - start) / 2.0);
        if band <= 0.0 || self.max_speed <= 0.0 {
            return 0.0;
        }
        let depth = |d: f32| ((band - d) / band).clamp(0.0, 1.0);
        let up = depth(at - start);
        let down = depth(end - at);
        let (sign, d) = if up >= down { (-1.0, up) } else { (1.0, down) };
        if d <= 0.0 {
            return 0.0;
        }
        sign * self.max_speed * d * d
    }

    /// One step of the scroll: the offset `scroll` moved by `speed` px a second for the time
    /// since the last step (at most [`MAX_STEP`]; nothing on the first step, which only starts
    /// the clock), kept within `0..=max`. `None`, and the clock stopped, when nothing moves:
    /// a speed of 0, an offset already at the end the speed runs toward, or values that are
    /// not numbers. While it answers `Some` the application asks for another step a
    /// [`FRAME`] on; on `None` it asks for nothing, so a view at rest costs nothing.
    pub fn tick(&mut self, now: Instant, speed: f32, scroll: f32, max: f32) -> Option<f32> {
        let finite = speed.is_finite() && scroll.is_finite() && max.is_finite();
        let max = max.max(0.0);
        let stuck = (speed < 0.0 && scroll <= 0.0) || (speed > 0.0 && scroll >= max);
        if !finite || speed == 0.0 || stuck {
            self.stop();
            return None;
        }
        let dt = match self.last {
            Some(last) => now.saturating_duration_since(last).min(MAX_STEP),
            None => Duration::ZERO,
        };
        self.last = Some(now);
        Some((scroll + speed * dt.as_secs_f32()).clamp(0.0, max))
    }

    /// Forgets the last step: the next [`tick`](Self::tick) starts afresh. For the end of a
    /// drag; `tick` does it itself when nothing moves.
    pub fn stop(&mut self) {
        self.last = None;
    }

    /// True between a step that moved and the next that did not.
    pub fn is_running(&self) -> bool {
        self.last.is_some()
    }
}

// ---- files from the system ---------------------------------------------------------------------

/// Whether files dragged from the system are over the window, and which: kept from the host's
/// [`FileHovered`](crate::host::Event::FileHovered) (one per file),
/// [`FileHoverCancelled`](crate::host::Event::FileHoverCancelled) and
/// [`FileDropped`](crate::host::Event::FileDropped) events. A drop ends the hover by itself:
/// no cancel follows a drop.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct FileHover {
    paths: Vec<PathBuf>,
    hovering: bool,
}

impl FileHover {
    /// No files over the window.
    pub fn new() -> FileHover {
        FileHover::default()
    }

    /// A file is over the window. The first of a new hover starts a new set. Answers true when
    /// the window was not lit before, so the application redraws it.
    pub fn hover(&mut self, path: &Path) -> bool {
        let started = !self.hovering;
        if started {
            self.paths.clear();
            self.hovering = true;
        }
        self.paths.push(path.to_path_buf());
        started
    }

    /// The files left the window, or were dropped. Answers true when they were over it.
    pub fn end(&mut self) -> bool {
        let was = self.hovering;
        self.hovering = false;
        self.paths.clear();
        was
    }

    /// True while files are over the window.
    pub fn is_hovering(&self) -> bool {
        self.hovering
    }

    /// The files over the window, in the order the system named them.
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
}

// ---- drawing -----------------------------------------------------------------------------------

/// How lit the target named `id` is, 0 to 1, on its way to 1 while `on`: the window's animator
/// fades it in and out ([`fluent::FADE`]), and under reduced motion it is where it is going at
/// once. Ask for it every frame while the target is drawn.
pub fn lit(anim: &mut Animator, id: impl AsId, on: bool) -> f32 {
    anim.toggle(id, on, fluent::FADE)
}

/// Draws a lit target at `rect`, as lit as `amount` (from [`lit`]): the palette's accent laid
/// over it, a quarter strong when fully lit. Nothing at 0 or for an amount that is not a
/// number.
pub fn draw_lit(p: &mut Painter, pal: &Palette, rect: Rect, amount: f32) {
    if amount.is_nan() || amount <= 0.0 {
        return;
    }
    p.rbox_a(rect, 4.0, pal.accent, 0.25 * amount.min(1.0));
}

/// Draws where a drop would land: the insert line of a [`Place::Before`] in the accent, and the
/// lit row or cell of a [`Place::Onto`] (as lit as `amount`).
pub fn draw_spot(p: &mut Painter, pal: &Palette, spot: &Spot, amount: f32) {
    match spot.place {
        Place::Before(_) => p.rbox(spot.mark, place::LINE / 2.0, pal.accent),
        Place::Onto(_) => draw_lit(p, pal, spot.mark, amount),
    }
}

/// Starts drawing the drag image: keeps what is under it, so that [`end_image`] can give what
/// the application draws there next the image's opacity.
pub fn begin_image(p: &Painter, image: &Image) -> Snapshot {
    p.snapshot(image.rect)
}

/// Ends drawing the drag image: what was drawn since [`begin_image`] is faded to the image's
/// opacity, as one thing.
pub fn end_image(p: &mut Painter, under: &Snapshot, image: &Image) {
    p.fade(under, image.opacity.clamp(0.0, 1.0));
}
