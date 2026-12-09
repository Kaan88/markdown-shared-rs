//! A menu bar inside the window: a row of titles (File, Options, Help), each of which drops a
//! menu below itself, as a classic Windows application has under its title row.
//!
//! It is called a strip here because [`menu_bar`](crate::menu_bar) is already the name of the
//! Mac's system menu bar, which is another thing: that one belongs to the system and is filled
//! in once; this one is drawn by the application in its own window, on every system.
//!
//! A [`MenuStrip`] holds the titles with the items of their menus ([`TopMenu`]) and what is lit
//! and open. The open menu is a [`submenu::Cascade`](crate::submenu::Cascade) that the strip
//! makes when a title opens and drops when it closes, anchored to the title, so its rows, its
//! ticks and shortcut texts, its submenus with their hover delay and aim test, and its access
//! keys are the cascade's own and are drawn by [`menu`](crate::menu). The strip adds what a
//! cascade leaves to "an application with a menu bar": the row of titles, the keys that move
//! between titles, the Alt key, and the open menu that follows the pointer along the row.
//!
//! # Who owns what
//!
//! The application owns the events, the time, the focus and the commands. It lays the strip out
//! in its rectangle before drawing ([`MenuStrip::layout`]), passes in the pointer
//! ([`MenuStrip::route_pointer`], [`MenuStrip::pointer_left`]), a left press
//! ([`MenuStrip::press`]), the wheel ([`MenuStrip::route_wheel`]), every key press
//! ([`MenuStrip::key`]) and every change of the modifiers ([`MenuStrip::modifiers`]), and acts
//! on the [`Outcome`] that comes back: [`Outcome::Chosen`] carries the id of the item, which
//! the application runs as it runs the same command from a shortcut. Nothing here calls back,
//! reads a clock or remembers which widget had the keyboard.
//!
//! The strip "has the keyboard" while [`MenuStrip::is_active`] is true (a title is lit or a
//! menu is open). The application gives it every key then and shows no caret elsewhere; when an
//! outcome says the strip was left ([`Outcome::Left`], [`Outcome::Outside`], or
//! [`Outcome::Chosen`] with nothing kept open) the keys go back to whatever had them. When the
//! window loses the keyboard the application calls [`MenuStrip::close`].
//!
//! While a menu is open the strip is a popup in the sense of [`popup`](crate::popup): give it
//! pointer events first, light nothing underneath, and keep the press that dismisses it
//! ([`Outcome::Outside`]) from what is under it, as Windows does.
//!
//! The submenu delay is the cascade's: ask [`MenuStrip::deadline`] when a change is due, wake
//! then and call [`MenuStrip::tick`].
//!
//! # The keys
//!
//! - **Alt**, pressed and let go with no other key between, lights the first title and shows
//!   the access keys underlined. Alt again, or Escape, leaves. While Alt is held the underlines
//!   already show. Alt with a menu open closes everything.
//! - **F10** lights the first title at once, and leaves again.
//! - **Alt+letter** opens the menu whose title marks that letter (`&File`), its first row lit.
//!   With a title lit the letter alone does the same. Control (or AltGr) with a letter never
//!   opens or chooses anything ([`MenuStrip::key`] says how each modifier counts), and
//!   [`MenuStrip::set_alt_keys`] turns the Alt key's part off.
//! - **Left and Right** move between titles, round the ends. With a menu open they open the
//!   neighbour's menu, except that Right on a row with a submenu opens the submenu and Left in
//!   a submenu closes it.
//! - **Down, Up, Enter and Space** on a lit title open its menu (Up with the last row lit).
//!   In a menu Up, Down, Home and End move, Enter and Space choose, and a letter is an access
//!   key of the menu ([`Menu::access_keys`](crate::menu::Menu::access_keys)).
//! - **Escape** closes one level: a submenu, then the menu (its title stays lit), then leaves.
//!
//! # The pointer
//!
//! A press on a title opens its menu; a press on the open title closes it. Once a menu is
//! open, moving onto another title opens that one with no click. A press outside the titles
//! and the menus closes everything.
//!
//! # The look
//!
//! [`draw_bar`] draws the titles: the hovered, the lit and the open title on a rounded fill of
//! the palette's `hover`, the text in `text`. It draws no background; the bar stands on
//! whatever the application drew under it. [`StripLook`] holds the sizes. [`draw_menus`] draws
//! the open menu and its submenus in the [`menu::Look`](crate::menu::Look) given to
//! [`MenuStrip::with_menu_look`], over everything else.
//!
//! Deliberately not here: the Mac's system bar (`menu_bar`); the commands and their shortcuts
//! (the application's table, [`commands`](crate::commands); the shortcut text of an item is
//! only shown); titles that wrap onto a second row or go into an overflow menu when the window
//! is narrow (they are cut off at the bar's right edge); a disabled or hidden title; choosing
//! by pressing on a title, dragging down and letting go on an item (a press opens, a second
//! press chooses); the entrance animation of the menu (the application may draw
//! [`MenuStrip::cascade_mut`] with [`Cascade::draw_animated`] itself); the accessibility nodes
//! of the titles (an open menu's are `a11y::cascade` over [`MenuStrip::cascade`]); and the
//! state of the ticks, which the application sets on the items it gives
//! ([`MenuStrip::set_menu`]).

