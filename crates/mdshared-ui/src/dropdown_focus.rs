//! Focus after leaving a drop-down list with the keyboard. The caller owns the focus order,
//! the button's id and any returning list scope. It routes the dismissal before the form's
//! own Tab and Escape handling, and passes through the repeat bit from the window.
//! Deliberately not here: declaring focus stops, opening a scope, and drawing the list.

use super::{Dropdown, Outcome};
use crate::focus::Focus;
use crate::gfx::Rect;
use crate::keys::{KeyName, Mods};

/// Where the keyboard goes after a key that closes the list without choosing an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FocusAfter {
    /// Leave focus where it is.
    Stay,
    /// Return to the drop-down button after Escape.
    Button,
    /// Move once to the next Tab stop after Tab, wrapping if necessary.
    Next,
    /// Move once to the previous Tab stop after Shift+Tab, wrapping if necessary.
    Previous,
}

/// What the drop-down did with a key, and where the caller should put the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusKeyOutcome {
    /// The ordinary drop-down outcome, including whether the key was taken or chose an option.
    pub outcome: Outcome,
    /// Apply this instruction once, while handling the key that produced it.
    pub after: FocusAfter,
}

impl FocusAfter {
    /// Applies the focus instruction and reports whether it was handled. Give the button's
    /// focus id and either no scope, when the button keeps logical focus while the list is
    /// open, or the list's own scope opened with
    /// [flyout::open_scope_returning](crate::flyout::open_scope_returning) to that button.
    ///
    /// A supplied scope must be the innermost one and must return to the named button. If
    /// it cannot be closed, focus stays where it is and the answer is false. If closing it
    /// picks a fallback because the button is gone or no longer a Tab stop, traversal lands
    /// in the requested direction and stops there. With no list scope, Tab uses the button's
    /// place in the form even if it is no longer a Tab stop. If the button is gone, Tab
    /// starts at the first or last stop, and if there are no stops it returns false. Escape
    /// with no list scope returns false when the button cannot take Tab focus. A handled
    /// instruction shows the keyboard ring, even if the button is the only stop.
    /// [Stay](Self::Stay) does nothing and returns false.
    pub fn apply<K: Copy + Eq>(
        self,
        focus: &mut Focus<K>,
        button: K,
        list_scope: Option<K>,
    ) -> bool {
        let backwards = match self {
            Self::Stay => return false,
            Self::Button => None,
            Self::Next => Some(false),
            Self::Previous => Some(true),
        };
        if let Some(scope) = list_scope {
            if !focus.pop_returning_scope(scope, button, backwards) {
                return false;
            }
            if !focus.is_focused(button) {
                focus.key_used();
                return true;
            }
        }

        if let Some(backwards) = backwards {
            return focus.tab_from(Some(button), backwards);
        }
        if !focus.is_tab_stop(button) {
            return false;
        }
        focus.focus(button);
        focus.key_used();
        true
    }
}

impl<T> Dropdown<T> {
    /// Handles a key with the repeat bit from the original event. A fresh Tab or Shift+Tab
    /// closes an open list without choosing and asks to move focus once. Plain Escape closes
    /// it and asks to return to the button. Other modified Tab and Escape chords take the
    /// same route as [key](Self::key), with no focus instruction. A closed list leaves Tab
    /// and Escape to its caller.
    ///
    /// An open list consumes repeats of the focus dismissal chords without closing. After
    /// a fresh dismissal, repeats of that key are taken even with the list closed, until
    /// a fresh key anywhere in the form, window focus loss, or focus returning to the
    /// button. Before dispatching any fresh key, clear the previous dismissal with
    /// [reset_key_repeat](Self::reset_key_repeat), even if another control takes that key.
    /// Do the same on window focus loss or a return of focus. Route remaining dismissal
    /// repeats before ordinary form navigation, even after focus moved. Repeated
    /// activation follows the host route's rules, and repeated navigation and
    /// first-letter search work as in [key](Self::key).
    pub fn key_with_repeat(
        &mut self,
        field: Rect,
        key: &KeyName,
        mods: Mods,
        repeat: bool,
    ) -> FocusKeyOutcome {
        if !repeat {
            self.reset_key_repeat();
        }
        let after = if self.is_open() {
            match key {
                KeyName::Tab if !mods.ctrl && !mods.control && !mods.alt => {
                    if mods.shift {
                        FocusAfter::Previous
                    } else {
                        FocusAfter::Next
                    }
                }
                KeyName::Escape if mods.none() => FocusAfter::Button,
                _ => FocusAfter::Stay,
            }
        } else {
            FocusAfter::Stay
        };
        if repeat
            && (after != FocusAfter::Stay
                || self.is_dismissal_repeat(key)
                || self.suppresses_activation_repeat(key, mods))
        {
            return FocusKeyOutcome {
                outcome: Outcome::None,
                after: FocusAfter::Stay,
            };
        }

        let outcome = self.key(field, key, mods);
        if after != FocusAfter::Stay {
            self.dismissed_by = Some(key.clone());
        }
        FocusKeyOutcome { outcome, after }
    }

    /// Forgets the dismissal key held on the repeat-aware route. The form calls this
    /// before dispatching each fresh key, including keys handled by other widgets, and
    /// on window focus loss or when focus returns to the button.
    pub fn reset_key_repeat(&mut self) {
        self.dismissed_by = None;
        #[cfg(feature = "host")]
        {
            self.dismissal_focus_revision = None;
        }
    }

