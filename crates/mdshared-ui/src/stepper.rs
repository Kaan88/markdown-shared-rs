//! A stepper: a row of steps, each a round mark over a label and a line of detail, joined by a
//! thin line, for a process that goes through stages (Purge's uninstall pipeline: recorded,
//! installer data, uninstaller running, checked gone, leftovers, review).
//!
//! A step has one of seven [`State`]s. Each state has its own mark, and no two marks have the
//! same shape, so the strip reads without colour (and in the high-contrast palettes):
//!
//! | State | Mark |
//! |---|---|
//! | [`Done`](State::Done) | a disc in the success ink with a tick (in high contrast: a ring and a tick in that ink) |
//! | [`Busy`](State::Busy) | a ring of three quarters that turns, with the step's glyph standing upright inside |
//! | [`Current`](State::Current) | a complete accent ring, a little heavier (2 px) than the others, and the glyph: "your turn", work that waits for the person |
//! | [`Pending`](State::Pending) | a quiet ring and the glyph |
//! | [`Warning`](State::Warning) | a disc in the warning ink with a warning sign |
//! | [`Failed`](State::Failed) | a disc in the error ink with a cross |
//! | [`Skipped`](State::Skipped) | the quiet ring with a minus |
//!
//! A step with no glyph shows its number (1-based) where the glyph would be.
//!
//! **Model and drawing.** [`layout`] is a pure function of the area and the widths of the
//! labels ([`label_widths`] measures them), and gives a [`Layout`]: the columns, the marks and
//! the connecting lines as rectangles. [`draw`], [`draw_at`] and [`draw_animated`] draw the
//! steps into it and change nothing. The caller owns the steps and their states.
//!
//! **Wrapping.** A row of `n` columns is used while `area.w / n` is at least the widest label
//! plus [`PAD`] each side. Otherwise there are two rows with `ceil(n / 2)` columns each; row 2
//! is left-aligned on the same column grid. There is never a third row: a label still too wide
//! is cut short with an ellipsis by the painter. Column `k` starts at `area.x + area.w * k /
//! columns`, worked out for each column (not added up), so the columns tile the area exactly.
//!
//! **The connecting line.** The line into step `i` exists only when step `i - 1` is in the same
//! row and the two mark centres are more than twice [`LINE_INSET`] apart. It runs from
//! [`LINE_INSET`] right of the previous centre to [`LINE_INSET`] left of this one, [`LINE`]
//! thick through the mark's centre. It is in the success ink when step `i` has been
//! [reached](State::reached) (it is not [`Pending`](State::Pending)), and in the palette's line
//! colour otherwise; so the line is coloured up to and including the current step.
//!
//! **Motion.** A [`Busy`](State::Busy) step's ring turns once in [`TURN`] (1.4 s, as Purge's
//! mockup spins it). The ring is a three-quarter arc whose gap rests on the right, centred on
//! three o'clock (the mockup's `border-right-color: transparent`); it turns clockwise, linear,
//! and the glyph inside does not turn. [`draw_animated`] asks `anim` for a cycle only while a
//! busy step exists, so a window with no busy step stays idle, and with reduced motion the ring
//! stands still with its gap at three o'clock and asks for no frame. [`damage`] is the part of
//! the strip that changes from frame to frame, for a caller that redraws only that part.
//!
//! This ring's gap is not [`slider::draw_spinner_at`](crate::slider::draw_spinner_at)'s (that
//! one rests at nine to twelve o'clock): Purge asked for the mockup's three o'clock for the
//! stepper, and the spinner is untouched.
//!
//! **Saying it to a reader.** [`item_label`] is the name of one step ("Uninstaller, in
//! progress"), in the words of [`Words`]; the position ("3 of 6") is not in it, because UI
//! Automation adds it from the list. [`status_text`] is the one line that says where the whole
//! strip is, for [`a11y::live_text`](crate::a11y::live_text) to announce when the step changes.
//! With the feature `a11y`, [`accessibility`] adds the strip to a tree as a list.
//!
//! Deliberately not here: a vertical layout (the example `purge_mockup` draws a vertical list by
//! hand), pointer and keyboard interaction (a step is not a control; the caller decides whether
//! a click on [`Layout::column`] does anything), a determinate ring, more than two rows, and
//! tooltips.
//!
//! The sheet of every state in the four palettes is `cargo test --release -p mdshared-ui
//! stepper_sheet -- --ignored`; it writes PNGs to the directory named by the environment
//! variable `STEPPER_SPECIMEN_DIR`, or to `target/specimen` when it is not set.

