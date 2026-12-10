//! A light-dismiss popover: a [`Flyout`] that closes by itself on a press outside it, on a press
//! on its anchor, on Escape, and when the window or a native child window takes the keyboard.
//!
//! [`Flyout`] answers what a press or a key is ([`flyout::Outcome`](super::Outcome)) and leaves
//! the policy to the application: a press outside "may go on" to what is under it. A popover
//! applies the policy most applications want, so that a click that dismisses it never also acts:
//!
//! - A press outside closes it and is **consumed**: the application does not pass it on. Its
//!   release is kept from what is under the pointer too ([`Outcome::Swallowed`], once). An
//!   application that has always passed that press on opts in with
//!   [`pass_through_outside`](Popover::pass_through_outside), and gets
//!   `Closed { pass_on: true, .. }`.
//! - A press on the anchor closes it and is always consumed, with its release, so that an anchor
//!   that acts on its release does not open the popover again at once (WinUI's rule).
//! - A press on the card is [`Outcome::Inside`]: the content's.
//! - Escape closes it, once: not an auto-repeat of the key, and not while something inside it
//!   has its own use for Escape (`inner_open`, below). The repeats of the Escape that closed it
//!   are [`Outcome::Swallowed`] until another key or a press, so a held Escape does not go on
//!   to close what is under the popover.
//! - [`focus_lost`](Popover::focus_lost) and [`child_focus`](Popover::child_focus) close it:
//!   the window went to the background, or the user clicked into a native child (a web view)
//!   that is not part of the card.
//!
//! The model keeps nothing of the focus: the application opens a focus scope for the card with
//! [`open_scope_returning`](super::open_scope_returning) and closes it with
//! [`close_scope`](super::close_scope) whenever an [`Outcome::Closed`] comes (before it passes a
//! pass-through press on, so that a focus the press gives to what is under it stays there).
//! Tab stays the application's too: [`Focus::tab`](crate::focus::Focus::tab) wraps inside the
//! open scope, and [`Popover::key`] answers [`Outcome::Unused`] for it.
//!
//! # `inner_open`: compute it before the content sees the event
//!
//! Escape belongs to the innermost thing that is open. A content that opens something of its own
//! (a combo box's list, a text field's edit menu, an input method's composition) closes that
//! with Escape, and the popover must stay. The application says so with `inner_open`: **true
//! when any of those is open at the moment the key arrives**. Work it out before the event is
//! routed to the content (`combo.is_open() || input.menu_open() || composing`), or route the
//! content first and do not pass an event it took to [`Popover::key`]. Computed after the
//! content has handled the Escape, the list is already closed, `inner_open` is false, and one
//! Escape closes both the list and the popover. With `inner_open` true the Escape is
//! [`Outcome::Unused`] and the popover stays open; the next Escape closes it.
//!
//! # The press that dismissed it, and a second click
//!
//! A consumed dismiss press could still be the first half of a double click: a quick second
//! press at the same place reaches the window host's counter with `clicks` 2. With the `host`
//! feature [`Popover::on_event`] calls [`Cx::forget_click`](crate::host::Cx::forget_click) for
//! a consumed dismiss press, so the next press counts as 1.
//!
//! # Per frame
//!
//! Place the flyout every frame before a press is passed in ([`Flyout::place_in`], after
//! [`Flyout::set_anchor`]): a press before the first placement is [`Outcome::Anchor`] on the
//! anchor and [`Outcome::Outside`] elsewhere, as the card has no rectangle yet. A closed
//! popover is kept, not dropped, until the dismissing release or `PressLost` and for as long as
//! its exit is drawn (about 167 ms, `anim::fluent::EXIT`), so it can swallow that release:
//! while closed every press and key is [`Outcome::Unused`], [`route_pointer`](Popover::route_pointer)
//! is not `over`, and only the two latches answer. F6 is not the popover's: while the focus
//! scope is open [`Focus::next_group`](crate::focus::Focus::next_group) does nothing, so close
//! the popover before moving between panes.
//!
//! # Drawing and the reader
//!
//! There is no look and no drawing function here. Draw the card with
//! [`draw_card_animated`](super::draw_card_animated) over the popover's [`flyout`](Popover::flyout),
//! timed by `anim::document::MENU.transient()`, or draw it yourself. For a reader the card is
//! [`a11y::dialog`](crate::a11y::dialog) with `modal` false, with the content as its children;
//! nothing behind it is hidden, since the window can still be used. The anchor is a
//! [`a11y::button`](crate::a11y::button) with `set_expanded(open)` and
//! `set_has_popup(HasPopup::Dialog)` (through the re-exported `a11y::accesskit`).
//!
//! Deliberately not here: a modal popover (that is a dialog), any timing or colour, the wheel
//! (a wheel turn over the card is the content's, and the application decides what happens
//! elsewhere), a pointer that leaves closing it, and the focus (above).