use std::time::Instant;

use crate::gfx::{Face, Painter, Rect};
use crate::keys::{KeyName, MAC, Mods};
use crate::menu::{self, access_key_of, parse_access, same_letter};
use crate::popup::PointerOutcome;
use crate::submenu::{self, Cascade, MarkedNode, Node};
use crate::theme::Palette;

/// The height the bar is drawn for: the rectangle an application usually gives
/// [`MenuStrip::layout`] is this high. A lower one squeezes the titles' fills to its height.
pub const HEIGHT: f32 = 40.0;

/// The sizes of the bar's titles, in logical px. The colours are the palette's.
///
/// The struct is `non_exhaustive`, so a field added later breaks no application: start from
/// [`StripLook::DEFAULT`] and change fields. A size that is not finite, is negative or is out
/// of all reason is taken as the default's ([`StripLook::sane`]), so a look read from a
/// settings line cannot break the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct StripLook {
    /// The room between the bar's left edge and the first title's fill.
    pub inset: f32,
    /// The room between one title's fill and the next.
    pub gap: f32,
    /// The room between a fill's side and its text, at each side.
    pub pad: f32,
    /// The height of a title's fill, centred in the bar.
    pub fill: f32,
    /// The radius of the fill's corners; 0 is square.
    pub radius: f32,
    /// The size of the titles' text.
    pub text: f32,
}

impl StripLook {
    /// 16 px before the first title, 4 px between titles, 12 px at each side of a title's
    /// text, a fill 28 px high with 4 px corners, text of 14 px.
    pub const DEFAULT: StripLook = StripLook {
        inset: 16.0,
        gap: 4.0,
        pad: 12.0,
        fill: 28.0,
        radius: 4.0,
        text: 14.0,
    };

    /// This look with every size that is out of reason taken from [`StripLook::DEFAULT`]: one
    /// that is not finite or is negative, a size over 256, a fill under 1 px, a text under 6 px
    /// or over 48.
    pub fn sane(self) -> StripLook {
        let d = StripLook::DEFAULT;
        let ok = |v: f32, lo: f32, hi: f32, d: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                v
            } else {
                d
            }
        };
        StripLook {
            inset: ok(self.inset, 0.0, 256.0, d.inset),
            gap: ok(self.gap, 0.0, 256.0, d.gap),
            pad: ok(self.pad, 0.0, 256.0, d.pad),
            fill: ok(self.fill, 1.0, 256.0, d.fill),
            radius: ok(self.radius, 0.0, 256.0, d.radius),
            text: ok(self.text, 6.0, 48.0, d.text),
        }
    }
}

impl Default for StripLook {
    /// [`StripLook::DEFAULT`].
    fn default() -> StripLook {
        StripLook::DEFAULT
    }
}

/// One title of the bar and the items of the menu it drops.
///
/// The title is read for an access key as a menu's labels are
/// ([`menu::parse_access`]): `&File` marks `F`, `&&` is a literal `&`. The items are the nodes
/// of a [`Cascade`], so an item may open a submenu, carry a tick, a radio dot, a shortcut text
/// or a separator, or be disabled; their labels are read for access keys too.
#[derive(Clone, Debug)]
pub struct TopMenu<T> {
    title: String,
    nodes: Vec<MarkedNode<T>>,
}

impl<T> TopMenu<T> {
    /// The menu `title` with the plain `nodes` ([`Node`], or an
    /// [`Item`](crate::menu::Item) through `.into()`).
    pub fn new(title: impl Into<String>, nodes: Vec<Node<T>>) -> TopMenu<T> {
        TopMenu::new_marked(title, nodes.into_iter().map(MarkedNode::from).collect())
    }

    /// The menu `title` with `nodes` that may hold radio items and the other rich rows of
    /// [`Cascade::new_marked`].
    pub fn new_marked(title: impl Into<String>, nodes: Vec<MarkedNode<T>>) -> TopMenu<T> {
        TopMenu {
            title: title.into(),
            nodes,
        }
    }

    /// The title as it was given, its `&` marks included.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whether the menu has no items. Such a title can be lit but opens nothing.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// What a press, a key or a change of the modifiers did to a [`MenuStrip`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    /// Not the strip's: it is idle and the key or the press meant nothing to it. The
    /// application handles the event as it would with no menu bar.
    Ignored,
    /// Taken, and nothing changed that is drawn. The application does nothing more with the
    /// event (a letter that is no access key while the bar has the keyboard, a press on a
    /// disabled row).
    Nothing,
    /// Taken; draw again. The strip may have become active ([`MenuStrip::is_active`]).
    Changed,
    /// An item was chosen, by a press, Enter, Space or its access key. The application acts on
    /// the id. The strip has closed its menu and is idle, unless the item is a multi-check row
    /// that keeps its menu open ([`Cascade::keeps_open`]); [`MenuStrip::is_active`] tells.
    Chosen(T),
    /// A key left the bar (Escape, Alt, F10), or a press on the open title closed its menu:
    /// the strip is idle. Draw again and give the keyboard back to what had it.
    Left,
    /// A press outside the titles and the menus closed everything: the strip is idle. Draw
    /// again, give the keyboard back, and keep the press from what is under it, as Windows
    /// does (or pass it on; the application decides, see [`popup`](crate::popup)).
    Outside,
}

