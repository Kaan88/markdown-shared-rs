//! A drop-down list on its own (a combo box that cannot be typed in): a field that shows the
//! chosen option with an arrow at its right, and opens a [`menu::Menu`](crate::menu::Menu) of the
//! options under itself. It is the field the settings dialog
//! ([`settings::Form`](crate::settings::Form)) draws in a choice row with many options, for a
//! window that is not a settings dialog.
//!
//! The model, [`Dropdown`], holds the options, the chosen one, the press under way and, while it
//! is open, the menu. The caller owns the field's rectangle (passed in to every call that may
//! open the menu; an open menu is placed by the field it opened from, so after a scroll or a
//! resize the caller gives the new one to [`Dropdown::set_field`]), the keyboard focus, the label beside the field and what a change
//! means. Events go in and an [`Outcome`] comes back: [`Dropdown::key`], [`Dropdown::press`],
//! [`Dropdown::release`], [`Dropdown::pointer`], [`Dropdown::wheel`]. While the menu is open the
//! caller sends it every key and every press, whatever is under the pointer, since an open menu
//! takes them all, and draws it last, over everything, with [`draw_dropdown_menu`].
//!
//! What lies under the open list must not light up: use [`Dropdown::route_pointer`] and
//! [`Dropdown::route_wheel`], which also say whether the point is the list's. Give them the
//! event first; when they say `over`, do not pass it on; and clear the hover of what is
//! underneath when the list opens ([`popup`](crate::popup)).
//!
//! Keys, as a Windows combo box has them. Closed: Space, Enter, Alt+Down, Alt+Up and F4 open
//! it; Up and Left choose the option before, Down and Right the one after, Home and End the
//! first and the last, and a letter the next option that begins with it, all without opening.
//! Open: Up and Down move the highlight and stop at the first and the last option (as WinUI's
//! ComboBox does; a plain menu goes round), Home and End go to the ends, a letter to the next
//! option that begins with it; Enter, Space, Alt+Up, Alt+Down and F4 choose the highlighted
//! option and close; Escape and Tab close with no change. The pointer: a click on the field
//! opens it (the press and the release both on the field, as in the dialog), a click on a row
//! chooses it, a press anywhere else closes the menu with no change.
//!
//! The menu is placed as [`Menu::around`](crate::menu::Menu::around) places a menu, round the
//! field grown by [`MENU_GAP`] above and below: under the field with its left edges level and a
//! gap of [`MENU_GAP`] px, above it where there is no room below, and leftwards where there is no
//! room to the right. One rule is added: it does not cover the field. Where it fits neither below
//! nor above, it goes to the side with more room and is cut to that room, and scrolls, unless
//! not even one row would show on either side: then it covers the field as a plain menu does.
//! It is at least as wide as the field up to the menu's widest (420 px), opens with the chosen option ticked and highlighted (brought into
//! view when it scrolls), and scrolls when it is taller than the window.
//!
//! The field's pixels are the settings dialog's: both draw it with the same function, and a test
//! draws a form's choice row and this field over the same ground and compares every pixel.
//! That the dialogs still draw what they drew before the function was shared is tested against
//! frozen copies of the old code (`settings::unchanged` for the single-page form, a frozen copy
//! in this module's tests for the categorised one). The
//! focus ring is the exception: the dialog paints its own ring with the row's colour inside it,
//! and this field uses [`focus::draw_ring`](crate::focus::draw_ring), which needs to know nothing
//! of what is behind it.
//!
//! With the `host` feature, [`Dropdown::input_event`] does this routing for you: one call per
//! window event, answering with an [`InputOutcome`] (taken or not, redraw, give it the keyboard,
//! or the option chosen). The field's ring is [`Look::focused`] in the draw functions, and the
//! node for a screen reader is `a11y::combo_box`; the doc of `input_event` has the wiring.
//!
//! Lead colour dots, opt in per option ([`Dropdown::with_dot`], [`Dropdown::with_dots`],
//! [`Dropdown::set_dot`]): a filled circle of the caller's colour before an option's label, in
//! the open list, and on the closed field while that option is chosen (a calendar, label or
//! account picker). The dot is the menu rows' own swatch ([`Lead::Dot`], 12 px, [`DOT_SIZE`]),
//! drawn by the same code, so it looks the same here as in a menu. In the list the dots take
//! the menu's lead column, which is shared by every row: **when any option has a dot, the labels
//! of all options move right by the same room, so the texts stay in one column**, and an
//! option without a dot leaves its slot empty (the menu's own rule for rows with and without
//! icons). On the closed field only a chosen option with a dot moves its text, by [`DOT_ROOM`]
//! (20 px: the dot and 8 px), and the label is cut in the room that is left. A field never
//! reserves room for a dot that is not there. A disabled field draws its dot at half strength
//! as it dims its text, and a disabled row of the list ([`Menu::items`](crate::menu::Menu)
//! `enabled`) dims its dot as a menu does. High contrast: the dot keeps its own colour and, as
//! the menu rows' swatch does, gets no outline of its own; the surrounding field and list
//! take their high contrast look from the palette passed in. A drop-down with no dots is
//! drawn and laid out exactly as it was (tests compare it with frozen copies of the old code).
//!
//! Two more opt-ins, both off by default and then changing nothing. [`Dropdown::reselect`]:
//! choosing the option that is already chosen is reported like a change ([`Outcome::Changed`]
//! with the same index), for an option that opens something, such as "Custom..." and its
//! dialog, which a user must be able to pick twice. [`Dropdown::with_placeholder`]: no option
//! chosen at first, the closed field showing muted text until a pick ([`Dropdown::has_choice`]).
//!
//! Deliberately not here:
//! - typing into the field (an editable combo box): that is [`combo`](crate::combo);
//! - the label beside the field, which the caller draws;
//! - the menu's closing fade: the menu is gone once the model lets it go;
//! - a focus model: the caller passes [`Look::focused`] (see [`focus`](crate::focus));
//! - the mouse wheel turning the choice of a closed field, which Windows does and which moves
//!   settings by accident while a page scrolls;
//! - a dot that is a picture, a letter or a shape other than a circle (use a menu's
//!   [`Lead`] rows for those), or a dot's own outline in high contrast;
//! - what a screen reader is told. The caller builds the node with `a11y::combo_box` (feature
//!   `a11y`; the open list's rows are `a11y::dropdown_list`): the role is a combo box, the value from [`Dropdown::selected`] and
//!   [`Dropdown::selected_label`], whether it is expanded from [`Dropdown::is_open`], the list's
//!   rectangle from [`Dropdown::menu`], and the name and the field's rectangle from the caller,
//!   which has the label and passes the rectangle to every call.
//!
//! ```text
//! // events
//! match dropdown.key(field, &key, mods) {
//!     Outcome::Changed(i) => apply(dropdown.value(i)),
//!     Outcome::Unused => { /* someone else's key */ }
//!     _ => window.request_redraw(),
//! }
//! // frame
//! let look = Look { hovered: dropdown.hit(field, mx, my), focused, ..Look::default() };
//! draw_dropdown(&mut p, &pal, field, &dropdown, look);
//! // ... everything else ...
//! draw_dropdown_menu(&mut p, &pal, &mut dropdown, window);
//! ```

