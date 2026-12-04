//! What the host says about each frame's present: a counter of frames, the report of the last
//! one ([`Presented`]), and the pure bookkeeping that builds it. The caller (the application)
//! owns what to do with it; the host only counts, records and tells.
//!
//! Deliberately not here: a reading of the screen. A report says that the host handed the
//! pixels to the system and the system did not refuse; it does not say a person saw them, and
//! the compositor may still hold them back for a frame.

use std::time::Instant;

/// How one present ended, as `frame::present` found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Sent {
    /// Nothing was handed over: no rectangle to copy, or a window with no area.
    Nothing,
    /// The system took the pixels.
    Done,
    /// A step failed; the text names the step and the system's reason.
    Failed(String),
}

/// What the host did with one frame's pixels: whether they were handed to the window, and
/// whether the system took them. Delivered to [`App::presented`](super::App::presented) after
/// every frame and kept for [`Cx::last_present`](super::Cx::last_present).
///
/// One frame, one report, except that the host presents a window's whole bitmap again in
/// three cases that draw nothing: after the first frame is shown, after
/// [`Cx::show_window`](super::Cx::show_window), and when the system asks for the window's pixels
/// (an expose). Those reports carry the last frame number and `repeat` true. An expose with
/// no pending damage emits just that repeat report.
///
/// The struct is `non_exhaustive`: a field added later breaks no application.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Presented {
    /// The frame's number. Numbering starts at 1, and each frame with damage takes the next
    /// number, including one whose damage falls wholly outside the window. A repeat retains
    /// the last number (0 before any frame). [`Cx::next_frame`](super::Cx::next_frame) says
    /// which number the next frame will have.
    pub frame: u64,
    /// True only when the pixels were handed to the window and the system took them. False for a
    /// failure (see `error`) and for a frame that presented nothing (`attempted` is false).
    ///
    /// On Windows `ok` means "the present was called and softbuffer reported no error", not "the
    /// pixels landed". softbuffer 0.4.8's win32 present discards the result of its `BitBlt` and
    /// answers `Ok` whatever GDI said, so `ok` can be true while the old pixels are still shown
    /// (a lost device context, a locked or switched session). `GdiFlush`, `GetLastError` and
    /// reading a pixel back cannot tell: see `docs/features/host-present-result.md`.
    ///
    /// On Windows `ok` has no false negatives: it is false when there was nothing to present
    /// (`attempted` false, no `error`) or when softbuffer refused the present (`error` says
    /// which step). On X11 and Wayland an error can follow a partial submit.
    pub ok: bool,
    /// False when this frame had nothing to present: its damage fell wholly outside the window
    /// (so nothing was drawn either), or the window had no area. Then `ok` is false and `error`
    /// is `None`: nothing went wrong, nothing reached the screen. A change asked for in such a
    /// frame was not shown by it.
    pub attempted: bool,
    /// Why the present failed: the step (`resize`, `buffer` or `present`) and softbuffer's own
    /// message. `None` when it did not fail.
    pub error: Option<String>,
    /// The result of the frame's reveal, the pixels the host writes straight to the window
    /// before a native child moves (Windows only, [`Cx::register_child`](super::Cx::register_child)):
    /// `Some(true)` when every piece was drawn and GDI flushed, `Some(false)` when a GDI call or
    /// a piece failed (the frame's own present still ran, and `ok` is about that), `None` when
    /// the frame had no reveal, which is every frame off Windows and every one without a moving
    /// child. A failed reveal has no text: the answer is the platform call's own yes or no.
    pub reveal_ok: Option<bool>,
    /// False for the first frame (and a frame after `show_window`), which are presented to a
    /// window that is still hidden and then shown and presented again as a `repeat`; true once
    /// the window has been shown to the person. `ok` with `on_screen` false has not reached the
    /// screen.
    pub on_screen: bool,
    /// True for the second kind of report above: the same pixels presented again, drawing
    /// nothing, `frame` being the last one drawn.
    pub repeat: bool,
    /// When the present returned, read from the clock just after it.
    pub at: Instant,
}

/// The frame counter and the last report. Lives in the host's shared state.
#[derive(Debug, Default)]
pub(super) struct Presents {
    drawn: u64,
    last: Option<Presented>,
}

impl Presents {
    /// The number the next frame will take.
    pub(super) fn next(&self) -> u64 {
        self.drawn.saturating_add(1)
    }

    /// Takes the next number for a frame that is about to draw (or to find nothing to draw).
    pub(super) fn begin(&mut self) -> u64 {
        self.drawn = self.next();
        self.drawn
    }

    /// The last frame number, 0 before any frame.
    pub(super) fn drawn(&self) -> u64 {
        self.drawn
    }

    pub(super) fn last(&self) -> Option<&Presented> {
        self.last.as_ref()
    }

    /// Records the end of frame `frame` (or of a repeat of it) and answers the report.
    pub(super) fn finish(
        &mut self,
        frame: u64,
        sent: Sent,
        reveal_ok: Option<bool>,
        on_screen: bool,
        repeat: bool,
        at: Instant,
    ) -> Presented {
        let (ok, attempted, error) = match sent {
            Sent::Nothing => (false, false, None),
            Sent::Done => (true, true, None),
            Sent::Failed(e) => (false, true, Some(e)),
        };
        let report = Presented {
            frame,
            ok,
            attempted,
            error,
            reveal_ok,
            on_screen,
            repeat,
            at,
        };
        self.last = Some(report.clone());
        report
    }
}

#[cfg(test)]
#[path = "presents_tests.rs"]
mod tests;
