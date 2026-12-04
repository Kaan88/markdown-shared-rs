//! What a [`RichView`](super::RichView) answers: the [`Target`]s it lists, the [`Outcome`] of an
//! event and what a turn of the wheel left over.

use crate::gfx::Rect;

/// A link or a control that can be pressed and focused: what [`Outcome::Activated`] names and
/// [`RichView::targets`] lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Target {
    /// The link of `id` in the text piece called `piece`.
    Link {
        /// The key of the piece the link is in.
        piece: u64,
        /// The id of its [`Span`].
        id: u64,
    },
    /// The control piece called `piece`.
    Control {
        /// The key of the control.
        piece: u64,
    },
}

impl Target {
    /// The key of the piece this target is in.
    pub fn piece(self) -> u64 {
        match self {
            Target::Link { piece, .. } | Target::Control { piece } => piece,
        }
    }
}

/// A [`Target`] and where it is.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct TargetAt {
    /// What it is.
    pub target: Target,
    /// Where it shows, in the flow's coordinates: one rectangle for each line of a link that
    /// wraps, cut to the window of the scroller the link is in. Empty while the target is
    /// scrolled out of sight.
    pub rects: Vec<Rect>,
    /// The rectangle that holds them: where a focus ring or a screen reader's box goes. While
    /// the target is scrolled out of sight, where it would be.
    pub bounds: Rect,
}

/// What an event meant to a [`RichView`]. The caller acts on it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// Not the view's: nothing changed, and the event may go to what is under it.
    Unused,
    /// The view took the event and nothing it draws changed.
    Taken,
    /// The view took the event and what it draws changed: draw again.
    Redraw,
    /// Put this text on the clipboard.
    Copy(String),
    /// A click or a key activated this link or control.
    Activated(Target),
}

impl Outcome {
    /// Whether the view took the event: everything but [`Outcome::Unused`].
    pub fn taken(&self) -> bool {
        !matches!(self, Outcome::Unused)
    }

    /// Whether the row must be drawn again: [`Outcome::Redraw`], and [`Outcome::Activated`],
    /// which moves the focus.
    pub fn redraw(&self) -> bool {
        matches!(self, Outcome::Redraw | Outcome::Activated(_))
    }
}

/// What a turn of the wheel did to a row: whether a scroller moved, and what is left of the turn
/// for whatever holds the row.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Wheeled {
    /// A scroller of the row moved: draw it again.
    pub moved: bool,
    /// The part of the turn the row did not use, `(across, down)` in the sign and the px of
    /// [`Event::Wheel`](crate::host::Event::Wheel). The `down` part is what a feed's `scroll_by`
    /// takes for the scroll of the transcript.
    pub rest: (f32, f32),
}