use crate::anim::{Animator, AsId, Id, fluent};
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::menu::{Around, DOT_SIZE, Item, Lead, Menu, MenuBarHold, draw_dot, same_letter};
use crate::theme::Palette;
use std::time::Instant;

/// The height of the field, in logical px, as the settings dialog draws it.
pub const DROPDOWN_H: f32 = 28.0;
/// The rectangle a menu is placed round: `field` grown by [`MENU_GAP`] above and below.
fn menu_anchor(field: Rect) -> Rect {
    Rect::new(
        field.x,
        field.y - MENU_GAP,
        field.w,
        field.h + 2.0 * MENU_GAP,
    )
}

/// The gap between the field and the menu it opens, in logical px.
pub const MENU_GAP: f32 = 4.0;
/// The corner radius of the field.
const RADIUS: f32 = 6.0;
/// The size of the field's text, as in the dialog.
const TEXT: f32 = 13.0;
/// The room a lead dot takes on the closed field, in logical px: the dot (12 px, as a menu row's
/// dot is) and 8 px before the text. The text of a field with a dot starts this much further
/// right and has this much less room.
pub const DOT_ROOM: f32 = 20.0;

/// What an event did to a drop-down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The event was not for the drop-down (a key it does not use, a press elsewhere while it is
    /// closed): the caller may give it to someone else.
    Unused,
    /// The drop-down took the event and nothing shows a change (Up on the first option).
    None,
    /// The drop-down took the event and wants a redraw: a pressed field, a highlight that moved.
    Redraw,
    /// The menu opened. Redraw.
    Opened,
    /// The menu closed with the choice unchanged. Redraw.
    Closed,
    /// The option at this index is now the chosen one. The menu, if it was open, is closed.
    Changed(usize),
}

