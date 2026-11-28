//! Reconcile winit's parent-window focus events with the native focus at the end of a turn.
//! The caller supplies the native facts; this state machine never asks the system.

use crate::child_window::Id;
use crate::keys::Mods;

#[derive(Default)]
pub(super) struct ChildFocus {
    owner: Option<Id>,
    losing: bool,
    empty: bool,
    last_mods: Mods,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Changes {
    pub(super) mods: Option<Mods>,
    pub(super) focus: Option<bool>,
    /// Outer None: no change. Inner None: the child no longer holds focus.
    pub(super) child: Option<Option<Id>>,
}

impl ChildFocus {
    pub(super) fn pending(&self) -> bool {
        self.losing || self.empty || self.owner.is_some()
    }

    pub(super) fn losing(&mut self) {
        self.losing = true;
    }

    /// True when this is a return from a child and there is no new whole-window gain to send.
    pub(super) fn gained(&mut self, focused: bool) -> bool {
        self.losing = false;
        focused && self.owner.is_some()
    }

    /// Winit sends its empty modifiers before Focused(false). Put them aside until we can
    /// tell a real release from that reset. Nonempty modifier events still go through.
    pub(super) fn modifiers(&mut self, mods: Mods) -> bool {
        self.last_mods = mods;
        self.empty = mods.none();
        self.empty
    }

    pub(super) fn flush_before_input(&self) -> bool {
        self.empty && !self.losing
    }

    pub(super) fn settle(
        &mut self,
        child: Option<Id>,
        parent_focused: bool,
        was_focused: bool,
        mods: Mods,
    ) -> Changes {
        let old = std::mem::replace(&mut self.owner, child);
        let losing = std::mem::take(&mut self.losing);
        let empty = std::mem::take(&mut self.empty);
        let lost = child.is_none() && !parent_focused && (losing || old.is_some());
        let regained_parent = old.is_some() && child.is_none() && parent_focused;
        let mods = if lost || (empty && child.is_none()) {
            Some(Mods::default())
        } else if regained_parent && self.last_mods != mods {
            // Winit might not repeat its empty state on the way back from a child.
            Some(self.last_mods)
        } else {
            None
        };
        Changes {
            mods,
            focus: if lost {
                Some(false)
            } else if child.is_some() && !was_focused {
                Some(true)
            } else {
                None
            },
            child: (old != child).then_some(child),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_to_a_child_does_not_lose_window_focus_or_clear_modifiers() {
        let mut focus = ChildFocus::default();
        let held = Mods {
            ctrl: true,
            ..Mods::default()
        };
        assert!(focus.modifiers(Mods::default()));
        focus.losing();
        assert!(!focus.flush_before_input());
        assert_eq!(
            focus.settle(Some(Id(3)), false, true, held),
            Changes {
                child: Some(Some(Id(3))),
                ..Changes::default()
            }
        );
        assert_eq!(
            focus.settle(Some(Id(3)), false, true, held),
            Changes::default()
        );
        assert!(focus.gained(true));
        assert_eq!(
            focus.settle(None, true, true, held),
            Changes {
                child: Some(None),
                mods: Some(Mods::default()),
                focus: None
            }
        );
    }

    #[test]
    fn leaving_the_whole_window_while_a_child_had_focus_is_a_real_loss() {
        let mut focus = ChildFocus::default();
        focus.losing();
        focus.settle(Some(Id(3)), false, true, Mods::default());
        assert_eq!(
            focus.settle(None, false, true, Mods::default()),
            Changes {
                mods: Some(Mods::default()),
                focus: Some(false),
                child: Some(None)
            }
        );
        assert_eq!(
            focus.settle(None, false, false, Mods::default()),
            Changes::default()
        );
        assert_eq!(
            focus.settle(Some(Id(3)), false, false, Mods::default()),
            Changes {
                focus: Some(true),
                child: Some(Some(Id(3))),
                mods: None
            }
        );
    }

    #[test]
    fn an_empty_modifier_event_without_a_focus_loss_still_reaches_the_parent() {
        let mut focus = ChildFocus::default();
        assert!(focus.modifiers(Mods::default()));
        assert!(focus.flush_before_input());
        assert_eq!(
            focus.settle(None, true, true, Mods::default()),
            Changes {
                mods: Some(Mods::default()),
                ..Changes::default()
            }
        );
        focus.modifiers(Mods::default());
        focus.losing();
        assert_eq!(
            focus.settle(None, false, true, Mods::default()),
            Changes {
                mods: Some(Mods::default()),
                focus: Some(false),
                child: None
            }
        );
    }
}
