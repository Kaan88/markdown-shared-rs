//! The press on the scrollbar of an open list, for both settings forms. It is the bar's until
//! its release or cancel, also when the list closed or was filtered anew while the button was
//! down ([`MenuBarHold`](crate::menu::MenuBarHold)). So the forms ask here first, on every move
//! and every release, and open every list here.
//!
//! Deliberately not here: the press, which each form offers to the bar among its own controls.

// The same private methods for both forms, as `text_edit_methods!` does for the text.
macro_rules! list_bar_methods {
    () => {
        /// Opens `menu` for row `i`, in place of the one that is open.
        pub(super) fn set_menu(&mut self, i: usize, mut menu: Menu<usize>) {
            self.menu_bar
                .adopt(self.menu.as_ref().map(|(_, old)| old), &mut menu);
            self.menu = Some((i, menu));
        }

        /// The move, when a press on the bar is down: whether there is something to draw.
        pub(super) fn list_bar_move(&mut self, x: f32, y: f32) -> Option<bool> {
            let menu = self.menu.as_mut().map(|(_, m)| m);
            self.menu_bar
                .is_down(menu.as_deref())
                .then(|| menu.is_some_and(|m| m.pointer_with_bar(x, y)))
        }

        /// The release, when the press was the bar's.
        pub(super) fn list_bar_release(&mut self, x: f32, y: f32) -> Option<Outcome> {
            let menu = self.menu.as_mut().map(|(_, m)| m);
            let redraw = self.menu_bar.release(menu, x, y)?;
            self.menu_pressed = None;
            self.pressed = None;
            Some(if redraw {
                Outcome::Redraw
            } else {
                Outcome::None
            })
        }
    };
}

pub(super) use list_bar_methods;

use super::{Form, Outcome};
use crate::menu::Menu;

impl Form {
    list_bar_methods!();
}
