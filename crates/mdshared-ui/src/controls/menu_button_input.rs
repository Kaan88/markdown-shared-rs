//! One-call host routing for [`MenuButton`]: [`MenuButton::input_event`] takes a window event, the
//! button's rectangle and the caller's menu, and says what happened, so an application writes one
//! `match` arm instead of wiring the button's keys, its press, the menu's pointer, wheel and keys,
//! and the closing of the menu by hand. It answers with the drop-down's
//! [`InputOutcome`](crate::dropdown::InputOutcome), the type
//! [`Dropdown::input_event`](crate::dropdown::Dropdown::input_event) answers with.
//!
//! The menu stays the caller's, as it always was: the caller keeps an `Option<Menu<T>>`, passes
//! it in, and draws it after everything else with `Menu::draw_in`. The helper opens it (from the
//! closure it is given, placed under the button by [`menu_under`]), closes it, and reports the
//! item chosen. A split button's chevron is not routed here.
//!
//! Deliberately not here: building the items (the closure's), a timer (the menu has none),
//! typing a letter to jump to an item, and moving the keyboard focus.

use super::{MenuButton, menu_under};
use crate::dropdown::InputOutcome;
use crate::gfx::Rect;
use crate::host::{Button, Cx, Event};
use crate::keys::KeyName;
use crate::menu::Menu;