/// A drop-down list's options and state. `T` is the caller's value for each option (an enum, a
/// `u32`); the model only stores it and gives it back. Options are kept in the order given.
pub struct Dropdown<T> {
    options: Vec<(T, String)>,
    selected: usize,
    /// The button went down on the closed field.
    pressed: bool,
    /// The open menu; its item ids are indices into `options`.
    menu: Option<Menu<usize>>,
    /// The row the press in the open menu went down on.
    menu_pressed: Option<usize>,
    /// Each option's lead colour dot ([`with_dot`](Dropdown::with_dot)); always as long as
    /// `options`, all `None` unless the caller asked for dots.
    dots: Vec<Option<Rgb>>,
    /// Choosing the chosen option again is reported ([`reselect`](Dropdown::reselect)).
    reselect: bool,
    /// The text the closed field shows until a choice is made
    /// ([`with_placeholder`](Dropdown::with_placeholder)).
    placeholder: Option<String>,
    /// Whether an option is chosen. True from the start, unless a placeholder was given; the
    /// first pick (or [`select`](Dropdown::select)) makes it true.
    chosen: bool,
    /// The key held when the list was dismissed on the repeat-aware route.
    dismissed_by: Option<focus::DismissalKey>,
    /// Whether the focus adapter has seen the list's scope during this opening.
    list_scope_seen: bool,
    /// The hosted form's focus revision after the dismissal and its focus movement.
    #[cfg(feature = "host")]
    dismissal_focus_revision: Option<u64>,
    /// The press on the list's scrollbar, which outlives the list.
    bar_hold: MenuBarHold,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl<T> crate::press::LetGo for Dropdown<T> {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl<T> Dropdown<T> {
    /// A closed drop-down of `options`, each a value and the label shown for it, with the option
    /// at `selected` chosen. An index past the last option chooses the last; with no options
    /// there is nothing chosen, the field shows nothing and it does not open.
    pub fn new<S: Into<String>>(
        options: impl IntoIterator<Item = (T, S)>,
        selected: usize,
    ) -> Dropdown<T> {
        let options: Vec<(T, String)> = options.into_iter().map(|(v, s)| (v, s.into())).collect();
        let selected = selected.min(options.len().saturating_sub(1));
        let dots = vec![None; options.len()];
        Dropdown {
            options,
            selected,
            pressed: false,
            menu: None,
            menu_pressed: None,
            dots,
            reselect: false,
            placeholder: None,
            chosen: true,
            dismissed_by: None,
            list_scope_seen: false,
            #[cfg(feature = "host")]
            dismissal_focus_revision: None,
            bar_hold: MenuBarHold::default(),
        }
    }

    /// The same drop-down, opted in or out of reporting a re-pick. With `true`, choosing the
    /// option that is already chosen, from the open list (a click on its row, or Enter, Space,
    /// F4 or Alt+Up or Alt+Down on it when it is highlighted), is reported as any change is:
    /// [`Outcome::Changed`] with its index, and with `host` [`InputOutcome::Chosen`]. The caller
    /// can then act on it again, for instance to reopen the dialog a "Custom..." option opens.
    /// Nothing else moves: the choice is the same, Escape, Tab and a press outside the list
    /// still close it with [`Outcome::Closed`], and the keys of the closed field (Up, Down,
    /// Home, End, a letter) move the choice and so never re-pick it. With `false`, the default,
    /// choosing the chosen option closes the list with [`Outcome::Closed`] and reports no
    /// choice, as it always has.
    pub fn reselect(mut self, on: bool) -> Self {
        self.reselect = on;
        self
    }

    /// Whether a re-pick is reported ([`reselect`](Self::reselect)); false by default.
    pub fn reselects(&self) -> bool {
        self.reselect
    }

    /// The same drop-down with no option chosen yet: the closed field shows `text` in the muted
    /// colour (a placeholder, as a text field has) until the user picks, or the caller calls
    /// [`select`](Self::select). Meanwhile [`has_choice`](Self::has_choice) is false;
    /// [`selected`](Self::selected) and [`selected_value`](Self::selected_value) are `None` and
    /// [`selected_label`](Self::selected_label) is empty, as for a drop-down with no options; no
    /// row of the open list is ticked or highlighted; no lead dot shows on the field; and any
    /// pick, whichever option, is a choice and is reported ([`Outcome::Changed`]). The index the
    /// `selected` argument of [`new`](Self::new) named is where the keys start from: with the
    /// list closed Up and Left choose it or the option before, Down and Right the one after
    /// it, and with the list open the first Up or Down highlights it. A disabled field draws
    /// the placeholder faint, like any text of it. After the first choice the drop-down is an
    /// ordinary one; there is no way to take the choice away again.
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self.chosen = false;
        self
    }

    /// The placeholder text, while it is given (it stays after a choice, unseen).
    pub fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }

    /// Whether an option is chosen: true for every drop-down with options, except one given a
    /// [placeholder](Self::with_placeholder) that nothing has been picked from yet. False when
    /// there are no options.
    pub fn has_choice(&self) -> bool {
        self.chosen && !self.options.is_empty()
    }

    /// The same drop-down with option `i` led by a filled circle of `colour`, in the open list
    /// and, while the option is chosen, on the closed field. Opt-in per option: an option never
    /// given a dot has none, and a drop-down with no dots at all draws and behaves as it did.
    /// An index past the last option is ignored. See the module doc ("Lead colour dots") for
    /// the size, the room and how the texts line up.
    pub fn with_dot(mut self, i: usize, colour: Rgb) -> Self {
        self.set_dot(i, Some(colour));
        self
    }

    /// The same drop-down with dots from `colours`, one per option in order (`None` for an
    /// option with no dot); entries past the last option are ignored and options past the end
    /// of `colours` keep what they had.
    pub fn with_dots(mut self, colours: impl IntoIterator<Item = Option<Rgb>>) -> Self {
        for (i, c) in colours.into_iter().enumerate().take(self.options.len()) {
            self.dots[i] = c;
        }
        self
    }

    /// Gives option `i` the dot `colour`, or takes its dot away with `None`. Returns true if it
    /// changed; an index past the last option changes nothing. An open list keeps the dots it
    /// opened with and shows the new one the next time it opens; the closed field shows it at
    /// once.
    pub fn set_dot(&mut self, i: usize, colour: Option<Rgb>) -> bool {
        match self.dots.get_mut(i) {
            Some(d) if *d != colour => {
                *d = colour;
                true
            }
            _ => false,
        }
    }

