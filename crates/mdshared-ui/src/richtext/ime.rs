//! The input method's side of a styled block: what a run of preedit and commit events from the
//! window mean for the editor, [`Composer`], and where the candidate window goes,
//! [`candidate_area`].
//!
//! The caller owns the document and the selection. The [`Composer`] owns only the composition in
//! progress: which block, which bytes the commit will replace (the selection when the composition
//! began, fixed while it lasts) and what is being composed. It answers each event with an
//! [`ImeOutcome`] and applies nothing: a commit is the caller's edit, which it makes as one undo
//! step. The caller shapes the composing block with
//! [`RichLayouts::compose`](crate::richtext::block::RichLayouts::compose) from
//! [`Composer::composition`] while there is one, and with `layout` otherwise.
//!
//! The two orders of the end. On Windows and macOS winit sends an empty preedit and then the
//! commit, so a composition ends with [`ImeOutcome::Ended`] and the text arrives as
//! [`ImeOutcome::Committed`] over the selection the caller still has, which is the range the
//! composition replaced as nothing was applied; a cancel is the empty preedit with no commit.
//! An input method that commits first, and then ends the preedit, gets one
//! [`Committed`](ImeOutcome::Committed) (which ends the composition too) and the empty preedit
//! after it is [`Unused`](ImeOutcome::Unused). Both are tested.
//!
//! What the caller does around it: on [`Composing`](ImeOutcome::Composing) it draws again (the
//! composed block moves the text after the caret along); on
//! [`Ended`](ImeOutcome::Ended) it shapes the plain block again and calls
//! [`end_composition`](crate::richtext::block::RichLayouts::end_composition); on
//! [`Committed`](ImeOutcome::Committed) it replaces `replace` with `text` in the document. When
//! the keyboard leaves the block with a composition open it calls [`Composer::cancel`] and
//! `Cx::cancel_ime_composition`; [`Composer::on_event`] does both for an event that finds the
//! block unfocused. In each draw it hands the input method [`candidate_area`] of
//! [`RichBlock::ime_area`](crate::richtext::block::RichBlock::ime_area) (or the caret's
//! rectangle), which follows the caret, a scroll and a change of scale because it is worked
//! out from the layout again every frame; the host sends it to the system only when it
//! changes.
//!
//! Deliberately not here: a composition across blocks (the caller deletes a multi-block
//! selection when the first preedit comes and passes the caret that is left), any edit, and
//! reconversion or surrounding text (winit 0.30 has no such interface).

use crate::gfx::Rect;
use crate::richtext::block::Composition;
use crate::textfield::Preedit;
use std::ops::Range;

/// What an event did to the composition, for the caller to act on.
///
/// `#[non_exhaustive]`: a `match` needs a `_` arm.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImeOutcome {
    /// Not an input method event, or it changed nothing: draw nothing.
    Unused,
    /// A preedit started or changed: shape the block with [`Composer::composition`] and draw.
    Composing,
    /// The preedit is gone and nothing was applied (a commit may follow as
    /// [`Committed`](Self::Committed), and a cancel does not): shape the plain block again.
    Ended {
        /// The block that was composing.
        block: u64,
        /// The range it was to replace.
        replace: Range<usize>,
    },
    /// Text to put in the document: replace `replace` of block `block` with `text`, as one
    /// undo step, and put the caret after it. Any composition is over.
    Committed {
        /// The block to edit.
        block: u64,
        /// The bytes to replace: the composition's, or the selection for text that came with no
        /// preedit (a dead key's accent, the emoji panel's).
        replace: Range<usize>,
        /// The text.
        text: String,
    },
}

/// The composition in progress, if any. See the [module](self).
#[derive(Clone, Debug, Default)]
pub struct Composer {
    comp: Option<Composition>,
}

/// `at` with its range put in order.
fn ordered((block, r): (u64, Range<usize>)) -> (u64, Range<usize>) {
    (block, r.start.min(r.end)..r.start.max(r.end))
}

impl Composer {
    /// A composer with no composition.
    pub fn new() -> Self {
        Self::default()
    }

    /// The composition in progress: what to pass to
    /// [`RichLayouts::compose`](crate::richtext::block::RichLayouts::compose).
    pub fn composition(&self) -> Option<&Composition> {
        self.comp.as_ref()
    }