/// What the strip is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Nothing is lit by the keyboard and nothing is open.
    Idle,
    /// The title has the keyboard and its menu is closed.
    Lit(usize),
    /// The title's menu is open (the cascade exists).
    Open(usize),
}

/// A menu bar inside the window: the titles, what is lit and the open menu. See the
/// [module](self) for who owns what, the keys and the pointer.
pub struct MenuStrip<T> {
    menus: Vec<TopMenu<T>>,
    state: State,
    /// The open menu; `Some` exactly while the state is `Open`.
    cascade: Option<Cascade<T>>,
    /// The title under the pointer.
    hover: Option<usize>,
    /// The bar's rectangle and the titles' fills, as last laid out.
    bar: Rect,
    rects: Vec<Rect>,
    look: StripLook,
    menu_look: menu::Look,
    /// The underlines show: Alt is held, or the keyboard is in the bar.
    cues: bool,
    /// The underlines always show ([`MenuStrip::set_access_always`]).
    cues_always: bool,
    high_contrast: bool,
    /// Alt is down, as [`MenuStrip::modifiers`] last heard.
    alt_down: bool,
    /// Alt went down alone and nothing has happened since: letting it go acts.
    armed: bool,
    /// The Alt key reaches the bar ([`MenuStrip::set_alt_keys`]); on by default.
    alt_keys: bool,
}

impl<T: Clone> MenuStrip<T> {
    /// A bar of `menus`, in order from the left. Nothing is lit and nothing is open. A bar of
    /// no menus draws nothing and takes nothing.
    pub fn new(menus: Vec<TopMenu<T>>) -> MenuStrip<T> {
        let n = menus.len();
        MenuStrip {
            menus,
            state: State::Idle,
            cascade: None,
            hover: None,
            bar: Rect::default(),
            rects: vec![Rect::default(); n],
            look: StripLook::DEFAULT,
            menu_look: menu::Look::ROUNDED,
            cues: false,
            cues_always: false,
            high_contrast: false,
            alt_down: false,
            armed: false,
            alt_keys: true,
        }
    }

    /// Draws the titles to `look` ([`StripLook::DEFAULT`] otherwise), made sane. Lay the strip
    /// out again afterwards.
    pub fn with_look(mut self, look: StripLook) -> Self {
        self.look = look.sane();
        self
    }

    /// Draws the menus in `look` ([`menu::Look::ROUNDED`] otherwise), as
    /// [`Cascade::with_look`] takes it. A menu that is open closes.
    pub fn with_menu_look(mut self, look: menu::Look) -> Self {
        self.menu_look = look.sane();
        self.close();
        self
    }

    /// Whether the access keys are underlined all the time, as Windows does with "Underline
    /// access keys" switched on, instead of only while Alt is held or the keyboard is in the
    /// bar. Off by default. Never on a Mac, which has no access keys.
    pub fn set_access_always(&mut self, on: bool) {
        self.cues_always = on;
        self.sync_cues();
    }

