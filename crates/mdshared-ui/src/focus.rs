//! Which widget has the keyboard, and the Tab order over the widgets a frame declares.
//!
//! A window's widgets come and go: a pane closes, a dialog opens, a field is hidden. The
//! application declares, once per frame, the widgets that take the keyboard now, by calling
//! [`Focus::begin_frame`], one [`Focus::add`] per widget in the order Tab should visit them,
//! and [`Focus::end_frame`]. The model answers which one holds the focus
//! ([`Focus::focused`], [`Focus::is_focused`]) and whether its ring shows
//! ([`Focus::ring_visible`], which follows the last input: a key shows rings and a pointer
//! hides them until the next key). It moves the focus for Tab ([`Focus::tab`]), a click
//! ([`Focus::focus`]), a blur ([`Focus::blur`]) or a closing scope ([`Focus::pop_scope`]).
//!
//! A widget that is no longer declared loses the focus, and the focus goes to the widget that
//! took its place in the order, else to the one before it, else nowhere. A scope
//! ([`Focus::push_scope`]) is a dialog or a menu: Tab visits only the widgets declared in it,
//! and closing it ([`Focus::pop_scope`]) returns the focus to the widget that had it before.
//! Scopes nest.
//!
//! A group ([`Focus::add_in_group`]) is a pane of the window: a sidebar, a list, a reader.
//! F6 ([`Focus::next_group`]) moves the focus from one group to the next, as it does between
//! the panes of Windows applications, and lands where the focus last was in that group. Tab
//! does not see groups: it walks the whole order, across them. [`Focus::focused_group`] says
//! which pane to draw as the active one.
//!
//! The caller owns the widgets, their values, their hits and their keys; the model holds only
//! ids, so the id type is the application's own (`K: Copy + Eq`, a `u32` or an enum). It draws
//! nothing but the focus ring ([`draw_ring`]), and reads no clock. Deliberately not here: the
//! arrow keys, Enter and Escape; modal window behaviour beyond Tab containment (no backdrop,
//! no dismissal); a text field's own focus and caret; the focused look of a widget, which each
//! widget takes as a flag ([`slider::Look::focused`](crate::slider::Look),
//! [`Tick`](crate::check::Tick)); what a screen reader should say (roadmap W8); and a second
//! focus model for [`settings::Form`](crate::settings::Form), which keeps its own.
//!
//! ```text
//! focus.begin_frame();
//! focus.add(Widget::FileMenu);
//! focus.add_with(Widget::Find, Options::no_tab_stop());
//! focus.add(Widget::Editor);
//! focus.add_in_group(Widget::ListPane, Widget::Messages);
//! focus.end_frame();
//! ```

use crate::gfx::{Painter, Path, Rect};
use crate::theme::Palette;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// The thickness of the focus ring in logical px. It runs one px outside the rectangle it
/// marks, so it reaches three px outside it.
pub const RING: f32 = 2.0;

/// The distance from the marked rectangle's edge to the middle of the ring's line.
const GAP: f32 = 1.0 + RING / 2.0;

/// How a widget joins the Tab order. [`add`](Focus::add) uses [`Options::new`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    /// Tab stops at the widget. A widget that is not a Tab stop can still take the focus from
    /// a press, and Tab passes over it.
    pub tab_stop: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options::new()
    }
}

impl Options {
    /// The options of an ordinary widget: Tab stops at it.
    pub const fn new() -> Options {
        Options { tab_stop: true }
    }

    /// The options of a widget Tab passes over, such as a click-only control or a label with a
    /// link in it. A press can still focus it.
    pub const fn no_tab_stop() -> Options {
        Options { tab_stop: false }
    }
}

/// One widget as a frame declared it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Decl<K> {
    id: K,
    /// The scope it was declared in; `None` is the base, what is left when no scope is open.
    scope: Option<K>,
    /// The group (pane) it belongs to, if any. Groups are declared in the base only.
    group: Option<K>,
    tab_stop: bool,
}