    fn is_dismissal_repeat(&self, key: &KeyName) -> bool {
        self.dismissed_by.as_ref() == Some(key)
    }

    /// A held activation key is taken only if the open list or closed field would use it.
    pub(super) fn suppresses_activation_repeat(&self, key: &KeyName, mods: Mods) -> bool {
        let alt_arrow = mods.alt && matches!(key, KeyName::Up | KeyName::Down);
        let activation =
            alt_arrow || matches!(key, KeyName::Enter | KeyName::Space | KeyName::F(4));
        let opens_closed = !self.options.is_empty()
            && ((alt_arrow && !mods.ctrl)
                || (*key == KeyName::F(4) && !mods.alt && !mods.ctrl)
                || (mods.none() && matches!(key, KeyName::Space | KeyName::Enter)));
        activation && (self.is_open() || opens_closed)
    }
}

#[cfg(feature = "host")]
mod host {
    use super::*;
    use crate::dropdown::{InputOutcome, input::key_outcome};
    use crate::host::{Button, Cx, Event};

    impl<T> Dropdown<T> {
        /// Clears a pending dismissal repeat on a fresh key or window focus loss.
        /// Observe those events on the last dropdown that dismissed its list before
        /// dispatching them, even when another control will handle them. This does not
        /// route input or affect focus. The hosted input route also observes events it
        /// receives and detects when focus returns to the button between calls.
        pub fn observe_key_event(&mut self, event: &Event) {
            if matches!(event, Event::Key(k) if !k.repeat)
                || matches!(
                    event,
                    Event::MenuKey { repeat: false, .. } | Event::Focus(false)
                )
            {
                self.reset_key_repeat();
            }
        }

        /// Routes a host event like [input_event](Self::input_event), with focus handling.
        /// Call first for the topmost open list, then offer key events to the dropdown that
        /// just dismissed its list so it can take any repeat, then route to the focused
        /// control. Before routing a fresh key anywhere in the form, call
        /// [observe_key_event](Self::observe_key_event) on the pending dropdown. Stop on a
        /// taken event. A focus dismissal returns [InputOutcome::Redraw],
        /// and a press on the field focuses the button with pointer modality and returns
        /// [InputOutcome::Focus].
        ///
        /// Give the field's current rectangle, the button's id, and the optional returning
        /// list scope described by [FocusAfter::apply]. An event that closes the list also
        /// closes its returning scope. If the supplied scope is covered or returns to a
        /// different widget, events leave the list open and are unused. Window focus loss
        /// and capture loss still cancel any held press. The caller opens the scope and
        /// unwinds it for programmatic closes. For a resize, give the new field rectangle
        /// and place the menu before its next pointer hit. Broadcast window focus loss and
        /// lost presses from the innermost scope out. Like [input_event](Self::input_event)
        /// this call asks for redraw when needed.
        pub fn input_event_with_focus<K: Copy + Eq, M: 'static>(
            &mut self,
            cx: &mut Cx<'_, M>,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            event: &Event,
        ) -> InputOutcome<usize> {
            let (outcome, redraw) = self.route_with_focus(field, focus, button, list_scope, event);
            if redraw || outcome.redraw() {
                cx.request_redraw_all();
            }
            outcome
        }

        /// The focus adapter's route, also usable in tests without a window.
        fn route_with_focus<K: Copy + Eq>(
            &mut self,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            event: &Event,
        ) -> (InputOutcome<usize>, bool) {
            self.observe_key_event(event);
            let focused = focus.is_focused(button);
            if focused
                && self
                    .dismissal_focus_revision
                    .is_some_and(|revision| revision != focus.current_revision())
            {
                self.reset_key_repeat();
            }

            if matches!(event, Event::Resize { .. }) {
                self.set_field(field);
            }
            let open = self.is_open();
            if open
                && let Some(scope) = list_scope
                && !focus.has_top_returning_scope(scope, button)
            {
                let redraw = matches!(
                    event,
                    Event::Focus(false)
                        | Event::PressLost {
                            button: Button::Left
                        }
                ) && self.cancel();
                return (InputOutcome::Unused, redraw);
            }
            let mut after = FocusAfter::Stay;
            let (outcome, redraw) = match event {
                Event::Key(k)
                    if let Some(key) = &k.name
                        && (open || focused || (k.repeat && self.is_dismissal_repeat(key))) =>
                {
                    let result = self.key_with_repeat(field, key, k.mods, k.repeat);
                    after = result.after;
                    (key_outcome(result.outcome), false)
                }
                _ => self.route(field, focused, event),
            };
            if outcome == InputOutcome::Focus {
                focus.focus(button);
            } else if after != FocusAfter::Stay {
                after.apply(focus, button, list_scope);
                self.dismissal_focus_revision = Some(focus.current_revision());
            } else if open
                && !self.is_open()
                && let Some(scope) = list_scope
            {
                focus.pop_returning_scope(scope, button, None);
            }
            (outcome, redraw)
        }
    }

    #[cfg(test)]
    #[path = "../dropdown_focus_host_tests.rs"]
    mod tests;
}

#[cfg(test)]
#[path = "dropdown_focus_tests.rs"]
mod tests;