    /// A preedit from the input method, `None` for the empty one that ends it. `at` is the block
    /// the caret is in and its selection there (collapsed for a plain caret) at this moment: a
    /// composition that starts takes its block and range from it, and keeps them while it lasts
    /// whatever `at` becomes. An empty preedit with no composition, and a preedit that is the
    /// one already shown, are [`Unused`](ImeOutcome::Unused).
    pub fn preedit(&mut self, preedit: Option<Preedit>, at: (u64, Range<usize>)) -> ImeOutcome {
        match (preedit, &mut self.comp) {
            (Some(p), Some(c)) => {
                if c.preedit == p {
                    ImeOutcome::Unused
                } else {
                    c.preedit = p;
                    ImeOutcome::Composing
                }
            }
            (Some(p), None) => {
                let (block, replace) = ordered(at);
                self.comp = Some(Composition::new(block, replace, p));
                ImeOutcome::Composing
            }
            (None, _) => self.end(),
        }
    }

    /// Text the input method committed (or that arrived with no preedit: a dead key's accent,
    /// Win+. emoji). While composing it is the composition's text: the range is the one fixed
    /// at the start and the composition is over; an input method that ends the preedit first
    /// leaves no composition, and the text replaces `at`'s selection, which is the same range
    /// since nothing was applied. An empty text only ends a composition.
    pub fn commit(&mut self, text: &str, at: (u64, Range<usize>)) -> ImeOutcome {
        if text.is_empty() {
            return self.end();
        }
        let (block, replace) = match self.comp.take() {
            Some(c) => (c.block, c.replace),
            None => ordered(at),
        };
        ImeOutcome::Committed {
            block,
            replace,
            text: text.to_owned(),
        }
    }

    /// The input method stopped (`Event::ImeDisabled`): [`Ended`](ImeOutcome::Ended) if a
    /// composition was open, never a commit.
    pub fn disabled(&mut self) -> ImeOutcome {
        self.end()
    }

    /// The composition is dropped without applying it: the keyboard left the block, the block
    /// was edited by something else, a menu opened. The caller also calls
    /// `Cx::cancel_ime_composition` so the system forgets it too.
    pub fn cancel(&mut self) -> ImeOutcome {
        self.end()
    }

    fn end(&mut self) -> ImeOutcome {
        match self.comp.take() {
            Some(c) => ImeOutcome::Ended {
                block: c.block,
                replace: c.replace,
            },
            None => ImeOutcome::Unused,
        }
    }

    /// What one host event means, with `focused` whether the block has the keyboard and `at`
    /// as for [`preedit`](Self::preedit). An event that finds a composition and no focus cancels
    /// it, here and in the system; text and preedits are not the block's when it is not
    /// focused. Give it every event, before the application's own handling.
    #[cfg(feature = "host")]
    pub fn on_event<M: 'static>(
        &mut self,
        cx: &mut crate::host::Cx<'_, M>,
        focused: bool,
        event: &crate::host::Event,
        at: (u64, Range<usize>),
    ) -> ImeOutcome {
        let was = self.comp.is_some();
        let out = self.route(focused, event, at);
        if was && !focused {
            cx.cancel_ime_composition();
        }
        out
    }

    /// [`on_event`](Self::on_event) without the window.
    #[cfg(feature = "host")]
    pub(crate) fn route(
        &mut self,
        focused: bool,
        event: &crate::host::Event,
        at: (u64, Range<usize>),
    ) -> ImeOutcome {
        use crate::host::Event;
        if !focused {
            return self.cancel();
        }
        match event {
            Event::Preedit(p) => self.preedit(p.clone(), at),
            Event::Text(t) => self.commit(t, at),
            Event::ImeDisabled => self.disabled(),
            _ => ImeOutcome::Unused,
        }
    }
}

/// The rectangle to give `Cx::set_ime_focus` for a composition whose own place is `area`
/// (logical px from the window's client origin, e.g. [`RichBlock::ime_area`] plus the block's
/// origin) while only `viewport` of the composer is visible: `area` held inside `viewport`, so
/// the candidate list stays by the visible edge when the composition is scrolled out of view
/// instead of following it off the screen. An area larger than the viewport is cut to it.
/// `None` for an area with a size that is negative or a number that is not finite, and for a
/// viewport with no size, which a caller answers by giving the input method no place.
///
/// [`RichBlock::ime_area`]: crate::richtext::block::RichBlock::ime_area
pub fn candidate_area(area: Rect, viewport: Rect) -> Option<Rect> {
    let finite = |r: &Rect| [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite());
    if !finite(&area) || !finite(&viewport) || area.w < 0.0 || area.h < 0.0 {
        return None;
    }
    if viewport.w <= 0.0 || viewport.h <= 0.0 {
        return None;
    }
    let (w, h) = (area.w.min(viewport.w), area.h.min(viewport.h));
    Some(Rect::new(
        area.x.clamp(viewport.x, viewport.x + viewport.w - w),
        area.y.clamp(viewport.y, viewport.y + viewport.h - h),
        w,
        h,
    ))
}

#[cfg(test)]
#[path = "ime/tests.rs"]
mod tests;