/// A scope that is open, and what closing it has to restore.
#[derive(Clone, Copy, Debug)]
struct Scope<K> {
    id: K,
    /// The widget that had the focus when the scope opened, if any.
    before: Option<K>,
    /// The Tab stop that followed `before` in the order then, for when `before` is gone.
    next: Option<K>,
    /// The Tab stop that came before `before`, for the same reason.
    previous: Option<K>,
    /// Opened by `push_scope_returning`: `before` is the widget the caller named, and closing
    /// gives the focus to it only while it is a declared Tab stop.
    returning: bool,
}

/// A scope pushed since the last ended frame: its first widget takes the focus then.
#[derive(Clone, Copy, Debug)]
struct Pending<K> {
    scope: K,
    /// The widget the caller named, which wins over the scope's first.
    on: Option<K>,
    /// No widget was named: the scope's first Tab stop takes the focus, not its first widget.
    first_stop: bool,
}

#[derive(Clone, Debug)]
struct Index<K> {
    hash: fn(&K) -> u64,
    heads: HashMap<u64, usize>,
    next: Vec<Option<usize>>,
    last_heads: HashMap<u64, usize>,
    last_next: Vec<Option<usize>>,
}

fn hash_id<K: Hash>(id: &K) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}

/// The keyboard focus over the widgets an application declares each frame, the Tab order, the
/// ring's visibility and the stack of open scopes.
///
/// The id type is the application's: any `Copy + Eq` type, so a `u32`, an enum or a newtype.
/// A `Focus` holds no widget, no rectangle and no event; the application asks it where the
/// focus is and tells it what the user did. Its cost is one small entry per declared widget and
/// one per open scope; the opt-in index keeps additional entries for the current and previous
/// frame's IDs.
#[derive(Clone, Debug)]
pub struct Focus<K> {
    /// What the last [`begin_frame`](Focus::begin_frame)..[`end_frame`](Focus::end_frame)
    /// declared, in declaration order. A widget is declared once: a second call with the same
    /// id in one frame is ignored, and the first call's options stand.
    declared: Vec<Decl<K>>,
    index: Option<Index<K>>,
    current: Option<K>,
    /// Lets hosted controls detect a focus change between the events they receive.
    #[cfg(feature = "host")]
    current_revision: u64,
    /// Rings show: the last input that moved the focus or was typed was the keyboard.
    ring: bool,
    scopes: Vec<Scope<K>>,
    pending: Option<Pending<K>>,
    /// The ids that were in the active scope's order at the last ended frame, which says where
    /// a widget that disappears was standing.
    last_order: Vec<K>,
    /// Per group, the widget that last had the focus in it, while both are still declared.
    remembered: Vec<(K, K)>,
    /// After a returning scope closed: the widget the focus went back to and the stops that
    /// stood after and before it, for the next ended frame, in case it is gone by then.
    returning: Option<(K, Option<K>, Option<K>)>,
}

impl<K> Default for Focus<K> {
    fn default() -> Focus<K> {
        Focus {
            declared: Vec::new(),
            index: None,
            current: None,
            #[cfg(feature = "host")]
            current_revision: 0,
            ring: false,
            scopes: Vec::new(),
            pending: None,
            last_order: Vec::new(),
            remembered: Vec::new(),
            returning: None,
        }
    }
}

impl<K> Focus<K> {
    /// A model with nothing declared and no focus.
    pub fn new() -> Focus<K> {
        Focus::default()
    }
}

impl<K: Hash> Focus<K> {
    /// Creates a focus model with an index for IDs implementing `Hash`. The index is reused
    /// across frames, and equality still decides duplicate IDs even when hashes collide.
    /// The ordinary [`Focus::new`] remains available for IDs that implement only `Copy + Eq`.
    pub fn new_indexed() -> Focus<K> {
        Focus {
            index: Some(Index {
                hash: hash_id::<K>,
                heads: HashMap::new(),
                next: Vec::new(),
                last_heads: HashMap::new(),
                last_next: Vec::new(),
            }),
            ..Focus::default()
        }
    }
}

impl<K: Copy + Eq> Focus<K> {
    // ---- declaration ---------------------------------------------------------------------

