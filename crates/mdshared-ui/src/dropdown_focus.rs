//! Focus after leaving a drop-down list with the keyboard. The caller owns the focus order,
//! the button's id and any returning list scope. It routes the dismissal before the form's
//! own Tab and Escape handling, and passes through the repeat bit from the window.
//! Deliberately not here: declaring focus stops, opening a scope, and drawing the list.

use super::{Dropdown, Outcome};
use crate::focus::Focus;
use crate::gfx::Rect;
use crate::keys::{KeyName, Mods};

enum ListScopeIssue {
    /// Another scope covers the list, which stays open.
    Covered,
    /// The scope is missing or has the wrong anchor, so the caller closes the list.
    Invalid,
}

/// The key that closed a list, using the identities available to its input route.
#[derive(PartialEq, Eq)]
pub(super) enum DismissalKey {
    Named(KeyName),
    #[cfg(feature = "host")]
    Menu,
    /// The host has no stable identity for a key without a name. Take nameless
    /// repeats as a group until the next fresh key or another latch reset.
    #[cfg(feature = "host")]
    Unnamed,
}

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
#[non_exhaustive]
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

    /// Handles focus after the list has closed. Ordinary choices and outside dismissals
    /// return focus through the owned scope, while keyboard dismissals also act on the key.
    fn finish_list_close<K: Copy + Eq>(
        self,
        focus: &mut Focus<K>,
        button: K,
        list_scope: Option<K>,
    ) {
        if self != Self::Stay {
            self.apply(focus, button, list_scope);
        } else if let Some(scope) = list_scope {
            focus.pop_returning_scope(scope, button, None);
        }
    }
}