use std::borrow::Cow;
use std::time::Duration;

use crate::anim::{Animator, AsId};
use crate::gfx::{Face, Painter, Rect, Rgb};
use crate::glyph;
use crate::infobar::{Severity, severity_colors_in};
use crate::theme::Palette;
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};

/// The diameter of a step's mark, in logical px.
pub const MARK: f32 = 32.0;
/// How thick the line between two marks is.
pub const LINE: f32 = 2.0;
/// How far the line stops short of each mark's centre: it runs from this far right of one
/// centre to this far left of the next.
pub const LINE_INSET: f32 = 22.0;
/// The room kept free each side of a column's label and detail, and the least a label may be
/// short of the column's width before the strip wraps.
pub const PAD: f32 = 8.0;
/// The size of a label's text.
pub const LABEL_SIZE: f32 = 12.5;
/// The size of a detail line's text.
pub const DETAIL_SIZE: f32 = 11.5;
/// The size of the glyph inside a mark.
pub const GLYPH: f32 = 15.0;
/// The height of one row of steps: 12 above the mark, the mark (32), 3, the label (18), 3, the
/// detail (16) and 10 below.
pub const ROW_H: f32 = 94.0;
/// How long a busy ring takes to turn once.
pub const TURN: Duration = Duration::from_millis(1400);

/// The space above a mark.
const TOP: f32 = 12.0;
/// Where the label's line starts below the top of its row, and how high it is.
const LABEL_AT: f32 = TOP + MARK + 3.0;
const LABEL_H: f32 = 18.0;
/// Where the detail's line starts, and how high it is.
const DETAIL_AT: f32 = LABEL_AT + LABEL_H + 3.0;
const DETAIL_H: f32 = 16.0;
/// The radius (to the middle of the line) and thickness of a ring: a 1.5 px border inside a
/// 32 px circle.
const RING_R: f32 = MARK / 2.0 - RING_W / 2.0;
const RING_W: f32 = 1.5;
/// The thickness of the ring that replaces the filled disc in high contrast.
const HC_W: f32 = 2.0;
/// Where the busy ring starts, in turns clockwise from twelve o'clock, when it is not turning:
/// the gap (a quarter) is then centred on three o'clock.
const GAP_END: f32 = 0.375;
const ARC: f32 = 0.75;

/// What a step is doing.
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum State {
    /// Finished well.
    Done,
    /// Working now: its ring turns.
    Busy,
    /// The step the flow has reached and waits at for the person: a still, complete accent
    /// ring.
    Current,
    /// Not reached yet.
    Pending,
    /// Finished, but something needs attention.
    Warning,
    /// Finished badly.
    Failed,
    /// Passed over on purpose.
    Skipped,
}

impl State {
    /// Whether this is the step the flow is at: [`Busy`](State::Busy) or
    /// [`Current`](State::Current).
    pub fn is_current(self) -> bool {
        matches!(self, State::Busy | State::Current)
    }

    /// Whether the flow has got to this step: every state but [`Pending`](State::Pending).
    pub fn reached(self) -> bool {
        self != State::Pending
    }
}

/// One step of a stepper: a label, an optional line of detail under it, an optional glyph for
/// its mark and its [`State`]. Build it with [`Step::new`] and the builder methods.
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Step<'a> {
    /// The step's name, drawn under its mark in the semibold face and cut short with an ellipsis
    /// when it does not fit its column.
    pub label: &'a str,
    /// A quieter line under the label ("00:18 elapsed"); empty for none.
    pub detail: &'a str,
    /// The path of the glyph inside the mark (a constant of [`crate::glyph`]), or `None` for the
    /// step's number. [`Done`](State::Done), [`Warning`](State::Warning),
    /// [`Failed`](State::Failed) and [`Skipped`](State::Skipped) draw their own and ignore it.
    pub glyph: Option<&'a str>,
    /// What the step is doing.
    pub state: State,
}

