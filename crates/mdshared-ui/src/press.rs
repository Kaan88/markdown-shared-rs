//! Letting go of every held press in one place, and the press of a button the application
//! hit-tests by hand.
//!
//! A window can lose a press: Alt+Tab, a dialog or another window takes the mouse while a button
//! is down, and no release ever comes ([`host::Event::PressLost`](crate::host::Event::PressLost)).
//! Every widget that holds a press has a `cancel` (or `let_go`, or `cancel_press`) that drops it
//! without acting on what is under the pointer, and every application wrote one function that
//! calls each of them, and forgot some. This module is that function's two halves:
//!
//! - [`LetGo`] is implemented by every model in this crate whose lost press needs nothing more
//!   than "drop it, and draw again if something was held", and [`let_go_all`] calls a list of
//!   them. The application writes the list once, in one function, and calls it on
//!   `PressLost`, on `Focus(false)` and on `Scale` ([`is_lost`] says whether an event of the
//!   host is one of the three).
//! - [`Armed`] is the press of the buttons an application hit-tests itself (caption buttons, a
//!   toolbar, the rows of a list it draws): which one the press began on, whether the release
//!   fires it, and the same `let_go`. It replaces a hand-kept `pressed: Option<Target>`.
//!
//! ```ignore
//! fn let_go(&mut self) -> bool {
//!     press::let_go_all(&mut [
//!         &mut self.buttons,      // press::Armed<Target>
//!         &mut self.search_input, // textfield::FieldInput
//!         &mut self.list_bar,     // scroll::BarPointer
//!         &mut self.menu,         // Option<dropdown::Dropdown<Id>>
//!     ])
//! }
//! // App::event
//! if press::is_lost(&event) && self.let_go() {
//!     cx.request_redraw_all();
//! }
//! ```
//!
//! **Why a trait and a list, not a registry.** A registry that widgets add themselves to would
//! have to keep a reference or a closure to each widget between events, which is the retained
//! tree and the callback this toolkit does without: the application owns its models and passes
//! them in. A trait keeps that: the list in [`let_go_all`] is written where the models live, and
//! the compiler checks every entry. What it cannot check is that the list is complete; each
//! press-holding widget's `cancel` therefore names this call in its doc.
//!
//! **What is not a [`LetGo`], on purpose.** A widget whose answer to a lost press carries
//! something the application must act on is called by hand, in the same function, so that the
//! answer is not thrown away:
//!
//! - [`settings::Form::cancel`](crate::settings::Form::cancel) answers `Outcome::Changed` when a
//!   slider row or a number row was in hand: the value is to be applied and saved.
//! - [`slider::Slider::release`](crate::slider::Slider::release), the knobs' `release`,
//!   [`splitter::Splitter::release`](crate::splitter::Splitter::release) and
//!   [`table::Table::release`](crate::table::Table::release) are their own letting go, and
//!   their `true` is the moment to seek or to save the cut or the widths.
//! - [`seltext::SelectableText::release`](crate::seltext::SelectableText::release) ends a
//!   selection drag and answers nothing; `propgrid::PropGrid::release` can make a link click,
//!   which a caller that lost the press takes (`take_link_click`, `take_button_press`) and
//!   drops.
//! - `FieldInput::on_event`, `FramedField::on_event`, the hosted text area
//!   (`TextArea::on_event`) and the hosted rich view (`RichView::on_event`) let go by
//!   themselves when they are given `PressLost`, `Focus(false)` and `Scale`: pass them every
//!   event, as their docs say, and leave them out of the list.
//! - The routers of the drop-down (`Dropdown::input_event`), the menu button
//!   (`MenuButton::input_event`), the combo box (`ComboBox::on_event`), the search box
//!   (`Search::input_event`) and `Popover::on_event` let go of their own press on `PressLost`
//!   and `Focus(false)` only, **not on `Scale`**: a press held across a change of scale stays
//!   held. Pass them every event, and on `Scale` let them go by hand by putting the widget in
//!   the list (each is a [`LetGo`]; the combo box and the search box pass `Scale` on to their
//!   `FieldInput`, which lets go of the field's own press). The popover's `on_event` drops its
//!   latched release on `PressLost` only; `Focus(false)` closes it.
//!
//! Deliberately not here: a stored list of widgets, a callback, the redraw (the caller asks for
//! it when the answer is true), the focus a lost keyboard also takes (`focus_lost` of the
//! widgets that have one), and putting a dragged value back (a lost pointer is not the person
//! asking for that; Escape is).

/// A model that may be holding a press, and can drop it without acting.
///
/// `let_go` is the widget's own `cancel` (or `let_go`, or `cancel_press`): the press is
/// forgotten, nothing is chosen, toggled or fired, a later release does nothing, and what a
/// drag already changed (a scroll offset, a selection, a colour) stays where the drag left it.
/// It answers whether anything was held or closed, which is whether to draw again; when
/// nothing was held it answers false, and it is safe to call on every `PressLost`,
/// `Focus(false)` and `Scale`. It may still tidy state that is not a press (the date picker's
/// `cancel` also clears digits typed but not yet taken), so do not read a false as "nothing
/// changed", only as "nothing to draw for".
///
/// Implemented in this crate for [`Armed`], and for every widget model listed in the
/// [module](self) doc's first group. An application implements it for a widget of its own to
/// put it in the same list.
pub trait LetGo {
    /// Drops a press under way without acting on it. True when there was one (draw again).
    fn let_go(&mut self) -> bool;
}