use super::{Flyout, Outcome as FlyoutOutcome};
use crate::keys::KeyName;
use crate::popup::PointerOutcome;

/// Why a popover closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Dismiss {
    /// A press away from the card and the anchor.
    Outside,
    /// A press on the anchor.
    Anchor,
    /// Escape.
    Escape,
    /// The window lost the keyboard.
    FocusLost,
    /// A native child window of the window took the keyboard.
    ChildFocus,
}

/// What an event did to a [`Popover`]. See the [module](self) for what the application does with
/// each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// A press on the card: the content's.
    Inside,
    /// Not the popover's: any key but a dismissing Escape (Tab included), a press that is not a
    /// number, a release nothing is waiting for, and everything while it is closed. Hand it on.
    Unused,
    /// The release of a press the popover consumed, or a repeat of the Escape that closed it:
    /// drop the event, it is not for what is under the popover.
    Swallowed,
    /// The popover closed, for `why`: drop it (after its exit), close its focus scope, and
    /// redraw. `pass_on` is true only for a press outside with
    /// [`pass_through_outside`](Popover::pass_through_outside): that press goes on to what is
    /// under it. Any other close keeps the event from everything else.
    #[non_exhaustive]
    Closed { why: Dismiss, pass_on: bool },
}

/// A flyout that dismisses itself. See the [module](self).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Popover {
    flyout: Flyout,
    open: bool,
    pass_through: bool,
    /// The release of the press that closed it is still to come.
    swallow_release: bool,
    #[cfg(feature = "host")]
    release_button: Option<crate::host::Button>,
    /// Repeats of the Escape that closed it are still to come.
    swallow_escape: bool,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for Popover {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl Popover {
    /// An open popover on `flyout`. A press outside it is consumed; see
    /// [`pass_through_outside`](Self::pass_through_outside).
    pub fn new(flyout: Flyout) -> Popover {
        Popover {
            flyout,
            open: true,
            pass_through: false,
            swallow_release: false,
            #[cfg(feature = "host")]
            release_button: None,
            swallow_escape: false,
        }
    }

    /// The same popover whose dismissing press outside goes on to what is under it when `on`
    /// (`Closed { pass_on: true, .. }`), instead of being consumed, which is the default. A
    /// press on the anchor is consumed either way.
    pub fn pass_through_outside(mut self, on: bool) -> Self {
        self.pass_through = on;
        self
    }

    /// The flyout: its card for drawing and placing.
    pub fn flyout(&self) -> &Flyout {
        &self.flyout
    }

    /// The flyout, to set its anchor and place it each frame.
    pub fn flyout_mut(&mut self) -> &mut Flyout {
        &mut self.flyout
    }

    /// Whether it is open: false after it closed, until [`open`](Self::open).
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens it again, and forgets what was still to be swallowed from the last close.
    pub fn open(&mut self) {
        self.open = true;
        self.swallow_release = false;
        self.swallow_escape = false;
    }

    /// Closes it for a reason of the content's (its Done or Cancel button), swallowing nothing.
    /// Returns whether it was open.
    pub fn close(&mut self) -> bool {
        std::mem::replace(&mut self.open, false)
    }

    /// A press of any button at `x`, `y`. On the card: [`Outcome::Inside`]. Outside it or on the
    /// anchor: it closes, as [`Outcome::Closed`]; the release is then swallowed unless the press
    /// was passed on. A point that is not a number is [`Outcome::Unused`]. Every new press
    /// clears a pending release; closed, it is [`Outcome::Unused`] and Escape repeats are over.
    pub fn press(&mut self, x: f32, y: f32) -> Outcome {
        self.swallow_release = false;
        #[cfg(feature = "host")]
        {
            self.release_button = None;
        }
        if !self.open {
            self.swallow_escape = false;
            return Outcome::Unused;
        }
        let (why, pass_on) = match self.flyout.pointer_down(x, y) {
            FlyoutOutcome::Inside => {
                self.swallow_escape = false;
                return Outcome::Inside;
            }
            FlyoutOutcome::Outside => (Dismiss::Outside, self.pass_through),
            FlyoutOutcome::Anchor => (Dismiss::Anchor, false),
            _ => return Outcome::Unused,
        };
        self.open = false;
        self.swallow_escape = false;
        self.swallow_release = !pass_on;
        Outcome::Closed { why, pass_on }
    }

    /// A button-aware press, with the same policy as [`press`](Self::press). A consumed
    /// dismissal remembers `button` for [`release_of`](Self::release_of). A different button
    /// leaves a pending dismissal release in place.
    #[cfg(feature = "host")]
    pub fn press_of(&mut self, x: f32, y: f32, button: crate::host::Button) -> Outcome {
        let pending = self
            .release_button
            .filter(|&b| self.swallow_release && b != button);
        let out = self.press(x, y);
        if let Some(previous) = pending {
            self.swallow_release = true;
            self.release_button = Some(previous);
        } else if self.swallow_release {
            self.release_button = Some(button);
        }
        out
    }

    /// The release of a button: [`Outcome::Swallowed`] once after a press the popover consumed
    /// while closing, else [`Outcome::Unused`].
    pub fn release(&mut self) -> Outcome {
        #[cfg(feature = "host")]
        {
            self.release_button = None;
        }
        if std::mem::replace(&mut self.swallow_release, false) {
            Outcome::Swallowed
        } else {
            Outcome::Unused
        }
    }

    /// Releases `button`, swallowing it only when it dismissed the popover. A press made
    /// through the buttonless API accepts any button for compatibility.
    #[cfg(feature = "host")]
    pub fn release_of(&mut self, button: crate::host::Button) -> Outcome {
        if self.release_button.is_some_and(|b| b != button) {
            return Outcome::Unused;
        }
        self.release()
    }

    /// A key, `repeat` for an auto-repeat of a held one, and `inner_open` for whether something
    /// inside the card has its own use for Escape right now (see the [module](self): compute it
    /// before the content has seen the key). Escape closes it when it is not a repeat and
    /// nothing inner is open; every other key is [`Outcome::Unused`], Tab too. While closed, a
    /// repeat of the Escape that closed it is [`Outcome::Swallowed`] until a key that is not a
    /// repeat.
    pub fn key(&mut self, key: &KeyName, repeat: bool, inner_open: bool) -> Outcome {
        if !self.open {
            if self.swallow_escape && repeat && *key == KeyName::Escape {
                return Outcome::Swallowed;
            }
            if !repeat {
                self.swallow_escape = false;
            }
            return Outcome::Unused;
        }
        if *key == KeyName::Escape && !repeat && !inner_open {
            self.open = false;
            self.swallow_escape = true;
            return Outcome::Closed {
                why: Dismiss::Escape,
                pass_on: false,
            };
        }
        Outcome::Unused
    }

    /// The window lost the keyboard: closes it, for [`Dismiss::FocusLost`]. Closed already, or
    /// `inner_open` or not, it is as it is: [`Outcome::Unused`] when closed.
    pub fn focus_lost(&mut self) -> Outcome {
        self.dismissed(Dismiss::FocusLost)
    }

    /// A native child window took the keyboard (a click into a web view): closes it, for
    /// [`Dismiss::ChildFocus`]. [`Outcome::Unused`] when closed.
    pub fn child_focus(&mut self) -> Outcome {
        self.dismissed(Dismiss::ChildFocus)
    }

    fn dismissed(&mut self, why: Dismiss) -> Outcome {
        if !self.open {
            return Outcome::Unused;
        }
        self.open = false;
        Outcome::Closed {
            why,
            pass_on: false,
        }
    }

    /// The press was lost (the window lost the keyboard with a button held, so no release is
    /// coming): forgets the release it was waiting to swallow. Returns whether it was waiting
    /// for one.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        #[cfg(feature = "host")]
        {
            self.release_button = None;
        }
        std::mem::replace(&mut self.swallow_release, false)
    }

    /// What a pointer move or a wheel turn at `x`, `y` meant to the popover: `over` only on the
    /// card, while it is open. Closed, or on the anchor or beside the card, it is over nothing.
    pub fn route_pointer(&self, x: f32, y: f32) -> PointerOutcome {
        if self.open && self.flyout.contains(x, y) {
            PointerOutcome::new(true, false)
        } else {
            PointerOutcome::default()
        }
    }
}