    /// The dot of option `i`; None for an option without one and past the last.
    pub fn dot(&self, i: usize) -> Option<Rgb> {
        self.dots.get(i).copied().flatten()
    }

    /// The dot of the chosen option, which the field shows; None when it has none, there are
    /// no options or nothing is chosen yet.
    pub fn selected_dot(&self) -> Option<Rgb> {
        self.selected().and_then(|i| self.dot(i))
    }

    /// Whether any option has a dot: the list then makes room for one before every label so the
    /// labels line up.
    pub fn has_dots(&self) -> bool {
        self.dots.iter().any(Option::is_some)
    }

    /// The number of options.
    pub fn len(&self) -> usize {
        self.options.len()
    }

    /// Whether there are no options.
    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// The options, each a value and its label, in order.
    pub fn options(&self) -> &[(T, String)] {
        &self.options
    }

    /// The value of option `i`, or None past the last.
    pub fn value(&self, i: usize) -> Option<&T> {
        self.options.get(i).map(|(v, _)| v)
    }

    /// The label of option `i`, or None past the last.
    pub fn label(&self, i: usize) -> Option<&str> {
        self.options.get(i).map(|(_, s)| s.as_str())
    }

    /// The index of the chosen option; None when there are no options, or nothing is chosen yet
    /// ([`with_placeholder`](Self::with_placeholder)).
    pub fn selected(&self) -> Option<usize> {
        self.has_choice().then_some(self.selected)
    }

    /// The value of the chosen option; None when there are no options or nothing is chosen yet.
    pub fn selected_value(&self) -> Option<&T> {
        self.selected().and_then(|i| self.value(i))
    }

    /// The label of the chosen option, which the field shows; empty when there are no options or
    /// nothing is chosen yet (the field then shows the placeholder, which is not a label).
    pub fn selected_label(&self) -> &str {
        self.selected().and_then(|i| self.label(i)).unwrap_or("")
    }

    /// Chooses option `i`, for a change made elsewhere. Returns true if the choice changed; an
    /// index past the last changes nothing. Where nothing was chosen yet
    /// ([`with_placeholder`](Self::with_placeholder)), any index is a change, even the one
    /// [`new`](Self::new) started from. An open menu moves its tick and highlight to it.
    pub fn select(&mut self, i: usize) -> bool {
        if i >= self.options.len() || (i == self.selected && self.has_choice()) {
            return false;
        }
        self.selected = i;
        self.chosen = true;
        if let Some(menu) = &mut self.menu {
            for item in &mut menu.items {
                item.checked = item.id == i;
            }
            menu.highlight(i);
        }
        true
    }

    /// Whether the menu is open.
    pub fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The open menu, for its rectangle ([`Menu::rect`], set when it is first drawn) and its
    /// highlight; None while closed.
    pub fn menu(&self) -> Option<&Menu<usize>> {
        self.menu.as_ref()
    }

    /// The open menu, to change how it behaves ([`Menu::access_keys`] does not apply: the
    /// labels are data); None while closed.
    pub fn menu_mut(&mut self) -> Option<&mut Menu<usize>> {
        self.menu.as_mut()
    }

    /// Whether the left press that is down began on the list's scrollbar, also when the list has
    /// closed or opened again since.
    pub(crate) fn bar_press_down(&self) -> bool {
        self.bar_hold.is_down(self.menu.as_ref())
    }

    /// Whether a press went down on the closed field and the button has not gone up yet.
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// Whether `(x, y)` is on the field in `field`. A rectangle or a point that is not finite,
    /// and a rectangle with no area, is never hit. The open menu is not the field: ask
    /// [`Menu::contains`] through [`menu`](Self::menu).
    pub fn hit(&self, field: Rect, x: f32, y: f32) -> bool {
        usable(field) && x.is_finite() && y.is_finite() && field.contains(x, y)
    }

    /// Opens the menu under `field` and returns it: one row per option, the chosen one ticked
    /// and highlighted (nothing, while [nothing is chosen](Self::has_choice)), placed as [`Menu::around`] places a menu round `field` grown by
    /// [`MENU_GAP`] above and below, but not over the field unless no row would show beside it
    /// (see the module doc), and at least as wide as `field` (up to the menu's widest). An open menu is opened again in the new place.
    /// Each successful opening clears any held dismissal key and starts a new wait
    /// for a scope on the focus-aware routes.
    /// With no options, or a `field` that is not finite or has no area, nothing opens and the
    /// answer is None.
    pub fn open_menu(&mut self, field: Rect) -> Option<&mut Menu<usize>> {
        if self.options.is_empty() || !usable(field) {
            return None;
        }
        let rows = self.options.iter().enumerate().map(|(k, (_, label))| {
            Item::new(k, label.clone()).checked(k == self.selected && self.chosen)
        });
        let mut menu = if self.has_dots() {
            // Dots: the menu's own lead column, shared by every row, so the labels line up.
            let marked = rows.enumerate().map(|(k, item)| match self.dots[k] {
                Some(c) => item.inline_lead(Lead::Dot(c), DOT_SIZE),
                None => item.into(),
            });
            Menu::new_marked(marked, field.x, field.bottom(), false)
        } else {
            Menu::new(rows.collect(), field.x, field.bottom(), false)
        }
        .min_width(field.w);
        menu.set_around(Around::Clear(menu_anchor(field)));
        if self.chosen {
            menu.highlight(self.selected);
        }
        self.bar_hold.adopt(self.menu.as_ref(), &mut menu);
        self.pressed = false;
        self.menu_pressed = None;
        self.list_scope_seen = false;
        self.reset_key_repeat();
        self.menu = Some(menu);
        self.menu.as_mut()
    }

