//! The window host's side of a [`ScrollArea`]'s bars: the pointer events and the repeat's timer.

#[cfg(test)]
use std::time::Instant;

use super::ScrollArea;
use crate::gfx::Rect;
use crate::host::{Cx, Event};
use crate::scroll::BarOutcome;

impl ScrollArea {
    /// Takes one event of the window for the bars of `area` ([`scroll::BarPointer::input_event`]):
    /// the left press, the move, the release, the pointer leaving, and a lost press or focus,
    /// with the repeat's timer set and cancelled for you. Give every pointer event to this first
    /// and pass on only those whose outcome is not `over`; draw again when it says `redraw`
    /// (the window is already asked to).
    ///
    /// [`scroll::BarPointer::input_event`]: crate::scroll::BarPointer::input_event
    pub fn input_event<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        area: Rect,
        event: &Event,
    ) -> BarOutcome {
        let bars = self.bars(area);
        self.pointer
            .input_event(cx, &mut self.viewport, bars, event)
    }

    /// Answers the host's timer `name` (the repeat of a held track); any other name is nothing.
    pub fn on_timer<M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        area: Rect,
        name: &str,
    ) -> BarOutcome {
        let bars = self.bars(area);
        self.pointer.on_timer(cx, &mut self.viewport, bars, name)
    }

    /// The route without a window: the clock is given.
    #[cfg(test)]
    pub(crate) fn route(&mut self, area: Rect, now: Instant, event: &Event) -> BarOutcome {
        let bars = self.bars(area);
        self.pointer.route(&mut self.viewport, bars, now, event)
    }
}