/// Lets go of every holder in `holders`, all of them even after one answered true, and answers
/// whether any held a press: the one call for `PressLost`, `Focus(false)` and `Scale`. An empty
/// list answers false.
pub fn let_go_all(holders: &mut [&mut dyn LetGo]) -> bool {
    let mut any = false;
    for holder in holders.iter_mut() {
        any |= holder.let_go();
    }
    any
}

/// Whether `event` is one after which no held press may be kept:
/// [`PressLost`](crate::host::Event::PressLost) (no release is coming), `Focus(false)` (the
/// window lost the keyboard; with the host a `PressLost` follows for each button that was
/// down, but a widget armed by the keyboard is let go here) and `Scale` (every rectangle a
/// press was measured in has moved). Call the application's one let-go function when it is
/// true. `Focus(true)` and everything else is false.
#[cfg(feature = "host")]
pub fn is_lost(event: &crate::host::Event) -> bool {
    use crate::host::Event;
    matches!(
        event,
        Event::PressLost { .. } | Event::Focus(false) | Event::Scale(_)
    )
}

/// Nothing to let go of when it is not there (a popup that is closed, a pane not shown).
impl<T: LetGo> LetGo for Option<T> {
    fn let_go(&mut self) -> bool {
        self.as_mut().is_some_and(LetGo::let_go)
    }
}

/// Every one of them is let go.
impl<T: LetGo> LetGo for [T] {
    fn let_go(&mut self) -> bool {
        let mut any = false;
        for holder in self.iter_mut() {
            any |= holder.let_go();
        }
        any
    }
}

/// Every one of them is let go.
impl<T: LetGo> LetGo for Vec<T> {
    fn let_go(&mut self) -> bool {
        self.as_mut_slice().let_go()
    }
}

impl<T: LetGo + ?Sized> LetGo for Box<T> {
    fn let_go(&mut self) -> bool {
        (**self).let_go()
    }
}

impl<T: LetGo + ?Sized> LetGo for &mut T {
    fn let_go(&mut self) -> bool {
        (**self).let_go()
    }
}

/// The press of a set of buttons the application hit-tests itself: which one the press began
/// on, and whether the release fires it.
///
/// `K` names a button (an enum of the application's targets, an index, an id). The application
/// finds what is under the pointer, as it does for the hover, and passes it in:
///
/// - [`press`](Self::press) with the button under the pointer arms it;
/// - [`release`](Self::release) with what is under the pointer then answers the button to act
///   on, only when it is the armed one: a press that slid off its button fires nothing;
/// - [`let_go`](LetGo::let_go) (or [`cancel`](Self::cancel)) drops the press, so that the
///   release that comes later, or never, fires nothing;
/// - [`shows_pressed`](Self::shows_pressed) is the pressed look: armed, and the pointer on it.
///
/// One button is armed at a time, as one mouse button is tracked at a time: a second press
/// before the release replaces the first. Nothing is fired by `press`, by `let_go`, or by a
/// release with nothing armed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Armed<K> {
    held: Option<K>,
}

impl<K> Default for Armed<K> {
    fn default() -> Armed<K> {
        Armed::new()
    }
}

impl<K> Armed<K> {
    /// Nothing armed.
    pub const fn new() -> Armed<K> {
        Armed { held: None }
    }

    /// The button the press began on, while it is held.
    pub fn held(&self) -> Option<&K> {
        self.held.as_ref()
    }

    /// Whether a press is held.
    pub fn is_armed(&self) -> bool {
        self.held.is_some()
    }

    /// Drops the press without firing: for a lost press, and when the armed button is removed
    /// or disabled in the middle of it. True when one was held (draw again). The same as
    /// [`LetGo::let_go`].
    pub fn cancel(&mut self) -> bool {
        self.held.take().is_some()
    }
}

impl<K: PartialEq> Armed<K> {
    /// A press began on `key`: it is armed, in place of any other. True when that changed what
    /// is armed (draw again). The application does not act yet.
    pub fn press(&mut self, key: K) -> bool {
        if self.held.as_ref() == Some(&key) {
            return false;
        }
        self.held = Some(key);
        true
    }

    /// The button went up over `over` (the button under the pointer now, `None` over none):
    /// the press ends, and the answer is the button to act on, only when it is the one the
    /// press began on. `None`, and nothing to do, when the pointer left it, when nothing was
    /// armed, and after [`cancel`](Self::cancel).
    pub fn release(&mut self, over: Option<&K>) -> Option<K> {
        let held = self.held.take()?;
        (over == Some(&held)).then_some(held)
    }

    /// Whether `key` is the armed button.
    pub fn is(&self, key: &K) -> bool {
        self.held.as_ref() == Some(key)
    }

    /// Whether `key` is drawn pressed: it is armed and the pointer is over it (`over` is the
    /// button under the pointer). A press that slid off shows the button at rest, as it will
    /// not fire.
    pub fn shows_pressed(&self, key: &K, over: Option<&K>) -> bool {
        self.is(key) && over == Some(key)
    }
}

impl<K> LetGo for Armed<K> {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

#[cfg(test)]
#[path = "press_tests.rs"]
mod tests;