    /// Draws the lit title, and the lit row of every menu, as Windows does under high
    /// contrast: filled with the palette's `accent`, the text in `on_accent`
    /// ([`Menu::set_high_contrast`](crate::menu::Menu::set_high_contrast)). Off by default.
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
        if let Some(c) = &mut self.cascade {
            c.set_high_contrast(on);
        }
    }

    /// Whether the Alt key reaches the bar: Alt pressed and let go lights the first title
    /// ([`modifiers`](Self::modifiers)) and Alt+letter opens a title's menu
    /// ([`key`](Self::key)). On by default. Off, [`modifiers`](Self::modifiers) takes nothing
    /// and is [`Outcome::Ignored`], and [`key`](Self::key) reads a letter typed with Alt held
    /// as if Alt were not held: idle it is [`Outcome::Ignored`], and with the keyboard in the
    /// bar it is the plain letter. F10, the pointer and every other key work as before. For an
    /// application whose Alt (Option on a Mac) types letters, or that keeps Alt for itself.
    /// Turning it off forgets a half-made Alt press and the underlines Alt brought.
    pub fn set_alt_keys(&mut self, on: bool) {
        self.alt_keys = on;
        if !on {
            self.alt_down = false;
            self.armed = false;
            if self.state == State::Idle {
                self.cues = false;
            }
            self.sync_cues();
        }
    }

    /// The sizes the titles are drawn to.
    pub fn look(&self) -> StripLook {
        self.look
    }

    /// How many titles the bar has.
    pub fn len(&self) -> usize {
        self.menus.len()
    }

    /// Whether the bar has no titles.
    pub fn is_empty(&self) -> bool {
        self.menus.is_empty()
    }

    /// The menu at `index`, `None` past the last.
    pub fn menu(&self, index: usize) -> Option<&TopMenu<T>> {
        self.menus.get(index)
    }

    /// Replaces the title and the items of the menu at `index`: how an application changes a
    /// tick, a label or what is enabled. Returns false, and changes nothing, past the last
    /// menu. If that menu is open it is made again from the new items, at its root: its
    /// submenus close and no row is lit. The title's place changes at the next
    /// [`layout`](Self::layout).
    pub fn set_menu(&mut self, index: usize, menu: TopMenu<T>) -> bool {
        let Some(slot) = self.menus.get_mut(index) else {
            return false;
        };
        *slot = menu;
        if self.state == State::Open(index) {
            if self.menus[index].is_empty() {
                self.cascade = None;
                self.state = State::Lit(index);
            } else {
                self.cascade = Some(self.make_cascade(index));
            }
        }
        true
    }

    /// Lays the titles out in `bar`, the rectangle of the whole row: the first title's fill
    /// starts [`StripLook::inset`] from the left, each is as wide as its text and its padding
    /// (made a whole number of px), and all are centred on the bar's height. With a bar whose
    /// left edge, inset and gap are whole px every title starts on a pixel and the menu under
    /// it starts exactly at its title's left; with fractional ones the titles start between
    /// pixels, while a menu is placed on whole px, so the two may differ by under a pixel. The strip keeps the rectangles for the pointer
    /// and the draws, as a menu keeps its placement, so call this before drawing and whenever
    /// the bar's rectangle, the scale or a title changed; it costs one text measurement a
    /// title. A rectangle that is not finite lays nothing out: no title can be hit or drawn.
    pub fn layout(&mut self, p: &mut Painter, bar: Rect) {
        let finite = [bar.x, bar.y, bar.w, bar.h].iter().all(|v| v.is_finite());
        if !finite || bar.w <= 0.0 || bar.h <= 0.0 {
            self.bar = Rect::default();
            self.rects = vec![Rect::default(); self.menus.len()];
            return;
        }
        self.bar = bar;
        let look = self.look;
        let h = look.fill.min(bar.h);
        let y = bar.y + (bar.h - h) / 2.0;
        let mut x = bar.x + look.inset;
        self.rects.clear();
        for menu in &self.menus {
            let text = parse_access(&menu.title).text;
            let w = (p.measure(Face::Ui, look.text, &text) + 2.0 * look.pad).ceil();
            self.rects.push(Rect::new(x, y, w, h));
            x += w + look.gap;
        }
        if let (State::Open(i), Some(c)) = (self.state, &mut self.cascade) {
            // The bar moved under an open menu: the menu follows its title.
            c.set_anchor(anchor_of(bar, self.rects[i]));
        }
    }

    /// The bar's rectangle, as last laid out; of no size before that.
    pub fn bar(&self) -> Rect {
        self.bar
    }

    /// The fill of the title at `index`, as last laid out: of no size before the first
    /// [`layout`](Self::layout) and past the last title.
    pub fn title_rect(&self, index: usize) -> Rect {
        self.rects.get(index).copied().unwrap_or_default()
    }

    /// The title at `x`, `y`, as last laid out: the one whose fill's width holds `x`, over the
    /// whole height of the bar (a pointer at the very top of the row still has the title), and
    /// inside the bar's width. `None` between two titles, off the bar, and for a point that is
    /// not a number.
    pub fn title_at(&self, x: f32, y: f32) -> Option<usize> {
        if !x.is_finite() || !y.is_finite() || !self.bar.contains(x, y) {
            return None;
        }
        self.rects
            .iter()
            .position(|r| r.w > 0.0 && x >= r.x && x < r.right())
    }

    /// The title under the pointer, as the last pointer event left it.
    pub fn hover(&self) -> Option<usize> {
        self.hover
    }

    /// The title that has the keyboard: the lit one, or the one whose menu is open.
    pub fn lit(&self) -> Option<usize> {
        match self.state {
            State::Idle => None,
            State::Lit(i) | State::Open(i) => Some(i),
        }
    }

    /// The title whose menu is open.
    pub fn open(&self) -> Option<usize> {
        match self.state {
            State::Open(i) => Some(i),
            _ => None,
        }
    }

    /// Whether the strip has the keyboard: a title is lit or a menu is open. The application
    /// gives it every key while this is true.
    pub fn is_active(&self) -> bool {
        self.state != State::Idle
    }

    /// Whether the access keys are drawn underlined now: Alt is held, the keyboard is in the
    /// bar, or [`set_access_always`](Self::set_access_always) is on. Never on a Mac.
    pub fn access_visible(&self) -> bool {
        (self.cues || self.cues_always) && !MAC
    }

    /// The open menu, for its rectangles and its rows (and for the accessibility tree).
    pub fn cascade(&self) -> Option<&Cascade<T>> {
        self.cascade.as_ref()
    }

    /// The open menu, to change a row while it is open ([`Cascade::menu_mut`]) or to draw it
    /// with an animation of the application's own in place of [`draw_menus`].
    pub fn cascade_mut(&mut self) -> Option<&mut Cascade<T>> {
        self.cascade.as_mut()
    }

    /// When a submenu the pointer asked for is due ([`Cascade::deadline`]): the application
    /// wakes then and calls [`tick`](Self::tick). `None` when nothing waits.
    pub fn deadline(&self) -> Option<Instant> {
        self.cascade.as_ref().and_then(Cascade::deadline)
    }

    /// Makes the change the pointer asked for if it is due at `now` ([`Cascade::tick`]).
    /// Returns true if what is drawn changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        self.cascade.as_mut().is_some_and(|c| c.tick(now))
    }

    /// Whether `x`, `y` is the strip's: on the bar, or in an open menu (as last placed).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        self.bar.contains(x, y) || self.cascade.as_ref().is_some_and(|c| c.contains(x, y))
    }

    /// Opens the menu at `index` as the keyboard does: its first row lit, the access keys
    /// underlined. For a command of the application's own (a toolbar button, a shortcut that
    /// is not Alt+letter). Returns false, and changes nothing, past the last menu; a menu with
    /// no items is lit and not opened. Lay the strip out first: the menu hangs from the title's
    /// rectangle.
    pub fn open_menu(&mut self, index: usize) -> bool {
        if index >= self.menus.len() {
            return false;
        }
        self.cues = true;
        self.open_index(index, Some(true));
        true
    }

    /// Closes the menu, puts the lit title out and forgets a half-made Alt press: the strip is
    /// idle. The application calls it when the window loses the keyboard (the system swallows
    /// the key that would have ended an Alt+Tab) and when it must take the keys away. Returns
    /// true if what is drawn changed. The title under the pointer stays lit as hovered.
    pub fn close(&mut self) -> bool {
        let before = (self.state, self.access_visible());
        self.state = State::Idle;
        self.cascade = None;
        self.cues = false;
        self.armed = false;
        self.alt_down = false;
        before != (self.state, self.access_visible())
    }

    /// The pointer moved to `x`, `y` at `now`. Lights the title under it; with a menu open,
    /// opens the menu of another title the pointer came onto, with no row lit, and otherwise
    /// passes the move to the open menu ([`Cascade::pointer`]: the row lit at once, its
    /// submenu after the delay).
    ///
    /// The answer says whether what is drawn changed and whether the point is the strip's (on
    /// the bar or in an open menu), as every popup answers ([`popup`](crate::popup)). While a
    /// menu is open ([`open`](Self::open)) an application lights nothing underneath wherever
    /// the pointer is, as Windows does. A point that is not a number changes nothing and is
    /// over nothing.
    pub fn route_pointer(&mut self, x: f32, y: f32, now: Instant) -> PointerOutcome {
        if !x.is_finite() || !y.is_finite() {
            return PointerOutcome::default();
        }
        let hit = self.title_at(x, y);
        let mut changed = hit != self.hover;
        self.hover = hit;
        match (self.state, hit) {
            (State::Open(i), Some(j)) if j != i => {
                self.open_index(j, None);
                changed = true;
            }
            _ => {
                if let Some(c) = &mut self.cascade {
                    changed |= c.route_pointer(x, y, now).changed;
                }
            }
        }
        PointerOutcome::new(self.contains(x, y), changed)
    }

    /// The pointer left the window: no title is hovered. An open menu stays as it is. Returns
    /// true if what is drawn changed.
    ///
    /// A submenu the pointer asked to open or close, and that still waits for its delay, is
    /// dropped ([`Cascade::cancel_wait`]): a pointer that is gone rests on no row. The open
    /// menus stay open, the rows that opened them lit, and [`deadline`](Self::deadline) is
    /// `None` afterwards.
    pub fn pointer_left(&mut self) -> bool {
        let hover = self.hover.take().is_some();
        let dropped = self.cascade.as_mut().is_some_and(Cascade::cancel_wait);
        hover || dropped
    }

    /// The left button went down at `x`, `y`.
    ///
    /// On a title: opens its menu ([`Outcome::Changed`]), or closes it when it is the open one
    /// ([`Outcome::Left`]); a title with no items is lit. In an open menu: what
    /// [`Cascade::click`] does, an item chosen being [`Outcome::Chosen`]. Anywhere else while
    /// the strip is active: everything closes, [`Outcome::Outside`]. Anywhere else while it is
    /// idle, and for a point that is not a number: [`Outcome::Ignored`].
    ///
    /// A press also ends a half-made Alt press, so letting Alt go after a click lights nothing.
    pub fn press(&mut self, x: f32, y: f32) -> Outcome<T> {
        if !x.is_finite() || !y.is_finite() {
            return Outcome::Ignored;
        }
        self.armed = false;
        if let Some(j) = self.title_at(x, y) {
            self.hover = Some(j);
            if self.state == State::Open(j) {
                self.leave();
                return Outcome::Left;
            }
            self.open_index(j, None);
            return Outcome::Changed;
        }
        let Some(cascade) = &mut self.cascade else {
            return if self.state == State::Idle {
                Outcome::Ignored
            } else {
                self.leave();
                Outcome::Outside
            };
        };
        match cascade.click(x, y) {
            submenu::Outcome::Chosen(id) => self.chosen(id),
            submenu::Outcome::Outside | submenu::Outcome::Close => {
                self.leave();
                Outcome::Outside
            }
            submenu::Outcome::Changed => Outcome::Changed,
            submenu::Outcome::Nothing | submenu::Outcome::Ignored => Outcome::Nothing,
        }
    }

    /// The wheel turned by `dy` logical px over `x`, `y`: scrolls the open menu under the
    /// point, a menu taller than its area ([`Cascade::wheel`]). The answer is a popup's
    /// ([`route_pointer`](Self::route_pointer)): over the strip, and whether a menu moved.
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        if !x.is_finite() || !y.is_finite() {
            return PointerOutcome::default();
        }
        let changed = self.cascade.as_mut().is_some_and(|c| c.wheel(x, y, dy));
        PointerOutcome::new(self.contains(x, y), changed)
    }

    /// The modifiers held changed to `mods`: how the strip hears of the Alt key. Pass every
    /// change (winit's `ModifiersChanged`, the host's `Event::Modifiers`); the same modifiers
    /// twice change nothing.
    ///
    /// Alt going down alone shows the access keys underlined and, with a menu open, closes
    /// everything ([`Outcome::Left`]). Alt let go, with no key, no press and no other modifier
    /// since it went down, lights the first title ([`Outcome::Changed`]), or leaves the bar
    /// when a title was lit ([`Outcome::Left`]). Alt held with Control or Shift is not the
    /// menu's (AltGr is Control and Alt on Windows; Alt+Shift changes the keyboard layout) and
    /// lights nothing. Anything else is [`Outcome::Ignored`], or [`Outcome::Changed`] when
    /// only the underlines went.
    ///
    /// An application that wants no Alt behaviour (on a Mac, where Option types letters) turns
    /// it off with [`set_alt_keys`](Self::set_alt_keys), which this and [`key`](Self::key)
    /// both honour; F10 and the pointer still work. Only not calling this is not enough:
    /// [`key`](Self::key) still opens a title on Alt+letter then.
    pub fn modifiers(&mut self, mods: Mods) -> Outcome<T> {
        if !self.alt_keys {
            return Outcome::Ignored;
        }
        let others = mods.ctrl || mods.shift || mods.control;
        if mods.alt && others {
            self.alt_down = true;
            self.armed = false;
            return Outcome::Ignored;
        }
        if mods.alt && !self.alt_down {
            self.alt_down = true;
            if self.menus.is_empty() {
                return Outcome::Ignored;
            }
            return match self.state {
                State::Open(_) => {
                    self.leave();
                    Outcome::Left
                }
                State::Lit(_) => {
                    self.armed = true;
                    Outcome::Nothing
                }
                State::Idle => {
                    self.armed = true;
                    let before = self.access_visible();
                    self.cues = true;
                    self.changed_if(before != self.access_visible())
                }
            };
        }
        if !mods.alt && self.alt_down {
            self.alt_down = false;
            let armed = std::mem::take(&mut self.armed);
            return match self.state {
                State::Idle if armed => {
                    self.cues = true;
                    self.state = State::Lit(0);
                    Outcome::Changed
                }
                State::Lit(_) if armed => {
                    self.leave();
                    Outcome::Left
                }
                State::Idle => {
                    let before = self.access_visible();
                    self.cues = false;
                    self.changed_if(before != self.access_visible())
                }
                _ => Outcome::Ignored,
            };
        }
        Outcome::Ignored
    }

    /// A key went down, with `mods` held. Pass every key press, also while the strip is idle:
    /// it takes Alt+letter and F10 then, and a key between Alt going down and up is how it
    /// knows that Alt was a part of a shortcut. Repeats of a held key may be passed too.
    ///
    /// See the [module](self) for what each key does. Idle, a key that is not the strip's is
    /// [`Outcome::Ignored`]; while the strip is active every key is taken (a shortcut does not
    /// reach the application from inside a menu, as on Windows) and one that does nothing is
    /// [`Outcome::Nothing`].
    ///
    /// The modifiers held with a letter count as follows. Control (Command on a Mac, and the
    /// Mac's Control) with a letter never chooses: in an open menu or on a lit title the key is
    /// swallowed ([`Outcome::Nothing`]) before the menu sees it, so neither Ctrl+letter nor
    /// AltGr+letter (Control and Alt on Windows) runs a command or opens a submenu; idle it is
    /// [`Outcome::Ignored`]. Shift with a letter is the letter: an access key matches either
    /// case, as on Windows. Alt with a letter is, in an open menu, an access key of that menu
    /// first, and otherwise opens the title whose access key it is; idle it opens that title,
    /// and with Shift held as well it is not the bar's. With
    /// [`set_alt_keys`](Self::set_alt_keys) off, Alt held is read as not held.
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> Outcome<T> {
        self.armed = false;
        let plain = !mods.ctrl && !mods.control;
        let mods = if self.alt_keys {
            mods
        } else {
            Mods { alt: false, ..mods }
        };
        match self.state {
            State::Idle => match key {
                KeyName::F(10) if mods.none() && !self.menus.is_empty() => {
                    self.cues = true;
                    self.state = State::Lit(0);
                    Outcome::Changed
                }
                KeyName::Char(c) if mods.alt && plain && !mods.shift => match self.title_for(*c) {
                    Some(i) => {
                        self.cues = true;
                        self.open_index(i, Some(true));
                        Outcome::Changed
                    }
                    None => Outcome::Ignored,
                },
                _ => Outcome::Ignored,
            },
            State::Lit(i) => {
                let cues = self.show_cues();
                let n = self.menus.len();
                let out = match key {
                    KeyName::Left => self.light((i + n - 1) % n),
                    KeyName::Right => self.light((i + 1) % n),
                    KeyName::Home => self.light(0),
                    KeyName::End => self.light(n - 1),
                    KeyName::Down | KeyName::Enter | KeyName::Space => self.open_by_key(i, true),
                    KeyName::Up => self.open_by_key(i, false),
                    KeyName::Char(c) if plain => match self.title_for(*c) {
                        Some(j) => {
                            self.open_index(j, Some(true));
                            Outcome::Changed
                        }
                        None => Outcome::Nothing,
                    },
                    KeyName::Escape => {
                        self.leave();
                        Outcome::Left
                    }
                    KeyName::F(10) if mods.none() => {
                        self.leave();
                        Outcome::Left
                    }
                    _ => Outcome::Nothing,
                };
                at_least_changed(out, cues)
            }
            State::Open(i) => {
                let cues = self.show_cues();
                if *key == KeyName::F(10) && mods.none() {
                    self.leave();
                    return Outcome::Left;
                }
                if matches!(key, KeyName::Char(_)) && !plain {
                    // Control or AltGr with a letter: never an access key of the menu.
                    return at_least_changed(Outcome::Nothing, cues);
                }
                let n = self.menus.len();
                let cascade = self.cascade.as_mut().expect("an open menu has a cascade");
                let out = match cascade.key(key) {
                    submenu::Outcome::Chosen(id) => self.chosen(id),
                    submenu::Outcome::Close | submenu::Outcome::Outside => {
                        // Escape in the menu itself: one level up is the lit title.
                        self.cascade = None;
                        self.state = State::Lit(i);
                        Outcome::Changed
                    }
                    submenu::Outcome::Changed => Outcome::Changed,
                    submenu::Outcome::Nothing => Outcome::Nothing,
                    submenu::Outcome::Ignored => match key {
                        KeyName::Left => {
                            self.open_index((i + n - 1) % n, Some(true));
                            Outcome::Changed
                        }
                        KeyName::Right => {
                            self.open_index((i + 1) % n, Some(true));
                            Outcome::Changed
                        }
                        KeyName::Char(c) if mods.alt && plain => match self.title_for(*c) {
                            Some(j) if j != i => {
                                self.open_index(j, Some(true));
                                Outcome::Changed
                            }
                            _ => Outcome::Nothing,
                        },
                        _ => Outcome::Nothing,
                    },
                };
                at_least_changed(out, cues)
            }
        }
    }

    /// `Changed` when `changed`, else `Ignored`: for a change of the underlines alone.
    fn changed_if(&self, changed: bool) -> Outcome<T> {
        if changed {
            Outcome::Changed
        } else {
            Outcome::Ignored
        }
    }

    /// Shows the underlines because the keyboard is in the bar. True if that changed what is
    /// drawn.
    fn show_cues(&mut self) -> bool {
        let before = self.access_visible();
        self.cues = true;
        self.sync_cues();
        before != self.access_visible()
    }

    /// Tells the open menu whether the underlines show.
    fn sync_cues(&mut self) {
        let on = self.access_visible();
        if let Some(c) = &mut self.cascade {
            c.set_access_visible(on);
        }
    }

    /// The first title whose access key is `typed`.
    fn title_for(&self, typed: char) -> Option<usize> {
        self.menus
            .iter()
            .position(|m| access_key_of(&m.title).is_some_and(|k| same_letter(k, typed)))
    }

    /// Moves the keyboard to the title `index`, its menu closed.
    fn light(&mut self, index: usize) -> Outcome<T> {
        if self.state == State::Lit(index) {
            return Outcome::Nothing;
        }
        self.state = State::Lit(index);
        Outcome::Changed
    }

    /// Opens the lit title's menu from the keyboard, the first row lit when `first`, else the
    /// last. A menu with no items stays as it is.
    fn open_by_key(&mut self, index: usize, first: bool) -> Outcome<T> {
        if self.menus[index].is_empty() {
            return Outcome::Nothing;
        }
        self.open_index(index, Some(first));
        Outcome::Changed
    }

    /// Opens the menu at `index` in place of whatever was open. `row` lights a row as the
    /// keyboard does: the first enabled one for `Some(true)`, the last for `Some(false)`, none
    /// for `None` (the pointer opened it). A menu with no items lights its title only.
    fn open_index(&mut self, index: usize, row: Option<bool>) {
        if self.menus[index].is_empty() {
            self.cascade = None;
            self.state = State::Lit(index);
            return;
        }
        let mut cascade = self.make_cascade(index);
        if let (Some(first), Some(menu)) = (row, cascade.menu_mut(0)) {
            menu.step(first);
        }
        self.cascade = Some(cascade);
        self.state = State::Open(index);
    }

    /// The cascade of the menu at `index`, hanging from its title as last laid out.
    fn make_cascade(&self, index: usize) -> Cascade<T> {
        let anchor = anchor_of(self.bar, self.title_rect(index));
        let mut cascade = Cascade::new_marked(self.menus[index].nodes.clone(), anchor)
            .access_keys(true)
            .keys_cancel_wait(true)
            .with_look(self.menu_look)
            .high_contrast(self.high_contrast);
        cascade.set_access_visible(self.access_visible());
        cascade
    }

    /// An item was chosen: the strip goes idle unless the item keeps its menu open.
    fn chosen(&mut self, id: T) -> Outcome<T> {
        if !self.cascade.as_ref().is_some_and(Cascade::keeps_open) {
            self.leave();
        }
        Outcome::Chosen(id)
    }

    /// Goes idle: nothing lit, nothing open, no underlines but those that always show. Alt
    /// stays as it is held, so letting it go afterwards does nothing.
    fn leave(&mut self) {
        self.state = State::Idle;
        self.cascade = None;
        self.cues = false;
        self.armed = false;
    }
}