    /// Starts a frame's declaration: the widgets of the last frame are forgotten, the focus is
    /// kept until [`end_frame`](Focus::end_frame) settles it. Call it once per frame, before
    /// the adds and the drawing that records what exists.
    pub fn begin_frame(&mut self) {
        self.declared.clear();
        if let Some(index) = &mut self.index {
            index.heads.clear();
            index.next.clear();
        }
    }

    /// Declares a widget in the base scope as a Tab stop, after everything declared before it.
    /// A second declaration of the same id in one frame is ignored, options and all.
    pub fn add(&mut self, id: K) {
        self.declare(None, id, Options::new());
    }

    /// [`add`](Focus::add) with the widget's options: a widget that is not a Tab stop is
    /// skipped by Tab but can still take the focus from a press.
    pub fn add_with(&mut self, id: K, options: Options) {
        self.declare(None, id, options);
    }

    /// Declares a widget inside `scope`, in that scope's own order. Tab visits it only while
    /// `scope` is the innermost open one. Declaring into a scope that is not on the stack is
    /// allowed and harmless: the widget exists for the focus it may already have, but Tab does
    /// not reach it.
    pub fn add_in(&mut self, scope: K, id: K) {
        self.declare(Some(scope), id, Options::new());
    }

    /// [`add_in`](Focus::add_in) with the widget's options.
    pub fn add_in_with(&mut self, scope: K, id: K, options: Options) {
        self.declare(Some(scope), id, options);
    }

    /// Declares a widget in the base scope as a Tab stop, as [`add`](Focus::add) does, and puts
    /// it in `group`: a pane of the window that [`next_group`](Focus::next_group) (F6) moves
    /// between. The groups are ordered by the first widget declared in each, and a group's
    /// widgets need not be declared one after the other. Tab ignores groups and visits the
    /// widget at its place in the whole order. A group id is any value of the id type; it
    /// names a group, not a widget, and may equal a widget's id without harm.
    pub fn add_in_group(&mut self, group: K, id: K) {
        self.declare_in(None, Some(group), id, Options::new());
    }

    /// [`add_in_group`](Focus::add_in_group) with the widget's options. A group none of whose
    /// widgets is a Tab stop is passed over by F6.
    pub fn add_in_group_with(&mut self, group: K, id: K, options: Options) {
        self.declare_in(None, Some(group), id, options);
    }

    fn declare(&mut self, scope: Option<K>, id: K, options: Options) {
        self.declare_in(scope, None, id, options);
    }

    fn declare_in(&mut self, scope: Option<K>, group: Option<K>, id: K, options: Options) {
        if self.slot(id).is_some() {
            return;
        }
        if let Some(index) = &mut self.index {
            let hash = (index.hash)(&id);
            let previous = index.heads.insert(hash, self.declared.len());
            index.next.push(previous);
        }
        self.declared.push(Decl {
            id,
            scope,
            group,
            tab_stop: options.tab_stop,
        });
    }

    fn slot(&self, id: K) -> Option<usize> {
        if let Some(index) = &self.index {
            let mut slot = index.heads.get(&(index.hash)(&id)).copied();
            while let Some(i) = slot {
                if self.declared[i].id == id {
                    return Some(i);
                }
                slot = index.next[i];
            }
            None
        } else {
            self.declared.iter().position(|d| d.id == id)
        }
    }

    fn last_slot(&self, id: K) -> Option<usize> {
        if let Some(index) = &self.index {
            let mut slot = index.last_heads.get(&(index.hash)(&id)).copied();
            while let Some(i) = slot {
                if self.last_order[i] == id {
                    return Some(i);
                }
                slot = index.last_next[i];
            }
            None
        } else {
            self.last_order.iter().position(|&x| x == id)
        }
    }