impl<'a> Step<'a> {
    /// A step with a label and a state, no detail and no glyph.
    pub const fn new(label: &'a str, state: State) -> Self {
        Step {
            label,
            detail: "",
            glyph: None,
            state,
        }
    }

    /// The same step with a line of detail under its label.
    pub const fn detail(mut self, detail: &'a str) -> Self {
        self.detail = detail;
        self
    }

    /// The same step with a glyph in its mark, instead of its number.
    pub const fn glyph(mut self, glyph: &'a str) -> Self {
        self.glyph = Some(glyph);
        self
    }
}

/// The look of a stepper beyond the palette.
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    /// The system is in a high-contrast theme. The palettes
    /// [`HIGH_CONTRAST_LIGHT`] and [`HIGH_CONTRAST_DARK`] count as high contrast whatever this
    /// says. Then the finished marks are rings, not discs, and the busy ring, the current
    /// ring and the current label are in the text colour.
    pub high_contrast: bool,
}

impl Look {
    /// A look with `high_contrast` as given.
    pub const fn new(high_contrast: bool) -> Self {
        Look { high_contrast }
    }
}

/// Where the steps are: the columns, marks and connecting lines of a strip, from [`layout`].
/// It holds rectangles only; draw and the accessibility tree read it, and a resize makes a new
/// one.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    cols: Vec<Rect>,
    rows: usize,
    per_row: usize,
}

/// The widths [`layout`] should use for `steps`: each label measured in the face and size the
/// stepper draws it in. Detail lines do not count: they are cut short instead of widening a
/// column.
pub fn label_widths(p: &mut Painter, steps: &[Step]) -> Vec<f32> {
    steps
        .iter()
        .map(|s| p.measure(Face::Semibold, LABEL_SIZE, s.label))
        .collect()
}

/// Lays `label_widths.len()` steps out in `area` (see the [module](self) on wrapping). Only the
/// area's left, top and width count; the height is [`Layout::height`]. A width that is NaN or
/// negative counts as 0. An area with a coordinate or width that is not a number, or a width of
/// 0 or less, gives zero-width columns, a height of 0, and nothing drawn. With no steps the
/// layout is empty.
pub fn layout(area: Rect, label_widths: &[f32]) -> Layout {
    let n = label_widths.len();
    if n == 0 {
        return Layout {
            cols: Vec::new(),
            rows: 0,
            per_row: 0,
        };
    }
    if !(area.x.is_finite() && area.y.is_finite() && area.w.is_finite() && area.w > 0.0) {
        return Layout {
            cols: vec![Rect::new(0.0, 0.0, 0.0, 0.0); n],
            rows: 0,
            per_row: n,
        };
    }
    let widest = label_widths
        .iter()
        .map(|w| if w.is_nan() { 0.0 } else { w.max(0.0) })
        .fold(0.0_f32, f32::max);
    let per_row = if area.w / n as f32 >= widest + 2.0 * PAD {
        n
    } else {
        n.div_ceil(2)
    };
    let rows = n.div_ceil(per_row);
    let cols = (0..n)
        .map(|k| {
            let (row, c) = (k / per_row, k % per_row);
            let x0 = area.x + area.w * c as f32 / per_row as f32;
            let x1 = if c + 1 == per_row {
                area.x + area.w
            } else {
                area.x + area.w * (c + 1) as f32 / per_row as f32
            };
            Rect::new(x0, area.y + row as f32 * ROW_H, x1 - x0, ROW_H)
        })
        .collect();
    Layout {
        cols,
        rows,
        per_row,
    }
}

impl Layout {
    /// How many steps (columns) there are.
    pub fn len(&self) -> usize {
        self.cols.len()
    }

    /// Whether there are no steps.
    pub fn is_empty(&self) -> bool {
        self.cols.is_empty()
    }

    /// How many rows the steps are in: 0, 1 or 2 (0 also for an area nothing can be drawn in).
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// The height the strip takes: [`ROW_H`] a row, 0 when nothing is drawn.
    pub fn height(&self) -> f32 {
        self.rows as f32 * ROW_H
    }