/// `out`, or `Changed` in place of `Nothing` when the underlines came on with the key.
fn at_least_changed<T>(out: Outcome<T>, cues: bool) -> Outcome<T> {
    match out {
        Outcome::Nothing if cues => Outcome::Changed,
        out => out,
    }
}

/// What a title's menu hangs from: as wide as the title's fill and as high as the bar, so the
/// menu starts at the bar's lower edge with its left side at the fill's.
fn anchor_of(bar: Rect, title: Rect) -> Rect {
    Rect::new(title.x, bar.y, title.w, bar.h)
}

/// Draws the titles of `strip` as last laid out ([`MenuStrip::layout`]), cut off at the bar's
/// edges: a rounded fill of the palette's `hover` behind the hovered title, the lit one and
/// the open one, the text in `text`, and the access key underlined while
/// [`MenuStrip::access_visible`] says so. Under [`MenuStrip::set_high_contrast`] the lit or
/// open title is filled with `accent` and written in `on_accent`. No background is drawn. A
/// strip not laid out draws nothing.
pub fn draw_bar<T: Clone>(p: &mut Painter, pal: &Palette, strip: &MenuStrip<T>) {
    if strip.bar.w <= 0.0 || strip.bar.h <= 0.0 {
        return;
    }
    let look = strip.look;
    let old = p.clip(strip.bar);
    for (i, menu) in strip.menus.iter().enumerate() {
        let r = strip.title_rect(i);
        let lit = strip.lit() == Some(i);
        let strong = lit && strip.high_contrast;
        if lit || strip.hover == Some(i) {
            let fill = if strong { pal.accent } else { pal.hover };
            if look.radius > 0.0 {
                p.rbox(r, look.radius, fill);
            } else {
                p.fill(r, fill);
            }
        }
        let ink = if strong { pal.on_accent } else { pal.text };
        let parsed = parse_access(&menu.title);
        let x = r.x + look.pad;
        p.text(
            Face::Ui,
            look.text,
            x,
            r.cy(),
            &parsed.text,
            ink,
            f32::INFINITY,
        );
        if let Some(key) = parsed.key.filter(|_| strip.access_visible()) {
            p.underline_range(Face::Ui, look.text, x, r.cy(), &parsed.text, key, ink);
        }
    }
    p.restore(old);
}