    /// Ends the frame's declaration and settles the focus.
    ///
    /// A scope opened since the last frame takes the focus, on the widget it named or on the
    /// first it declared (none when it declared none, and it keeps waiting for the first
    /// widget of a later frame). A focused widget that is no longer declared anywhere is
    /// replaced by the Tab stop that took its place in the order, else the one before it, else
    /// none. A focused widget that is still declared keeps the focus, even when Tab would not
    /// visit it (a non-Tab-stop widget, or one behind a scope opened without
    /// [`push_scope`](Focus::push_scope)).
    pub fn end_frame(&mut self) {
        let active = self.active_scope();
        let order = self.order(active);

        let mut settled = false;
        let mut named = None;
        if let Some(pending) = self.pending.as_ref()
            && Some(pending.scope) == active
        {
            if order.is_empty() {
                self.set_current(None);
                settled = true;
            } else {
                let first = if pending.first_stop {
                    order
                        .iter()
                        .find(|&&(_, stop)| stop)
                        .map_or(order[0].0, |e| e.0)
                } else {
                    order[0].0
                };
                named = Some(
                    pending
                        .on
                        .filter(|&id| {
                            self.slot(id)
                                .is_some_and(|i| self.declared[i].scope == active)
                        })
                        .unwrap_or(first),
                );
            }
        }
        if let Some(id) = named {
            self.set_current(Some(id));
            self.pending = None;
            settled = true;
        }

        // A widget the focus was handed back to by a returning scope, and that vanished in the
        // frame after: the stop that stood after it, else before it, not a place worked out
        // from the closed scope's order.
        let returning = self.returning.take();
        if !settled
            && let Some((target, next, previous)) = returning
            && self.current == Some(target)
            && self.slot(target).is_none()
        {
            let stop = |id: K| {
                self.slot(id)
                    .is_some_and(|i| self.declared[i].scope == active && self.declared[i].tab_stop)
            };
            let found = next
                .filter(|&id| stop(id))
                .or_else(|| previous.filter(|&id| stop(id)));
            if found.is_some() {
                self.set_current(found);
                settled = true;
            }
        }

        if !settled
            && let Some(current) = self.current
            && self.slot(current).is_none()
        {
            // The widget is gone: take its place in the order, else the last stop left.
            let stops: Vec<K> = order
                .iter()
                .filter(|&&(_, tab_stop)| tab_stop)
                .map(|&(id, _)| id)
                .collect();
            let at = self.last_slot(current).unwrap_or(self.last_order.len());
            // `at` counts every widget of the order, Tab stop or not, so the place is looked up
            // in the whole order and the first Tab stop from there takes it.
            let landing = order
                .get(at..)
                .and_then(|rest| rest.iter().find(|&&(_, tab_stop)| tab_stop))
                .map(|&(id, _)| id)
                .or_else(|| stops.last().copied());
            self.set_current(landing);
        }

        self.last_order.clear();
        if let Some(index) = &mut self.index {
            index.last_heads.clear();
            index.last_next.clear();
            for &(id, _) in &order {
                let previous = index
                    .last_heads
                    .insert((index.hash)(&id), self.last_order.len());
                index.last_next.push(previous);
                self.last_order.push(id);
            }
        } else {
            self.last_order.extend(order.iter().map(|&(id, _)| id));
        }

        // Remember where the focus is, then forget what this frame no longer declares in its
        // group: a removed widget, or a whole group that went away.
        self.remember();
        let mut remembered = std::mem::take(&mut self.remembered);
        remembered.retain(|&(group, id)| {
            self.slot(id).is_some_and(|i| {
                self.declared[i].scope.is_none() && self.declared[i].group == Some(group)
            })
        });
        self.remembered = remembered;
    }

    // ---- questions -----------------------------------------------------------------------

    /// The widget with the focus, or `None` when nothing has it.
    pub fn focused(&self) -> Option<K> {
        self.current
    }

    /// Whether `id` is the widget with the focus. It does not ask whether the widget is
    /// declared: an id that has vanished keeps the focus until [`end_frame`](Focus::end_frame)
    /// moves it.
    pub fn is_focused(&self, id: K) -> bool {
        self.current == Some(id)
    }

    /// Whether `id` has the focus and its ring shows. The ring shows only after a key moved the
    /// focus or was typed into it; a pointer press or a click hides it until the next key.
    pub fn ring_visible(&self, id: K) -> bool {
        self.ring && self.current == Some(id)
    }

    /// Whether the current scope declares this widget as a Tab stop.
    pub(crate) fn is_tab_stop(&self, id: K) -> bool {
        let active = self.active_scope();
        self.slot(id)
            .is_some_and(|i| self.declared[i].scope == active && self.declared[i].tab_stop)
    }