    /// The column of step `i`: its whole cell, [`ROW_H`] high. `None` past the last step, and
    /// for a column with no width.
    pub fn column(&self, i: usize) -> Option<Rect> {
        self.cols.get(i).copied().filter(|c| c.w > 0.0)
    }

    /// The square [`MARK`] px mark of step `i`, centred in its column.
    pub fn mark(&self, i: usize) -> Option<Rect> {
        let c = self.column(i)?;
        Some(Rect::new(c.cx() - MARK / 2.0, c.y + TOP, MARK, MARK))
    }

    /// The line into step `i` (see the [module](self) on the connecting line): `None` for the
    /// first step, the first of a second row, and columns too narrow to leave room for it.
    pub fn connector(&self, i: usize) -> Option<Rect> {
        if i == 0 || self.per_row == 0 || i.is_multiple_of(self.per_row) {
            return None;
        }
        let (a, b) = (self.mark(i - 1)?, self.mark(i)?);
        let gap = b.cx() - a.cx();
        (gap > 2.0 * LINE_INSET).then(|| {
            Rect::new(
                a.cx() + LINE_INSET,
                a.cy() - LINE / 2.0,
                gap - 2.0 * LINE_INSET,
                LINE,
            )
        })
    }
}

/// The part of the strip that changes while a ring turns: the union of the marks of the
/// [`Busy`](State::Busy) steps, one px larger each side. `None` when no step is busy, or none
/// has a place. The picture outside it is the same on every frame.
pub fn damage(layout: &Layout, steps: &[Step]) -> Option<Rect> {
    let mut out: Option<(f32, f32, f32, f32)> = None;
    for (i, s) in steps.iter().enumerate() {
        if s.state != State::Busy {
            continue;
        }
        if let Some(m) = layout.mark(i) {
            let (x0, y0, x1, y1) = (m.x - 1.0, m.y - 1.0, m.right() + 1.0, m.bottom() + 1.0);
            out = Some(match out {
                None => (x0, y0, x1, y1),
                Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
            });
        }
    }
    out.map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// Draws the steps still: every busy ring rests with its gap at three o'clock. It is
/// [`draw_at`] with no phase.
pub fn draw(p: &mut Painter, pal: &Palette, layout: &Layout, steps: &[Step], look: Look) {
    draw_at(p, pal, layout, steps, look, None);
}

/// Draws the steps with the busy rings turned to `phase`: how far round they are, in turns
/// (1.0 is the same as 0.0). `None`, and a phase that is not a number, is the still ring. No
/// animator and no clock: for a caller that keeps its own time, and for a render that must come
/// out the same every time. Steps beyond the layout's, and columns with no width, are not drawn.
pub fn draw_at(
    p: &mut Painter,
    pal: &Palette,
    layout: &Layout,
    steps: &[Step],
    look: Look,
    phase: Option<f32>,
) {
    let turn = phase
        .filter(|v| v.is_finite())
        .map_or(0.0, |v| v.rem_euclid(1.0));
    let hc = look.high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    let ink = |s| severity_colors_in(s, pal, hc).ink;
    let now = if hc { pal.text } else { pal.accent };
    for (i, step) in steps.iter().enumerate().take(layout.len()) {
        let (Some(col), Some(mark)) = (layout.column(i), layout.mark(i)) else {
            continue;
        };
        if let Some(line) = layout.connector(i) {
            let c = if step.state.reached() {
                ink(Severity::Success)
            } else {
                pal.line
            };
            p.fill(line, c);
        }
        let (cx, cy) = (mark.cx(), mark.cy());
        // A disc with the glyph cut out of it, or in high contrast a ring and the glyph in the
        // same ink.
        let finished = |p: &mut Painter, c, g: &str| {
            if hc {
                p.ring(cx, cy, MARK / 2.0 - HC_W / 2.0, HC_W, c, 1.0);
                p.icon(g, GLYPH, cx, cy, c);
            } else {
                p.rbox(mark, MARK / 2.0, c);
                p.icon(g, GLYPH, cx, cy, pal.page);
            }
        };
        match step.state {
            State::Done => finished(p, ink(Severity::Success), glyph::CHECK),
            State::Failed => finished(p, ink(Severity::Error), glyph::CLOSE),
            State::Warning => finished(p, ink(Severity::Warning), glyph::WARN),
            State::Busy => {
                let from = GAP_END + turn;
                p.arc(cx, cy, RING_R, RING_W, from, from + ARC, now, 1.0);
                inside(p, mark, step, i + 1, now);
            }
            State::Current => {
                p.ring(cx, cy, MARK / 2.0 - HC_W / 2.0, HC_W, now, 1.0);
                inside(p, mark, step, i + 1, now);
            }
            State::Pending => {
                p.ring(cx, cy, RING_R, RING_W, pal.faint, 1.0);
                inside(p, mark, step, i + 1, pal.muted);
            }
            State::Skipped => {
                p.ring(cx, cy, RING_R, RING_W, pal.faint, 1.0);
                p.icon(glyph::MINUS, GLYPH, cx, cy, pal.muted);
            }
        }
        let room = col.w - 2.0 * PAD;
        if room > 0.0 {
            let label_ink = if step.state.is_current() {
                now
            } else {
                pal.text
            };
            let label = Rect::new(col.x + PAD, col.y + LABEL_AT, room, LABEL_H);
            p.text_center(Face::Semibold, LABEL_SIZE, label, step.label, label_ink);
            let detail = Rect::new(col.x + PAD, col.y + DETAIL_AT, room, DETAIL_H);
            p.text_center(Face::Ui, DETAIL_SIZE, detail, step.detail, pal.muted);
        }
    }
}

/// The step's glyph, or its 1-based number when it has none, in the middle of its mark.
fn inside(p: &mut Painter, mark: Rect, step: &Step, number: usize, c: Rgb) {
    match step.glyph {
        Some(g) => p.icon(g, GLYPH, mark.cx(), mark.cy(), c),
        None => p.text_center(Face::Semibold, 11.5, mark, &number.to_string(), c),
    }
}

/// Draws the steps with a busy ring that turns while it is drawn: its phase is
/// [`Animator::cycle`] of `id` over [`TURN`], asked for only while some step is
/// [`Busy`](State::Busy) and the animator animates, so a strip with nothing busy lets the window
/// sleep, and with reduced motion the ring stands still and asks for no frame. `id` names the
/// whole strip in `anim` (one cycle for all the busy rings). The drawing itself is [`draw_at`].
pub fn draw_animated(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    layout: &Layout,
    steps: &[Step],
    look: Look,
) {
    let busy = steps.iter().any(|s| s.state == State::Busy);
    let phase = (busy && anim.animates()).then(|| anim.cycle(id, TURN));
    draw_at(p, pal, layout, steps, look, phase);
}

/// The words a reader says for each [`State`], appended to a step's label ("Uninstaller, in
/// progress"). [`Words::ENGLISH`] is the default; an application in another language, or with
/// words it prefers, changes the ones it wants with the builder methods.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    done: Cow<'static, str>,
    busy: Cow<'static, str>,
    current: Cow<'static, str>,
    pending: Cow<'static, str>,
    warning: Cow<'static, str>,
    failed: Cow<'static, str>,
    skipped: Cow<'static, str>,
}