#[cfg(feature = "host")]
mod hosted {
    use super::{Outcome, Popover};
    use crate::host::{Cx, Event, KeyPress};

    impl Popover {
        /// Routes a host [`Event`] through the popover in one call and asks for a redraw when it
        /// closes. A press goes to [`press`](Self::press) (a press while `inner_open` is
        /// [`Outcome::Unused`]: the content has a menu or list open that the press dismisses
        /// first), a release to [`release_of`](Self::release_of) (the latch wins even with
        /// `inner_open`), a key with a name to [`key`](Self::key), `Focus(false)` to
        /// [`focus_lost`](Self::focus_lost) (even with `inner_open`, as everything closes),
        /// `ChildFocus(Some(_))` to [`child_focus`](Self::child_focus), and
        /// [`PressLost`](Event::PressLost) to [`cancel`](Self::cancel), answering
        /// [`Outcome::Unused`]. Every other event is [`Outcome::Unused`].
        ///
        /// A consumed dismiss press also calls [`Cx::forget_click`], so a second click right
        /// after it is a single click. The application still closes its focus scope and drops
        /// the popover after its exit. Compute `inner_open` before the content sees the event.
        pub fn on_event<M: 'static>(
            &mut self,
            cx: &mut Cx<'_, M>,
            event: &Event,
            inner_open: bool,
        ) -> Outcome {
            let out = self.route(event, inner_open);
            if let Outcome::Closed { pass_on, .. } = out {
                if matches!(event, Event::Press { .. }) && !pass_on {
                    cx.forget_click();
                }
                cx.request_redraw_all();
            }
            out
        }

        /// [`on_event`](Self::on_event) without a [`Cx`].
        pub(crate) fn route(&mut self, event: &Event, inner_open: bool) -> Outcome {
            match event {
                Event::Press { x, y, button, .. } if !inner_open || !self.open => {
                    self.press_of(*x, *y, *button)
                }
                Event::Release { button, .. } => self.release_of(*button),
                Event::Key(KeyPress {
                    name: Some(name),
                    repeat,
                    ..
                }) => self.key(name, *repeat, inner_open),
                Event::Focus(false) => self.focus_lost(),
                Event::ChildFocus(Some(_)) => self.child_focus(),
                Event::PressLost { button } => {
                    if self.release_button.is_none_or(|b| b == *button) {
                        self.cancel();
                    }
                    Outcome::Unused
                }
                _ => Outcome::Unused,
            }
        }
    }
}

#[cfg(test)]
#[path = "popover_tests.rs"]
mod tests;

#[cfg(all(test, feature = "host"))]
#[path = "popover_host_tests.rs"]
mod host;