    /// Moves an open menu to `field`, where the field is now: the page scrolled or the window
    /// was resized under it. The next [`draw_dropdown_menu`] places the menu by the new field,
    /// with its highlight and scroll kept. A closed menu, or a `field` that is not finite or has
    /// no area, is left as it is. A caller that would rather close the menu on a scroll calls
    /// [`close`](Self::close) instead.
    pub fn set_field(&mut self, field: Rect) {
        if !usable(field) {
            return;
        }
        if let Some(menu) = self.menu.as_mut() {
            let around = Around::Clear(menu_anchor(field));
            // Called each frame with the same field, nothing changes: a list the wheel scrolled
            // stays where it was.
            if menu.around == Some(around) && menu.min_w == field.w.max(0.0) {
                return;
            }
            menu.set_around(around);
            menu.set_min_width(field.w);
            // Moved, and perhaps cut shorter, the list keeps the highlighted row in view.
            if let Some(row) = menu.hover {
                menu.highlight(row);
            }
        }
    }

    /// Closes the menu with no change. Returns true if it was open.
    pub fn close(&mut self) -> bool {
        self.menu_pressed = None;
        self.list_scope_seen = false;
        self.bar_hold.note_closing(self.menu.as_ref());
        self.menu.take().is_some()
    }

    /// A key while the keyboard is on the drop-down (see the module doc for the keys). `field`
    /// is where the field is now, for a key that opens the menu.
    pub fn key(&mut self, field: Rect, key: &KeyName, mods: Mods) -> Outcome {
        let plain = !mods.ctrl && !mods.alt && !mods.control && !mods.shift;
        let alt_arrow = mods.alt && !mods.ctrl && matches!(key, KeyName::Up | KeyName::Down);
        let swing = alt_arrow || (*key == KeyName::F(4) && !mods.alt && !mods.ctrl);
        if let Some(hover) = self.menu.as_ref().map(|m| m.hover) {
            // With no row lit the arrows start at the chosen option, or after the scrollbar was
            // used where the list is now, so that it does not jump.
            let chosen = self.chosen.then_some(self.selected);
            let start = self.menu.as_ref().and_then(|m| m.row_after_bar(chosen));
            let start = Some(start.unwrap_or(self.selected));
            let to = match key {
                KeyName::Escape | KeyName::Tab => {
                    self.close();
                    return Outcome::Closed;
                }
                _ if swing || matches!(key, KeyName::Enter | KeyName::Space) => {
                    // An option that cannot be seen is shown first, not chosen.
                    if self.menu.as_mut().is_some_and(Menu::enter_brings_back) {
                        return Outcome::Redraw;
                    }
                    return self.commit();
                }
                // The highlight stops at the ends, as WinUI's ComboBox does.
                KeyName::Up => hover.map_or(start, |k| k.checked_sub(1)),
                KeyName::Down => match hover {
                    None => start,
                    Some(k) if k + 1 < self.options.len() => Some(k + 1),
                    Some(_) => None,
                },
                KeyName::Home => Some(0),
                KeyName::End => Some(self.options.len().saturating_sub(1)),
                KeyName::Char(c) if !mods.ctrl && !mods.alt && !mods.control => {
                    self.next_with_letter(hover.unwrap_or(self.selected), *c)
                }
                // An open menu takes every key.
                _ => None,
            };
            return match (to, &mut self.menu) {
                (Some(k), Some(menu)) if hover != Some(k) => {
                    if menu.highlight(k) {
                        Outcome::Redraw
                    } else {
                        Outcome::None
                    }
                }
                _ => Outcome::None,
            };
        }
        if self.options.is_empty() {
            return Outcome::Unused;
        }
        let last = self.options.len() - 1;
        match key {
            _ if swing || (plain && matches!(key, KeyName::Space | KeyName::Enter)) => {
                match self.open_menu(field) {
                    Some(_) => Outcome::Opened,
                    None => Outcome::None,
                }
            }
            KeyName::Up | KeyName::Left if plain => self.choose(self.selected.saturating_sub(1)),
            KeyName::Down | KeyName::Right if plain => self.choose((self.selected + 1).min(last)),
            KeyName::Home if plain => self.choose(0),
            KeyName::End if plain => self.choose(last),
            KeyName::Char(c) if !mods.ctrl && !mods.alt && !mods.control => {
                match self.next_with_letter(self.selected, *c) {
                    Some(k) => self.choose(k),
                    None => Outcome::None,
                }
            }
            _ => Outcome::Unused,
        }
    }