impl Words {
    /// The English words: "done", "in progress", "your turn", "pending", "done, with a
    /// warning", "failed" and "skipped". (Not "running" for a busy step: a step called
    /// "Uninstaller running" would be read "Uninstaller running, running".)
    pub const ENGLISH: Words = Words {
        done: Cow::Borrowed("done"),
        busy: Cow::Borrowed("in progress"),
        current: Cow::Borrowed("your turn"),
        pending: Cow::Borrowed("pending"),
        warning: Cow::Borrowed("done, with a warning"),
        failed: Cow::Borrowed("failed"),
        skipped: Cow::Borrowed("skipped"),
    };

    /// The word for [`State::Done`].
    pub fn done(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.done = word.into();
        self
    }

    /// The word for [`State::Busy`].
    pub fn busy(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.busy = word.into();
        self
    }

    /// The word for [`State::Current`].
    pub fn current(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.current = word.into();
        self
    }

    /// The word for [`State::Pending`].
    pub fn pending(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.pending = word.into();
        self
    }

    /// The word for [`State::Warning`].
    pub fn warning(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.warning = word.into();
        self
    }

    /// The word for [`State::Failed`].
    pub fn failed(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.failed = word.into();
        self
    }

    /// The word for [`State::Skipped`].
    pub fn skipped(mut self, word: impl Into<Cow<'static, str>>) -> Self {
        self.skipped = word.into();
        self
    }