impl MenuButton {
    /// Routes a host event through the button and its menu and says what it did, in one call.
    ///
    /// Call for each event while the button is enabled, stopping when it takes the event
    /// ([`InputOutcome::taken`]). `r` is where the button is now; `menu` is the caller's open
    /// menu, `None` while closed; `build` makes the menu when the button opens it (it is not
    /// called otherwise); `focused` is the button's own keyboard focus. The call asks the window
    /// for a redraw when the outcome says to, so the caller need not.
    ///
    /// - **Pointer.** A left press on the button is [`Focus`](InputOutcome::Focus); the release on
    ///   it opens the menu ([`Redraw`](InputOutcome::Redraw)), and one off it opens nothing. In the
    ///   open menu a press and the release on the same row chooses it:
    ///   [`Chosen`](InputOutcome::Chosen) with the item's id, once, and the menu is closed (set to
    ///   `None`), unless the item keeps the menu open ([`Menu::keeps_open`]). A press anywhere
    ///   else, the button included, closes the menu and is taken, so the button does not open it
    ///   again. A move or a wheel turn over the menu is taken; the wheel scrolls it wherever the
    ///   pointer is, since the event has no position.
    /// - **Keys**, while `focused`: Space, Enter and Down open ([`MenuButton::key`]). In the open
    ///   menu, whether focused or not, Up and Down move the highlight round, Home and End go to
    ///   the ends, Enter and Space choose it, and Escape and Tab close with no change; every other
    ///   key is taken. A held Enter or Space does not repeat; a held Up or Down does, and moves
    ///   on. A key that does not open a closed menu is unused, held or not.
    ///   While the menu is open it also takes the context-menu key ([`Event::MenuKey`]) and typed or
    ///   composed text ([`Event::Text`], [`Event::Preedit`]), so an editor under it gets none of them.
    /// - **Losing hold.** `Focus(false)` closes the menu and drops a press; `PressLost` of the
    ///   left button drops a press and leaves the menu open. Neither is taken, but the redraw is
    ///   asked for.
    ///
    /// **Focus** stays on the button after a choice, Escape or a close: nothing here moves it.
    ///
    /// **Drawing.** [`menu_button::draw`](super::draw) with
    /// [`button::Look`](super::button::Look) `{ focused, open: menu.is_some(), .. }`; with
    /// `focused` it draws the keyboard ring ([`focus::draw_ring`](crate::focus::draw_ring)), as
    /// every button does.
    ///
    /// **Accessibility** (feature `a11y`). [`a11y::menu_button`](crate::a11y::menu_button) is the
    /// node: `menu_button(label, author, r, menu.is_some(), disabled)`, a button with a menu as
    /// its popup and an expanded state that follows this call.
    #[allow(clippy::too_many_arguments)]
    pub fn input_event<T: Clone, M: 'static>(
        &mut self,
        cx: &mut Cx<'_, M>,
        r: Rect,
        menu: &mut Option<Menu<T>>,
        build: impl FnOnce() -> Menu<T>,
        focused: bool,
        event: &Event,
    ) -> InputOutcome<T> {
        let (outcome, redraw) = self.route(r, menu, build, focused, event);
        if redraw || outcome.redraw() {
            cx.request_redraw_all();
        }
        outcome
    }

    /// Chooses the lit row of the open menu, closing it unless the row keeps it open.
    fn choose<T: Clone>(&mut self, menu: &mut Option<Menu<T>>) -> InputOutcome<T> {
        self.row_held = None;
        let Some(m) = menu.as_mut() else {
            return InputOutcome::Taken;
        };
        match m.activate() {
            Some((id, keep)) => {
                if !keep {
                    *menu = None;
                }
                InputOutcome::Chosen(id)
            }
            None => InputOutcome::Taken,
        }
    }

    /// The route without a window. The flag is a redraw for an event that was not taken.
    pub(crate) fn route<T: Clone>(
        &mut self,
        r: Rect,
        menu: &mut Option<Menu<T>>,
        build: impl FnOnce() -> Menu<T>,
        focused: bool,
        event: &Event,
    ) -> (InputOutcome<T>, bool) {
        let open = menu.is_some();
        match event {
            Event::PointerMove { x, y } => match menu.as_mut() {
                Some(m) => {
                    let o = m.route_pointer(*x, *y);
                    (
                        if o.changed {
                            InputOutcome::Redraw
                        } else if o.over {
                            InputOutcome::Taken
                        } else {
                            InputOutcome::Unused
                        },
                        false,
                    )
                }
                None => (InputOutcome::Unused, false),
            },
            Event::Press {
                x,
                y,
                button: Button::Left,
                ..
            } => {
                if let Some(m) = menu.as_mut() {
                    if m.contains(*x, *y) {
                        m.pointer(*x, *y);
                        self.row_held = m.hover;
                    } else {
                        *menu = None;
                        self.row_held = None;
                    }
                    return (InputOutcome::Redraw, false);
                }
                if self.hit(r, *x, *y) {
                    self.held = true;
                    (InputOutcome::Focus, false)
                } else {
                    (InputOutcome::Unused, std::mem::take(&mut self.held))
                }
            }
            Event::Press { .. } => {
                if open {
                    *menu = None;
                    self.row_held = None;
                    (InputOutcome::Redraw, false)
                } else {
                    (InputOutcome::Unused, std::mem::take(&mut self.held))
                }
            }
            Event::Release {
                x,
                y,
                button: Button::Left,
            } => {
                if let Some(m) = menu.as_mut() {
                    let row = self.row_held.take();
                    let before = m.hover;
                    m.pointer(*x, *y);
                    if row.is_some() && m.hover == row {
                        return (self.choose(menu), false);
                    }
                    // The highlight followed the pointer to another row: a frame is due.
                    return (
                        if m.hover != before {
                            InputOutcome::Redraw
                        } else {
                            InputOutcome::Taken
                        },
                        false,
                    );
                }
                if std::mem::take(&mut self.held) {
                    if self.hit(r, *x, *y) {
                        *menu = Some(menu_under(build(), r));
                    }
                    (InputOutcome::Redraw, false)
                } else {
                    (InputOutcome::Unused, false)
                }
            }
            Event::Wheel { dy, .. } => match menu.as_mut() {
                Some(m) => {
                    let area = m.rect();
                    // The event's `dy` is positive upwards; the menu's is positive down the list.
                    let o = m.route_wheel(area.cx(), area.cy(), -*dy);
                    (
                        if o.changed {
                            InputOutcome::Redraw
                        } else {
                            InputOutcome::Taken
                        },
                        false,
                    )
                }
                None => (InputOutcome::Unused, false),
            },
            Event::Key(k) if focused || open => {
                let Some(name) = &k.name else {
                    return (
                        if open {
                            InputOutcome::Taken
                        } else {
                            InputOutcome::Unused
                        },
                        false,
                    );
                };
                let Some(m) = menu.as_mut() else {
                    // Whether the key opens is decided first: a held one that opens does not
                    // open again, and a key that does not open stays unused, held or not.
                    if !self.key(name, k.mods) {
                        return (InputOutcome::Unused, false);
                    }
                    if k.repeat {
                        return (InputOutcome::Taken, false);
                    }
                    // The keys have the menu now: a press still held on the button is not
                    // the start of a click that would open it again on its release.
                    self.held = false;
                    *menu = Some(menu_under(build(), r));
                    return (InputOutcome::Redraw, false);
                };
                // A held Enter or Space does not choose again; a held Up or Down keeps moving.
                if k.repeat && matches!(name, KeyName::Enter | KeyName::Space) {
                    return (InputOutcome::Taken, false);
                }
                match name {
                    KeyName::Escape | KeyName::Tab => {
                        *menu = None;
                        self.row_held = None;
                        (InputOutcome::Redraw, false)
                    }
                    KeyName::Enter | KeyName::Space => (self.choose(menu), false),
                    KeyName::Up | KeyName::Down => {
                        m.step(*name == KeyName::Down);
                        (InputOutcome::Redraw, false)
                    }
                    KeyName::Home | KeyName::End => {
                        let n = m.items.len();
                        let to = if *name == KeyName::Home {
                            (0..n).find(|&i| m.highlight(i))
                        } else {
                            (0..n).rev().find(|&i| m.highlight(i))
                        };
                        (
                            if to.is_some() {
                                InputOutcome::Redraw
                            } else {
                                InputOutcome::Taken
                            },
                            false,
                        )
                    }
                    _ => (InputOutcome::Taken, false),
                }
            }
            // The open menu takes the context-menu key and typed or composed text, so an editor
            // under it neither opens a second menu nor receives them.
            Event::MenuKey { .. } | Event::Text(_) | Event::Preedit(_) if open => {
                (InputOutcome::Taken, false)
            }
            Event::Focus(false) => {
                let had = menu.take().is_some() | std::mem::take(&mut self.held);
                self.row_held = None;
                (InputOutcome::Unused, had)
            }
            Event::PressLost {
                button: Button::Left,
            } => {
                let had = std::mem::take(&mut self.held) | self.row_held.take().is_some();
                (InputOutcome::Unused, had)
            }
            _ => (InputOutcome::Unused, false),
        }
    }
}

#[cfg(test)]
#[path = "menu_button_input_tests.rs"]
mod tests;