    /// The pointer moved to `(x, y)`: the open menu's highlight follows it. Returns true when
    /// the highlight changed. The field's own hover is the caller's ([`hit`](Self::hit)).
    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        match &mut self.menu {
            // The scrollbar first: a held thumb follows the pointer wherever it is, and no row
            // is lit under the bar.
            Some(menu) if x.is_finite() && y.is_finite() => menu.pointer_with_bar(x, y),
            _ => false,
        }
    }

    /// Drops a press on the field or on a row; one on the scrollbar stays the bar's.
    fn drop_press(&mut self) -> bool {
        std::mem::take(&mut self.pressed) | self.menu_pressed.take().is_some()
    }

    /// The button went down at `(x, y)`. While the menu is open: on the menu, the row under the
    /// pointer is remembered for the release ([`Outcome::Redraw`]); anywhere else, the field
    /// included, the menu closes with no change ([`Outcome::Closed`]) and the press is used up.
    /// While closed: on the field the press is remembered ([`Outcome::Redraw`]), elsewhere it is
    /// [`Outcome::Unused`].
    ///
    /// A press on the open list's scrollbar is the bar's: the thumb is held, or the track pages
    /// towards the press and repeats while it is held ([`bar_deadline`](Self::bar_deadline)).
    /// The repeat is timed from the system's clock; [`press_at`](Self::press_at) takes the time.
    pub fn press(&mut self, field: Rect, x: f32, y: f32) -> Outcome {
        self.press_at(field, x, y, Instant::now())
    }

    /// [`press`](Self::press) with the time of the event, from which a held scrollbar track's
    /// repeat is timed.
    pub fn press_at(&mut self, field: Rect, x: f32, y: f32, now: Instant) -> Outcome {
        self.pressed = false;
        self.bar_hold.clear_for_new_press();
        if let Some(menu) = &mut self.menu {
            if x.is_finite() && y.is_finite() && menu.contains(x, y) {
                // A press on the scrollbar is the bar's: no row is remembered, none is chosen.
                if self.bar_hold.press(menu, x, y, now) {
                    self.menu_pressed = None;
                    return Outcome::Redraw;
                }
                menu.pointer(x, y);
                self.menu_pressed = menu.hover;
                return Outcome::Redraw;
            }
            self.close();
            return Outcome::Closed;
        }
        if self.hit(field, x, y) && !self.options.is_empty() {
            self.pressed = true;
            return Outcome::Redraw;
        }
        Outcome::Unused
    }

    /// The button went up at `(x, y)`. While the menu is open, a release on the row the press
    /// went down on chooses it ([`Outcome::Changed`], or [`Outcome::Closed`] for the option
    /// already chosen, unless [`reselect`](Self::reselect) is on); any other release does nothing ([`Outcome::None`]). While closed, a
    /// release on the field the press went down on opens the menu ([`Outcome::Opened`]); one
    /// elsewhere ends the press ([`Outcome::Redraw`]), and with no press it is
    /// [`Outcome::Unused`].
    pub fn release(&mut self, field: Rect, x: f32, y: f32) -> Outcome {
        // Whatever the point is, and even if the list closed or is hidden meanwhile: the release
        // of a press on the scrollbar is the bar's.
        if let Some(redraw) = self.bar_hold.release(self.menu.as_mut(), x, y) {
            self.menu_pressed = None;
            return if redraw {
                Outcome::Redraw
            } else {
                Outcome::None
            };
        }
        if let Some(menu) = &mut self.menu {
            let pressed = self.menu_pressed.take();
            if menu.theme_hidden() {
                return Outcome::None;
            }
            if x.is_finite() && y.is_finite() {
                menu.pointer(x, y);
            }
            if pressed.is_some() && menu.hover == pressed {
                return self.commit();
            }
            return Outcome::None;
        }
        if !std::mem::take(&mut self.pressed) {
            return Outcome::Unused;
        }
        if self.hit(field, x, y) {
            return match self.open_menu(field) {
                Some(_) => Outcome::Opened,
                None => Outcome::Redraw,
            };
        }
        Outcome::Redraw
    }

    /// The wheel turned by `dy` logical px over `(x, y)` (positive towards the end): an open menu
    /// under the pointer scrolls. Returns true if it moved. A closed field ignores the wheel.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        match &mut self.menu {
            Some(menu) if dy.is_finite() && menu.contains(x, y) => menu.scroll_by(dy),
            _ => false,
        }
    }

    /// When the held track of the open list's scrollbar pages again, or `None`: wake then and
    /// call [`bar_tick`](Self::bar_tick). `Dropdown::input_event` (feature `host`) sets a timer
    /// for it itself, which `Dropdown::on_timer` answers.
    pub fn bar_deadline(&self) -> Option<Instant> {
        self.menu.as_ref()?.bar_deadline()
    }

    /// Pages the open list again if the held track's repeat is due at `now`. Returns true when
    /// the list is to be drawn again.
    pub fn bar_tick(&mut self, now: Instant) -> bool {
        self.menu
            .as_mut()
            .is_some_and(|menu| menu.bar_tick(now).redraw())
    }

    /// Drops a press under way, on the field, in the menu or on its scrollbar, with no change (the window lost
    /// the pointer). The menu stays open. Returns true if there was one.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        self.bar_hold.cancel(self.menu.as_mut()) | self.drop_press()
    }

    /// Closes the menu choosing its highlighted option.
    fn commit(&mut self) -> Outcome {
        let chosen = self.menu.as_ref().and_then(Menu::chosen);
        self.close();
        match chosen {
            Some(k)
                if k < self.options.len()
                    && (k != self.selected || self.reselect || !self.chosen) =>
            {
                self.selected = k;
                self.chosen = true;
                Outcome::Changed(k)
            }
            _ => Outcome::Closed,
        }
    }

    /// Chooses option `k` with the menu closed.
    fn choose(&mut self, k: usize) -> Outcome {
        // Never a re-pick: the keys of the closed field move the choice.
        if self.select(k) {
            Outcome::Changed(k)
        } else {
            Outcome::None
        }
    }

    /// The first option after `from` (going round) whose label begins with `c`, ignoring case.
    fn next_with_letter(&self, from: usize, c: char) -> Option<usize> {
        let n = self.options.len();
        (1..=n).map(|d| (from + d) % n).find(|&k| {
            self.options[k]
                .1
                .chars()
                .next()
                .is_some_and(|first| same_letter(first, c))
        })
    }
}