    /// Changes the focused widget and records whether it changed since the last event.
    fn set_current(&mut self, current: Option<K>) -> bool {
        let changed = self.current != current;
        #[cfg(feature = "host")]
        if changed {
            self.current_revision = self.current_revision.wrapping_add(1);
        }
        self.current = current;
        changed
    }

    /// The revision of the focused widget, which changes whenever focus moves.
    #[cfg(feature = "host")]
    pub(crate) fn current_revision(&self) -> u64 {
        self.current_revision
    }

    // ---- input ---------------------------------------------------------------------------

    /// Moves the focus to the next Tab stop in the active scope (the previous one with
    /// `shift`), wrapping round at either end, and shows the rings: this was the keyboard.
    /// Returns whether there was a Tab stop to move to; when the active scope has none, the
    /// focus stays where it is and the answer is `false`, so the application may let Tab do
    /// something else (move between panes, leave the window).
    pub fn tab(&mut self, shift: bool) -> bool {
        self.tab_from(self.current, shift)
    }

    /// Traverses from an explicit anchor, which can be declared without a Tab stop. When it
    /// is gone, traversal starts at the first or last stop, according to the direction.
    pub(crate) fn tab_from(&mut self, anchor: Option<K>, shift: bool) -> bool {
        self.ring = true;
        let active = self.active_scope();
        let at = anchor
            .and_then(|id| self.slot(id))
            .filter(|&i| self.declared[i].scope == active);
        let is_stop = |d: &&Decl<K>| d.scope == active && d.tab_stop;
        let next = if shift {
            at.and_then(|i| self.declared[..i].iter().rev().find(is_stop))
                .or_else(|| self.declared.iter().rev().find(is_stop))
        } else {
            at.and_then(|i| self.declared[i + 1..].iter().find(is_stop))
                .or_else(|| self.declared.iter().find(is_stop))
        }
        .map(|d| d.id);
        let Some(next) = next else {
            return false;
        };
        self.set_current(Some(next));
        self.remember();
        true
    }

    /// Puts the focus on `id` because the pointer chose it (a click, a press on a field), and
    /// hides the rings until the next key. Returns whether the focus was somewhere else, which
    /// is what an application needs to know to redraw. `id` need not be declared here: a press
    /// usually arrives after the frame that drew the widget.
    pub fn focus(&mut self, id: K) -> bool {
        let changed = self.set_current(Some(id));
        self.ring = false;
        self.remember();
        changed
    }

    /// Takes the focus off every widget, hiding the rings. Nothing has the focus until a Tab or
    /// a [`focus`](Focus::focus) gives it back.
    pub fn blur(&mut self) {
        self.set_current(None);
        self.ring = false;
    }

    /// Records that the keyboard was used (a key typed into the focused field, an arrow key
    /// that moved inside a widget): the rings show again until the pointer is used.
    pub fn key_used(&mut self) {
        self.ring = true;
    }

    /// Records that the pointer was used (a press, a wheel turn, a drag): the rings hide until
    /// the next key.
    pub fn pointer_used(&mut self) {
        self.ring = false;
    }

    // ---- groups --------------------------------------------------------------------------