    /// The word for `state`.
    pub fn word(&self, state: State) -> &str {
        match state {
            State::Done => &self.done,
            State::Busy => &self.busy,
            State::Current => &self.current,
            State::Pending => &self.pending,
            State::Warning => &self.warning,
            State::Failed => &self.failed,
            State::Skipped => &self.skipped,
        }
    }

    /// The word for `state` with its first letter a capital: the line to show under a step that
    /// has no detail ("Pending" under the steps not reached), so the strip says the state in
    /// words as well as in marks. Pass it to [`Step::detail`].
    pub fn sub_line(&self, state: State) -> String {
        let w = self.word(state);
        let mut chars = w.chars();
        match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        }
    }
}

impl Default for Words {
    fn default() -> Self {
        Words::ENGLISH
    }
}

/// What a reader says for one step: its label, a comma and the word of its state ("Uninstaller
/// running, in progress"); just the word when the label is empty. The step's position ("3 of
/// 6") is not in it: UI Automation takes it from the list.
pub fn item_label(step: &Step, words: &Words) -> String {
    let word = words.word(step.state);
    if step.label.is_empty() {
        word.to_string()
    } else {
        format!("{}, {word}", step.label)
    }
}

/// The one line that says where the strip is: [`item_label`] of the first step that
/// [is current](State::is_current), else of the first [`Failed`](State::Failed) step, else of
/// the last step that has been [reached](State::reached); `None` when no step has. It changes
/// when the flow moves to another step (or the step changes state), not while a step's detail
/// ticks, which makes it the value for [`a11y::live_text`](crate::a11y::live_text).
pub fn status_text(steps: &[Step], words: &Words) -> Option<String> {
    let at = steps
        .iter()
        .find(|s| s.state.is_current())
        .or_else(|| steps.iter().find(|s| s.state == State::Failed))
        .or_else(|| steps.iter().rev().find(|s| s.state.reached()))?;
    Some(item_label(at, words))
}

/// Adds the strip to `tree` as a list (UIA List, its steps ListItem) and returns the list's id,
/// for its parent's children. It is [`a11y::plain_list`](crate::a11y::plain_list): the list is
/// named `label` and has author id `author`, its bounds are `area` (`None` for none), each item
/// is named by [`item_label`], has the author id `"{author}_{i}"` and the bounds of
/// [`Layout::column`], and says its place ("3 of 6") through its position in the set. The items
/// take no requests. A step's detail is the item's description (UIA FullDescription), so the
/// name stays the same while a detail such as an elapsed time changes. Add
/// [`a11y::live_text`](crate::a11y::live_text) with [`status_text`] beside the list to have a
/// change of step announced.
#[cfg(feature = "a11y")]
pub fn accessibility(
    tree: &mut crate::a11y::Tree,
    label: &str,
    author: &str,
    area: Option<Rect>,
    layout: &Layout,
    steps: &[Step],
    words: &Words,
) -> accesskit::NodeId {
    use crate::a11y;
    let items = steps.iter().enumerate().map(|(i, s)| a11y::Item {
        key: i,
        label: item_label(s, words),
        author: format!("{author}_{i}"),
        bounds: layout.column(i),
    });
    let list = a11y::plain_list(tree, label, author, area, items);
    for (i, s) in steps.iter().enumerate() {
        if s.detail.is_empty() {
            continue;
        }
        if let Some(n) = tree.get_mut(a11y::item_id(list, i)) {
            n.set_description(s.detail);
        }
    }
    list
}

#[cfg(test)]
#[path = "stepper_tests.rs"]
mod tests;
