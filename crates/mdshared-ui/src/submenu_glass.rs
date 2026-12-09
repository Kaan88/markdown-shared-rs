//! A cascade of frosted menus ([`Look::glass`](crate::menu::Look::glass)): the word that the
//! content under the menus changed, and the rule that a submenu's blurred copy goes when its
//! parent's drawing changes. The frosted fill itself is the menu's
//! ([`menu::Glass`](crate::menu::Glass)); nothing here runs for a cascade that is not frosted.

use super::Cascade;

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

    /// Tells each frosted submenu what the menus under it show now, with the menus placed and
    /// before any is drawn: a submenu frosts its parent as drawn, so its copy goes when the
    /// parent's drawing changes (its place, its lit row, its scroll, its rows) and when the
    /// parent is about to take a new copy itself.
    pub(super) fn glass_over(&mut self) {
        if self.look.glass.is_none() {
            return;
        }
        let (mut shown, mut fresh) = (0, false);
        for menu in &mut self.menus {
            if fresh {
                menu.under_changed();
            }
            menu.glass_over(shown);
            fresh |= menu.held_glass().is_none();
            shown = menu.glass_shown(shown);
        }
    }
}