/// How a field is drawn just now, from the caller's own state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The pointer is over the field: its fill and edge darken a little, as in the dialog. An
    /// open drop-down draws so whatever this says.
    pub hovered: bool,
    /// The keyboard is on it: the focus ring round the field.
    pub focused: bool,
    /// It cannot be changed: no hover look, no ring, and the text and the arrow faint, as the
    /// settings dialog draws a disabled row.
    pub disabled: bool,
}

/// Draws the field in `r` (normally [`DROPDOWN_H`] high): a rounded box in the field colour
/// with an edge, the chosen option's label at its left, cut short to leave room, and a down
/// arrow at its right. An open drop-down draws with the hover look. The menu is drawn apart, by
/// [`draw_dropdown_menu`]. It draws only inside `r`, but for the focus ring, which lies three px
/// outside it. A rectangle that is not finite or has no area draws nothing. It changes no state.
pub fn draw_dropdown<T>(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    dropdown: &Dropdown<T>,
    look: Look,
) {
    let hot = (look.hovered || dropdown.is_open()) && !look.disabled;
    draw_at(p, pal, r, dropdown, look, if hot { 1.0 } else { 0.0 });
}

/// Draws the drop-down's label, colour dot and arrow in the same frame as a styled text
/// field. Opening its menu also shows the hover edge. `Toolkit` draws [`draw_dropdown`]
/// exactly. Draw the choice menu separately as usual.
pub fn draw_dropdown_styled<T>(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    dropdown: &Dropdown<T>,
    look: Look,
    style: crate::controls::field::FrameStyle,
    high_contrast: bool,
) {
    use crate::controls::field::{FrameState, FrameStyle, draw_frame};
    if style == FrameStyle::Toolkit {
        return draw_dropdown(p, pal, r, dropdown, look);
    }
    if !usable(r) {
        return;
    }
    draw_frame(
        p,
        pal,
        r,
        style,
        FrameState {
            hovered: look.hovered || dropdown.is_open(),
            focused: look.focused,
            disabled: look.disabled,
            high_contrast,
        },
    );
    let (shown, ghost) = field_label(dropdown);
    field_content(
        p,
        pal,
        r,
        shown,
        look.disabled,
        dropdown.selected_dot(),
        ghost,
    );
}

/// [`draw_dropdown`] with motion: the hover look fades in and out ([`fluent::FADE`]). `id`
/// names this field in `anim`. At rest, and on every frame when the animator does not animate,
/// it draws exactly what [`draw_dropdown`] draws; a field first seen is at rest.
pub fn draw_dropdown_animated<T>(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    r: Rect,
    dropdown: &Dropdown<T>,
    look: Look,
) {
    let hot = (look.hovered || dropdown.is_open()) && !look.disabled;
    let t = anim.toggle(Id::new(id).with("hover"), hot, fluent::FADE);
    draw_at(p, pal, r, dropdown, look, t);
}

/// Draws the open menu inside `area` (the window, or the part of it the menu may use), over
/// everything else: draw it last. Placing it sets its rectangle for the pointer. A closed
/// drop-down draws nothing.
pub fn draw_dropdown_menu<T>(
    p: &mut Painter,
    pal: &Palette,
    dropdown: &mut Dropdown<T>,
    area: Rect,
) {
    if let Some(menu) = &mut dropdown.menu {
        menu.draw_in(p, pal, area);
    }
}

/// [`draw_dropdown_menu`] with motion: the menu enters as other menus do
/// ([`Menu::draw_in_presence`], [`fluent::ENTER`]). `id` names this menu in `anim`. Once it has
/// entered it is [`draw_dropdown_menu`] pixel for pixel, and under reduced motion it is so from
/// the first frame. It leaves at once when the drop-down closes.
pub fn draw_dropdown_menu_animated<T>(
    p: &mut Painter,
    pal: &Palette,
    anim: &mut Animator,
    id: impl AsId,
    dropdown: &mut Dropdown<T>,
    area: Rect,
) {
    let id = Id::new(id).with("menu");
    match &mut dropdown.menu {
        Some(menu) => {
            let t = anim.presence(id, true, fluent::ENTER, fluent::EXIT);
            menu.draw_in_presence(p, pal, area, t);
        }
        // So that the next opening enters from nothing again.
        None => anim.forget(id),
    }
}