/// Places the open menu of `strip` and its submenus inside `area` and draws them
/// ([`Cascade::draw_in`]); nothing when no menu is open. Call it after everything the menu
/// must cover. `area` is the part of the window a menu may use, usually the whole window: a
/// menu that would cross its bottom opens above the bar and one that would cross its right
/// edge lines up with its title's right edge instead.
///
/// Nothing is drawn outside `area`, the menus' shadows included: the draw is clipped to it
/// (within whatever clip the painter already had, which comes back afterwards). With the whole
/// window as `area` that cuts nothing; with a smaller one a shadow that would reach past its
/// edge is cut there. An `area` that is not finite or has no size is not clipped to, and the
/// menus are placed as [`Cascade::draw_in`] places them then.
pub fn draw_menus<T: Clone>(p: &mut Painter, pal: &Palette, strip: &mut MenuStrip<T>, area: Rect) {
    let Some(c) = &mut strip.cascade else {
        return;
    };
    let finite = [area.x, area.y, area.w, area.h]
        .iter()
        .all(|v| v.is_finite());
    if finite && area.w > 0.0 && area.h > 0.0 {
        let old = p.clip(area);
        c.draw_in(p, pal, area);
        p.restore(old);
    } else {
        c.draw_in(p, pal, area);
    }
}

#[cfg(test)]
#[path = "menu_strip_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "menu_strip_pointer_tests.rs"]
mod pointer_tests;

#[cfg(test)]
#[path = "menu_strip_draw_tests.rs"]
mod draw_tests;