    /// Moves the focus to the next group (the previous one with `shift`), the F6 and Shift+F6
    /// of a window with panes, wrapping round at either end, and shows the rings: this was the
    /// keyboard. Returns whether the focus moved into a group.
    ///
    /// The groups are those of the last ended frame, ordered by the first widget declared in
    /// each; a group with no Tab stop is passed over. The focus lands on the widget that last
    /// had it in that group, if it is still declared there (a widget a press focused counts,
    /// Tab stop or not), else on the group's first Tab stop. From a focused widget in no
    /// group, the next group is the first one that starts after it in the order, and the
    /// previous one the last that starts before it; with nothing focused, it is the first
    /// group (the last with `shift`). With one group, F6 goes back to where the focus last was
    /// in it.
    ///
    /// While a scope is open, F6 does nothing and answers `false`. A dialog or a menu holds the
    /// keyboard until it closes, and its scope promises to give the focus back to the widget
    /// that had it before; F6 moving the focus out to a pane behind it would break both and
    /// leave a menu open with the focus elsewhere. The panes are the window's, not the
    /// dialog's, so there is nothing inside the scope for F6 to move between either. The
    /// `false` lets the application give the key to the dialog or close the menu.
    ///
    /// With no group, or none with a Tab stop, the focus stays where it is and the answer is
    /// `false`.
    pub fn next_group(&mut self, shift: bool) -> bool {
        self.ring = true;
        if !self.scopes.is_empty() {
            return false;
        }
        self.remember();
        let base: Vec<&Decl<K>> = self.declared.iter().filter(|d| d.scope.is_none()).collect();
        // The groups with a Tab stop, each with the place of its first widget in the base.
        let mut groups: Vec<(K, usize)> = Vec::new();
        for (i, d) in base.iter().enumerate() {
            if let Some(g) = d.group
                && !groups.iter().any(|&(x, _)| x == g)
            {
                groups.push((g, i));
            }
        }
        groups.retain(|&(g, _)| base.iter().any(|d| d.group == Some(g) && d.tab_stop));
        if groups.is_empty() {
            return false;
        }
        let n = groups.len();
        let from = self
            .focused_group()
            .and_then(|g| groups.iter().position(|&(x, _)| x == g));
        let target = match from {
            Some(i) if shift => (i + n - 1) % n,
            Some(i) => (i + 1) % n,
            None => {
                let at = self
                    .current
                    .and_then(|id| base.iter().position(|d| d.id == id));
                match at {
                    Some(at) if shift => groups
                        .iter()
                        .rposition(|&(_, start)| start < at)
                        .unwrap_or(n - 1),
                    Some(at) => groups
                        .iter()
                        .position(|&(_, start)| start > at)
                        .unwrap_or(0),
                    None if shift => n - 1,
                    None => 0,
                }
            }
        };
        let group = groups[target].0;
        let in_group = |id: K| base.iter().any(|d| d.id == id && d.group == Some(group));
        let landing = self
            .remembered
            .iter()
            .find(|&&(g, id)| g == group && in_group(id))
            .map(|&(_, id)| id)
            .or_else(|| {
                base.iter()
                    .find(|d| d.group == Some(group) && d.tab_stop)
                    .map(|d| d.id)
            });
        if landing.is_none() {
            return false;
        }
        self.set_current(landing);
        true
    }

    /// The group `id` was declared in by the last frame, or `None` when it is in no group, in
    /// a scope, or not declared.
    pub fn group_of(&self, id: K) -> Option<K> {
        self.slot(id).and_then(|i| {
            let d = &self.declared[i];
            if d.scope.is_none() { d.group } else { None }
        })
    }

    /// The group of the focused widget: the pane to draw as the active one. `None` when
    /// nothing has the focus, or the focused widget is in no group or in a scope.
    pub fn focused_group(&self) -> Option<K> {
        self.current.and_then(|id| self.group_of(id))
    }

    /// Records the focused widget as the one its group returns to.
    fn remember(&mut self) {
        let Some(id) = self.current else {
            return;
        };
        let Some(group) = self.group_of(id) else {
            return;
        };
        match self.remembered.iter_mut().find(|(g, _)| *g == group) {
            Some(entry) => entry.1 = id,
            None => self.remembered.push((group, id)),
        }
    }

    // ---- scopes --------------------------------------------------------------------------

    /// Opens a scope: a dialog, a menu, a popover. At the next
    /// [`end_frame`](Focus::end_frame) the focus moves to the first widget declared in it
    /// (none when it declares none yet), and Tab then visits only that scope's widgets, in
    /// their own declaration order, wrapping inside it. While a scope is open, the widgets
    /// declared outside it are still declared, so they keep a focus they are given, but Tab
    /// does not reach them.
    ///
    /// The ring's visibility does not change: a dialog opened from the keyboard keeps the
    /// rings the last key showed, and one opened by a click opens without.
    ///
    /// A scope id names one open scope, so pushing the same id twice for two different things
    /// makes them one as far as Tab is concerned.
    pub fn push_scope(&mut self, scope: K) {
        self.open(scope, None, None);
    }

