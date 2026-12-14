//! Shared semantic control activation and scroll-button panning for [`PathBar`].
//!
//! Used by pointer release, keyboard activation, and `a11y` activation so popup precedence and
//! validation are consistent across all three routes: while a chevron, overflow, or `FieldInput`
//! edit menu is open, the underlying Star/Up action is always suppressed (pointer and `a11y`
//! dismiss the open menu; keyboard `Enter` with no highlighted row stays owned by the active
//! menu).

use super::layout::{Layout, ScrollAnchor};
use super::model::PathBar;
use super::popup::OpenPopup;
use super::{Event, FocusTarget, Outcome};

/// Minimum pan step when clicking or activating a scroll indicator button in `Overflow::Scroll`.
pub(crate) const SCROLL_CLICK_MIN: f32 = 48.0;

impl<K: Clone + PartialEq, M: Clone> PathBar<K, M> {
    /// Single checked semantic-activation helper shared by pointer release, keyboard activation,
    /// and `a11y` activation.
    ///
    /// While any menu (chevron, overflow, or `FieldInput` edit menu) is open, the underlying
    /// Star/Up action is always suppressed (this helper dismisses the menu and returns
    /// [`Outcome::Redraw`]; in keyboard popup routing, `Enter` with no highlighted row stays owned
    /// by the active menu).
    pub(crate) fn activate_control(
        &mut self,
        layout: &Layout,
        target: FocusTarget,
    ) -> Outcome<K, M> {
        if self.editing && self.field_input.menu_open() {
            self.field_input.close_menu();
            self.reopen_completions_if_fresh();
            return Outcome::Redraw;
        }
        if matches!(
            self.popup,
            Some(OpenPopup::Chevron { .. } | OpenPopup::Overflow { .. })
        ) {
            if target == FocusTarget::Overflow {
                if self.is_overflow_open() {
                    self.close_popup();
                    return Outcome::Redraw;
                }
                self.close_popup();
                self.focused_item = Some(FocusTarget::Overflow);
                return self.open_overflow(layout);
            }
            self.close_popup();
            return Outcome::Redraw;
        }
        match target {
            FocusTarget::Up => {
                if self.show_up && self.up_enabled && layout.up_rect.is_some() {
                    if self.editing {
                        self.end_edit();
                    }
                    self.focused_item = Some(FocusTarget::Up);
                    Outcome::Event(Event::UpPressed)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::ScrollLeft => {
                if !self.editing && layout.scroll_left_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollLeft);
                    self.pan_scroll(layout, false)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::ScrollRight => {
                if !self.editing && layout.scroll_right_rect.is_some() {
                    self.focused_item = Some(FocusTarget::ScrollRight);
                    self.pan_scroll(layout, true)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Overflow => {
                if !self.editing && layout.overflow_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Overflow);
                    self.open_overflow(layout)
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Segment(i) => {
                if !self.editing
                    && layout.segment_rect(i).is_some()
                    && let Some(key) = self.segments.get(i).map(|s| s.key.clone())
                {
                    self.focused_item = Some(FocusTarget::Segment(i));
                    Outcome::Event(Event::SegmentActivated(key))
                } else {
                    Outcome::Unused
                }
            }
            FocusTarget::Star => {
                if self.show_star && layout.star_rect.is_some() {
                    self.focused_item = Some(FocusTarget::Star);
                    self.starred = !self.starred;
                    Outcome::Event(Event::StarToggled)
                } else {
                    Outcome::Unused
                }
            }
        }
    }

    pub(crate) fn pan_scroll(&mut self, layout: &Layout, right: bool) -> Outcome<K, M> {
        let step = (layout.scroll_view_rect.w * 0.6).max(SCROLL_CLICK_MIN);
        let target = if right {
            layout.scroll + step
        } else {
            layout.scroll - step
        };
        let next = target.clamp(0.0, layout.max_scroll);
        self.scroll_anchor = ScrollAnchor::Offset(next);
        Outcome::Redraw
    }
}
