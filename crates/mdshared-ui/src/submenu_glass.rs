//! A cascade of frosted menus ([`Look::glass`](crate::menu::Look::glass)): the word that the
//! content under the menus changed, and the rule that a submenu's blurred copy goes when what
//! its parents drew under it changes. The frosted fill itself is the menu's
//! ([`menu::Glass`](crate::menu::Glass)); nothing here runs for a cascade that is not frosted.

use super::Cascade;
use crate::gfx::{Painter, Rect};
use crate::menu::Menu;

impl<T: Clone> Cascade<T> {
    /// What is drawn under the open menus changed
    /// ([`Menu::under_changed`](crate::menu::Menu::under_changed)): every frosted menu of the
    /// cascade takes a new blurred copy at its next draw. Call it before that draw. Nothing
    /// for menus that are not frosted.
    pub fn under_changed(&mut self) {
        for menu in &mut self.menus {
            menu.under_changed();
        }
    }
}

/// Before `menus[level]` is drawn and after the menus under it are: tells a frosted submenu
/// what they drew where it will stand, so that it takes a new copy when that changed
/// ([`Menu::glass_over`](crate::menu::Menu)). `also` is one more thing drawn under the
/// submenus, the tab of a root joined to its control. Nothing for the root and for menus
/// that are not frosted.
pub(super) fn under<T: Clone>(
    p: &Painter,
    menus: &mut [Menu<T>],
    level: usize,
    also: Option<Rect>,
) {
    let (below, rest) = menus.split_at_mut(level);
    let Some(menu) = rest.first_mut() else {
        return;
    };
    if below.is_empty() || menu.glass().is_none() {
        return;
    }
    let ancestors = below.iter().map(|m| (m.rect(), m.glass_taken()));
    menu.glass_over(p, ancestors, also);
}