    /// [`push_scope`](Focus::push_scope), with `id` taking the focus instead of the scope's
    /// first widget when the scope declares it. A caller uses it for a dialog that starts on
    /// its text field, or a menu that starts on the item the pointer is over.
    pub fn push_scope_on(&mut self, scope: K, id: K) {
        self.open(scope, Some(id), None);
    }

    /// [`push_scope_on`](Focus::push_scope_on) for a scope that gives the focus back to `to`
    /// (an anchor), not to whatever had it, and that moves to `on`, else to the scope's first
    /// Tab stop (not its first widget), at the next end of frame. Neither the focus nor the
    /// rings change now. See [`flyout::open_scope_returning`](crate::flyout::open_scope_returning).
    pub(crate) fn push_scope_returning(&mut self, scope: K, to: K, on: Option<K>) {
        self.open(scope, on, Some(to));
    }

    fn open(&mut self, scope: K, on: Option<K>, returning: Option<K>) {
        let active = self.active_scope();
        let before = if returning.is_some() {
            returning
        } else {
            self.current
        };
        let at = before
            .and_then(|id| self.slot(id))
            .filter(|&i| self.declared[i].scope == active);
        let next = at.and_then(|i| {
            self.declared[i + 1..]
                .iter()
                .find(|d| d.scope == active && d.tab_stop)
                .map(|d| d.id)
        });
        let previous = at.and_then(|i| {
            self.declared[..i]
                .iter()
                .rev()
                .find(|d| d.scope == active && d.tab_stop)
                .map(|d| d.id)
        });
        self.scopes.push(Scope {
            id: scope,
            before,
            next,
            previous,
            returning: returning.is_some(),
        });
        self.pending = Some(Pending {
            scope,
            on,
            first_stop: returning.is_some(),
        });
    }

    /// Closes the innermost scope and returns the focus to where it was before that scope
    /// opened: the widget that had it, if it is still declared; otherwise the Tab stop that
    /// followed it then, otherwise the one before it, otherwise the scope below's first Tab
    /// stop, otherwise nothing. Does nothing and answers `false` when no scope is open.
    ///
    /// The widgets are those declared in the last ended frame, because a scope usually closes
    /// between frames, while the application handles the key or click that closes it.
    pub fn pop_scope(&mut self) -> bool {
        self.pop_scope_with_fallback(None)
    }

    fn pop_scope_with_fallback(&mut self, backwards: Option<bool>) -> bool {
        let Some(scope) = self.scopes.pop() else {
            return false;
        };
        if let Some(pending) = self.pending
            && !self.scopes.iter().any(|s| s.id == pending.scope)
        {
            self.pending = None;
        }
        let active = self.active_scope();
        let order = self.order(active);
        let stops: Vec<K> = order
            .iter()
            .filter(|&&(_, tab_stop)| tab_stop)
            .map(|&(id, _)| id)
            .collect();
        let declared = |id: K| {
            self.slot(id)
                .is_some_and(|i| self.declared[i].scope == active)
        };
        if scope.returning {
            let stop = |id: K| {
                self.slot(id)
                    .is_some_and(|i| self.declared[i].scope == active && self.declared[i].tab_stop)
            };
            let to = scope.before.filter(|&id| stop(id));
            let fallback = || {
                let next = scope.next.filter(|&id| stop(id));
                let previous = scope.previous.filter(|&id| stop(id));
                match backwards {
                    Some(true) => previous.or_else(|| stops.last().copied()),
                    Some(false) => next.or_else(|| stops.first().copied()),
                    None => next.or(previous).or_else(|| stops.first().copied()),
                }
            };
            self.set_current(to.or_else(fallback));
            self.returning = to.map(|to| (to, scope.next, scope.previous));
            return true;
        }
        let landing = match scope.before {
            Some(before) if declared(before) => Some(before),
            Some(_) => scope
                .next
                .filter(|&id| declared(id))
                .or_else(|| scope.previous.filter(|&id| declared(id)))
                .or_else(|| stops.first().copied()),
            None => None,
        };
        self.set_current(landing);
        true
    }