/// Draws the open choice menu with the same scale and fade as
/// [`Menu::draw_in_theme_motion`]. A closed drop-down draws nothing.
pub fn draw_dropdown_menu_styled<T>(
    p: &mut Painter,
    pal: &Palette,
    dropdown: &mut Dropdown<T>,
    area: Rect,
    travel: f32,
    opacity: f32,
) {
    if let Some(menu) = &mut dropdown.menu {
        menu.draw_in_theme_motion(p, pal, area, travel, opacity);
    }
}

/// The field with the hover look `t` of the way in (0 none, 1 all).
fn draw_at<T>(p: &mut Painter, pal: &Palette, r: Rect, dropdown: &Dropdown<T>, look: Look, t: f32) {
    if !usable(r) {
        return;
    }
    if look.focused && !look.disabled {
        draw_ring(p, pal, r, RADIUS);
    }
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let (shown, ghost) = field_label(dropdown);
    let dot = dropdown.selected_dot();
    if t <= 0.0 || t >= 1.0 {
        let colours = field_colours(pal, t >= 1.0);
        field_in(p, pal, r, shown, colours, look.disabled, dot, ghost);
    } else {
        let (cold_fill, cold_edge) = field_colours(pal, false);
        let (hot_fill, hot_edge) = field_colours(pal, true);
        let colours = (mix(cold_fill, hot_fill, t), mix(cold_edge, hot_edge, t));
        field_in(p, pal, r, shown, colours, look.disabled, dot, ghost);
    }
}

fn field_label<T>(dropdown: &Dropdown<T>) -> (&str, bool) {
    match (dropdown.has_choice(), dropdown.placeholder()) {
        (false, Some(text)) => (text, true),
        _ => (dropdown.selected_label(), false),
    }
}

/// The fill and the edge of the field, with the hover look or without.
fn field_colours(pal: &Palette, hot: bool) -> (Rgb, Rgb) {
    if hot {
        (
            mix(pal.field, pal.text, 0.05),
            mix(pal.line, pal.text, 0.18),
        )
    } else {
        (pal.field, pal.line)
    }
}

/// The settings dialog's drop-down field: `shown` in a rounded box, with the down arrow at its
/// right; `hot` for the pointer over it or its menu open, `off` for a disabled row. The dialog's
/// choice rows draw with this, so that both draw the same pixels.
pub(crate) fn field(p: &mut Painter, pal: &Palette, r: Rect, shown: &str, hot: bool, off: bool) {
    field_in(p, pal, r, shown, field_colours(pal, hot), off, None, false);
}

/// The settings form's drop-down field in a fill and an edge the caller chose
/// ([`Style::dropdown_colours`](crate::settings::Style::dropdown_colours)); `hot` mixes both a
/// little towards the text colour, as the default's hover look does.
pub(crate) fn field_coloured(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    shown: &str,
    (fill, edge): (Rgb, Rgb),
    hot: bool,
) {
    let colours = if hot {
        (mix(fill, pal.text, 0.05), mix(edge, pal.text, 0.18))
    } else {
        (fill, edge)
    };
    field_in(p, pal, r, shown, colours, false, None, false);
}

#[allow(clippy::too_many_arguments)]
fn field_in(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    shown: &str,
    (fill, edge): (Rgb, Rgb),
    off: bool,
    dot: Option<Rgb>,
    ghost: bool,
) {
    p.frame(r, RADIUS, fill, edge);
    field_content(p, pal, r, shown, off, dot, ghost);
}

fn field_content(
    p: &mut Painter,
    pal: &Palette,
    r: Rect,
    shown: &str,
    off: bool,
    dot: Option<Rgb>,
    ghost: bool,
) {
    // With a dot the text starts DOT_ROOM further right and has that much less room.
    let room = if dot.is_some() { DOT_ROOM } else { 0.0 };
    if let Some(c) = dot {
        // The menu's own dot, dimmed as it dims a disabled row's.
        draw_dot(p, r.x + 11.0 + DOT_SIZE / 2.0, r.cy(), c, !off);
    }
    p.text(
        Face::Ui,
        TEXT,
        r.x + 11.0 + room,
        r.cy(),
        shown,
        if off {
            pal.faint
        } else if ghost {
            pal.muted
        } else {
            pal.text
        },
        r.w - 36.0 - room,
    );
    let arrow = if off { pal.faint } else { pal.muted };
    p.icon(glyph::DOWN, 10.0, r.right() - 15.0, r.cy(), arrow);
}

/// A rectangle that can be drawn and hit: finite, with both sides positive.
fn usable(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

#[path = "dropdown_focus.rs"]
mod focus;
pub use focus::{FocusAfter, FocusKeyOutcome};

#[cfg(feature = "host")]
#[path = "dropdown_input.rs"]
mod input;
#[cfg(feature = "host")]
pub use input::InputOutcome;

#[cfg(test)]
#[path = "dropdown_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "dropdown_dot_tests.rs"]
mod dot_tests;

#[cfg(test)]
#[path = "dropdown_reselect_tests.rs"]
mod reselect_tests;