impl<T> Dropdown<T> {
    /// Handles a key with the repeat bit from the original event. A fresh Tab or Shift+Tab
    /// closes an open list without choosing and asks to move focus once. Plain Escape closes
    /// it and asks to return to the button. Other modified Tab and Escape chords take the
    /// same route as [key](Self::key), with no focus instruction. A closed list leaves Tab
    /// and Escape to its caller.
    ///
    /// Use [key_with_focus](Self::key_with_focus) if the list owns a returning focus scope.
    /// This method changes only the dropdown, so it cannot check whether that scope is
    /// currently covered.
    ///
    /// An open list takes repeated dismissal keys without closing. After a fresh
    /// dismissal, it also takes repeats with the list closed until the latch clears.
    /// Automatic clearing on focus returning to the button belongs to the hosted route.
    /// For model routing, before dispatching every fresh key the form must call
    /// [reset_key_repeat](Self::reset_key_repeat) on each dropdown whose
    /// [has_pending_dismissal](Self::has_pending_dismissal) returns true, even if
    /// another control takes the key. Clear those latches on
    /// window focus loss and when the button regains focus in a later event.
    /// Offer remaining dismissal repeats before ordinary form navigation. Repeated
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
            self.dismissed_by = Some(DismissalKey::Named(key.clone()));
        }
        FocusKeyOutcome { outcome, after }
    }

    /// Handles a model key and applies its focus instruction in one call. Pass the original
    /// event's repeat bit and either the list's returning scope or None. Use this method
    /// for a list opened with [open_scope_returning](crate::flyout::open_scope_returning).
    ///
    /// Use the same scope id throughout an opening. Until the helper first sees that
    /// scope on the stack, a missing scope is treated like `None`. Route to a waiting
    /// list only while the list's containing scope is active. After the list scope opens,
    /// a covered list stays open and returns [Outcome::Unused] so the covering popup
    /// can handle the key.
    /// If a previously seen scope disappears or the top scope has the wrong or a missing
    /// return anchor, the list closes and takes the key with [Outcome::Redraw].
    /// Check [is_open](Self::is_open) after a redraw to tell whether the list closed.
    /// The choice and focus stay as they were, and repeats of that key are taken until
    /// the dismissal latch clears. Debug builds log the invalid pairing. The owner of
    /// any remaining scope is responsible for closing it.
    ///
    /// The form handles repeat expiry as in [key_with_repeat](Self::key_with_repeat).
    #[allow(clippy::too_many_arguments)] // The key and field plus the caller's focus context.
    pub fn key_with_focus<K: Copy + Eq>(
        &mut self,
        field: Rect,
        key: &KeyName,
        mods: Mods,
        repeat: bool,
        focus: &mut Focus<K>,
        button: K,
        list_scope: Option<K>,
    ) -> Outcome {
        let open = self.is_open();
        let list_scope = match self.list_scope_for_input(focus, button, list_scope) {
            Ok(scope) => scope,
            Err(ListScopeIssue::Covered) => {
                if !repeat {
                    self.reset_key_repeat();
                }
                return Outcome::Unused;
            }
            Err(ListScopeIssue::Invalid) => {
                self.close_invalid_scope();
                self.dismissed_by = Some(DismissalKey::Named(key.clone()));
                return Outcome::Redraw;
            }
        };
        let result = self.key_with_repeat(field, key, mods, repeat);
        if open && !self.is_open() {
            result.after.finish_list_close(focus, button, list_scope);
        }
        result.outcome
    }

    /// Reports whether a held dismissal key can still be taken on the repeat-aware
    /// route. The form can use this to find which dropdowns to notify before dispatching
    /// a fresh key or when the window loses focus. Reading it leaves the latch as it was.
    pub fn has_pending_dismissal(&self) -> bool {
        self.dismissed_by.is_some()
    }

    /// Forgets the dismissal key held on the repeat-aware route. Before dispatching
    /// each fresh key, the form calls this on each dropdown whose
    /// [has_pending_dismissal](Self::has_pending_dismissal) returns true, including
    /// when another widget handles the key. Also call on window focus loss or
    /// when the button regains focus in a later event.
    pub fn reset_key_repeat(&mut self) {
        self.dismissed_by = None;
        #[cfg(feature = "host")]
        {
            self.dismissal_focus_revision = None;
        }
    }

    /// Finds the scope to use for this event or reports why input cannot reach it.
    /// The host can still check pointer motion against the open list before closing it.
    fn list_scope_for_input<K: Copy + Eq>(
        &mut self,
        focus: &Focus<K>,
        button: K,
        list_scope: Option<K>,
    ) -> Result<Option<K>, ListScopeIssue> {
        let Some(scope) = list_scope.filter(|_| self.is_open()) else {
            return Ok(None);
        };
        if focus.has_top_returning_scope(scope, button) {
            self.list_scope_seen = true;
            return Ok(Some(scope));
        }
        if focus.scope_is_covered(scope) {
            self.list_scope_seen = true;
            return Err(ListScopeIssue::Covered);
        }
        if !self.list_scope_seen && focus.scope() != Some(scope) {
            return Ok(None);
        }
        Err(ListScopeIssue::Invalid)
    }

    /// Closes a list with an invalid scope and clears its previous dismissal key.
    fn close_invalid_scope(&mut self) {
        #[cfg(debug_assertions)]
        {
            use std::io::Write as _;
            let _ = writeln!(
                std::io::stderr().lock(),
                "mdshared-ui dropdown: closing the list because the supplied focus scope is missing or does not return to its button"
            );
        }
        self.close();
        self.reset_key_repeat();
    }

    fn is_dismissal_repeat(&self, key: &KeyName) -> bool {
        matches!(&self.dismissed_by, Some(DismissalKey::Named(held)) if held == key)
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

    impl DismissalKey {
        fn from_event(event: &Event) -> Option<(Self, bool)> {
            match event {
                Event::Key(k) => {
                    Some((k.name.clone().map_or(Self::Unnamed, Self::Named), k.repeat))
                }
                Event::MenuKey { repeat, .. } => Some((Self::Menu, *repeat)),
                _ => None,
            }
        }
    }

    impl<T> Dropdown<T> {
        /// Clears a pending dismissal repeat on a fresh key or window focus loss.
        /// Observe those events on each dropdown whose
        /// [has_pending_dismissal](Self::has_pending_dismissal) returns true before
        /// dispatching them, even when another control will handle them. This leaves
        /// input and focus for the form to route. The hosted input route observes events
        /// it receives and detects when focus returns to the button between calls.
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
        /// [observe_key_event](Self::observe_key_event) on each dropdown whose
        /// [has_pending_dismissal](Self::has_pending_dismissal) returns true.
        /// Stop on a taken event. A focus dismissal returns [InputOutcome::Redraw],
        /// and a press on the field focuses the button with pointer modality and returns
        /// [InputOutcome::Focus].
        ///
        /// Give the field's current rectangle, the button's id, and the optional returning
        /// list scope described by [FocusAfter::apply]. Use the same scope id throughout
        /// an opening. Until the helper first sees the scope on the stack, a missing
        /// scope is treated like `None`. Route to a waiting list only while the list's
        /// containing scope is active. Closing the list also closes its valid returning
        /// scope. A covered scope keeps the list open and events are unused. If a seen
        /// scope disappears or the top scope has an invalid return anchor, the helper
        /// closes just the list. It takes the same events an open list would, including
        /// all button presses and wheel events. A taken event returns [InputOutcome::Redraw].
        /// Other events pass through as [InputOutcome::Unused] with a redraw request.
        /// A closing key is latched for repeat suppression, including the Menu key and
        /// keys without a name. Debug builds log a diagnostic. The owner of any
        /// remaining scope closes it. Window focus loss and capture loss still cancel
        /// any held press. The caller opens the scope and unwinds it for programmatic
        /// closes. For a resize, give the new field rectangle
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
            let (outcome, redraw, sync_timer) =
                self.route_with_focus_tracked(field, focus, button, list_scope, cx.now(), event);
            if sync_timer {
                self.apply_bar_timer(cx);
            }
            if redraw || outcome.redraw() {
                cx.request_redraw_all();
            }
            outcome
        }

        /// The focus adapter's route, also usable in tests without a window.
        #[cfg(test)]
        fn route_with_focus<K: Copy + Eq>(
            &mut self,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            event: &Event,
        ) -> (InputOutcome<usize>, bool) {
            let now = std::time::Instant::now();
            let (outcome, redraw, _) =
                self.route_with_focus_tracked(field, focus, button, list_scope, now, event);
            (outcome, redraw)
        }

        #[cfg(test)]
        fn route_with_focus_and_timers<K: Copy + Eq>(
            &mut self,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            now: std::time::Instant,
            timers: &mut crate::host::timers::NamedTimers,
            event: &Event,
        ) -> (InputOutcome<usize>, bool) {
            let (outcome, redraw, sync_timer) =
                self.route_with_focus_tracked(field, focus, button, list_scope, now, event);
            if sync_timer {
                self.sync_bar_timers(timers);
            }
            (outcome, redraw)
        }

        fn route_with_focus_tracked<K: Copy + Eq>(
            &mut self,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            now: std::time::Instant,
            event: &Event,
        ) -> (InputOutcome<usize>, bool, bool) {
            let covered = self.is_open()
                && list_scope.is_some_and(|scope| {
                    !focus.has_top_returning_scope(scope, button) && focus.scope_is_covered(scope)
                });
            let (outcome, redraw) =
                self.route_with_focus_at(field, focus, button, list_scope, now, event);
            // A covered list never touches the shared BAR_TIMER unless it just cancelled its own
            // held press.
            (outcome, redraw, !covered || redraw)
        }

        fn route_with_focus_at<K: Copy + Eq>(
            &mut self,
            field: Rect,
            focus: &mut Focus<K>,
            button: K,
            list_scope: Option<K>,
            now: std::time::Instant,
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
            let list_scope = match self.list_scope_for_input(focus, button, list_scope) {
                Ok(scope) => scope,
                Err(ListScopeIssue::Covered) => {
                    let lost_press = matches!(
                        event,
                        Event::Focus(false)
                            | Event::PressLost {
                                button: Button::Left,
                            }
                            | Event::Release {
                                button: Button::Left,
                                ..
                            }
                    );
                    return (InputOutcome::Unused, lost_press && self.cancel());
                }
                Err(ListScopeIssue::Invalid) => {
                    let taken = match event {
                        Event::PointerMove { .. } => {
                            self.route(field, focused, now, event).0.taken()
                        }
                        Event::Key(_)
                        | Event::MenuKey { .. }
                        | Event::Text(_)
                        | Event::Preedit(_)
                        | Event::Wheel { .. }
                        | Event::Press { .. }
                        | Event::Release {
                            button: Button::Left,
                            ..
                        } => true,
                        _ => false,
                    };
                    self.close_invalid_scope();
                    if let Some((key, _)) = DismissalKey::from_event(event) {
                        self.dismissed_by = Some(key);
                        self.dismissal_focus_revision = Some(focus.current_revision());
                    }
                    return if taken {
                        (InputOutcome::Redraw, false)
                    } else {
                        (InputOutcome::Unused, true)
                    };
                }
            };
            if self.has_pending_dismissal()
                && let Some((key, true)) = DismissalKey::from_event(event)
                && self.dismissed_by.as_ref() == Some(&key)
            {
                return (InputOutcome::Taken, false);
            }
            let mut after = FocusAfter::Stay;
            let (outcome, redraw) = match event {
                Event::Key(k)
                    if let Some(key) = &k.name
                        && (open || focused) =>
                {
                    let result = self.key_with_repeat(field, key, k.mods, k.repeat);
                    after = result.after;
                    (key_outcome(result.outcome), false)
                }
                _ => self.route(field, focused, now, event),
            };
            if outcome == InputOutcome::Focus {
                focus.focus(button);
            } else if open && !self.is_open() {
                after.finish_list_close(focus, button, list_scope);
                if after != FocusAfter::Stay {
                    self.dismissal_focus_revision = Some(focus.current_revision());
                }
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