    /// Whether the top scope is this scope and was opened to return to this anchor.
    pub(crate) fn has_top_returning_scope(&self, scope: K, anchor: K) -> bool {
        self.scopes
            .last()
            .is_some_and(|s| s.id == scope && s.returning && s.before == Some(anchor))
    }

    /// Whether a different open scope currently covers this one.
    pub(crate) fn scope_is_covered(&self, scope: K) -> bool {
        self.scopes
            .split_last()
            .is_some_and(|(top, below)| top.id != scope && below.iter().any(|s| s.id == scope))
    }

    /// Closes the top returning scope for the named anchor. For a Tab dismissal, the
    /// fallback when its anchor is gone follows the requested direction.
    pub(crate) fn pop_returning_scope(
        &mut self,
        scope: K,
        anchor: K,
        backwards: Option<bool>,
    ) -> bool {
        self.has_top_returning_scope(scope, anchor) && self.pop_scope_with_fallback(backwards)
    }

    /// The innermost open scope, or `None` when only the base is open.
    pub fn scope(&self) -> Option<K> {
        self.scopes.last().map(|s| s.id)
    }

    fn active_scope(&self) -> Option<K> {
        self.scopes.last().map(|s| s.id)
    }

    /// The widgets declared in `scope`, in order, with whether Tab stops at each.
    fn order(&self, scope: Option<K>) -> Vec<(K, bool)> {
        self.declared
            .iter()
            .filter(|d| d.scope == scope)
            .map(|d| (d.id, d.tab_stop))
            .collect()
    }
}

/// Draws the focus ring around `r`: an accent line [`RING`] px thick that starts one px outside
/// `r`, so it reaches three px outside and never covers the rounded widget. The corners are
/// rounded by `radius`, clamped to half the shorter side; a radius that is not finite counts as
/// zero.
///
/// The widget is drawn after it, as the settings dialog draws its controls; the ring lies
/// outside `r` and needs no background of its own. Its corners follow `radius`, so the four
/// square corners of `r` outside the rounded ones are between the ring and the widget, as they
/// are outside the widget itself. A rectangle with a side that is not positive or not finite
/// draws nothing.
pub fn draw_ring(p: &mut Painter, pal: &Palette, r: Rect, radius: f32) {
    let numbers = [r.x, r.y, r.w, r.h];
    if numbers.iter().any(|v| !v.is_finite()) || r.w <= 0.0 || r.h <= 0.0 {
        return;
    }
    let outer = r.inset(-GAP);
    let radius = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let radius = (radius + GAP)
        .min(outer.w / 2.0)
        .min(outer.h / 2.0)
        .max(0.0);
    p.stroke_path(&rounded_rect(outer, radius), RING, pal.accent, 1.0);
}

/// A closed rounded rectangle through the corners of `r`, each corner a quarter circle of
/// `radius` approximated by a cubic (with the constant that keeps it within a fraction of a
/// pixel of a circle).
pub(crate) fn rounded_rect(r: Rect, radius: f32) -> Path {
    const KAPPA: f32 = 0.552_284_8;
    let (x0, y0, x1, y1) = (r.x, r.y, r.right(), r.bottom());
    let radius = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.0);
    let k = radius * KAPPA;
    Path::new()
        .move_to(x0 + radius, y0)
        .line_to(x1 - radius, y0)
        .curve_to(
            (x1 - radius + k, y0),
            (x1, y0 + radius - k),
            x1,
            y0 + radius,
        )
        .line_to(x1, y1 - radius)
        .curve_to(
            (x1, y1 - radius + k),
            (x1 - radius + k, y1),
            x1 - radius,
            y1,
        )
        .line_to(x0 + radius, y1)
        .curve_to(
            (x0 + radius - k, y1),
            (x0, y1 - radius + k),
            x0,
            y1 - radius,
        )
        .line_to(x0, y0 + radius)
        .curve_to(
            (x0, y0 + radius - k),
            (x0 + radius - k, y0),
            x0 + radius,
            y0,
        )
        .close()
}

#[cfg(test)]
#[path = "focus_tests.rs"]
mod tests;
