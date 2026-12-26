//! Popup menus drawn inside the window: the main menu, Recent and the right-click menus.
//!
//! A menu hangs from a point ([`Menu::new`], [`Menu::above`]) or is anchored to a rectangle
//! and kept on screen at any corner ([`Menu::around`]). Submenus, their hover delay and their
//! keys are [`submenu::Cascade`](crate::submenu::Cascade), which is made of these menus placed
//! [`beside`](Menu::beside) one another. A menu can be drawn joined to the control that opens
//! it, the control a tab of the menu: [`join_under`], [`join_over`] and [`joins`].
//!
//! While a menu is open, give it pointer events first
//! ([`route_pointer`](Menu::route_pointer), [`click`](Menu::click),
//! [`route_wheel`](Menu::route_wheel)); when it says `over`, do not pass the event on; and
//! clear the hover of what is underneath when the menu opens. See [`popup`](crate::popup).

use crate::gfx::{Face, LIGHT_SHADOW, Painter, Rect, Rgb, Shade, soft_bounds};
use crate::scroll;
use crate::theme::Palette;

#[cfg(test)]
#[path = "controls/theme_styles_tests.rs"]
mod theme_styles_tests;
use std::borrow::Cow;
use std::ops::Range;

#[path = "menu_join.rs"]
mod join;
pub use join::{FILLET, join_over, join_under, joins};

#[path = "menu_rows.rs"]
mod rows;
pub use rows::{DETAIL_TEXT, HEADING_H, HEADING_PAD, HEADING_TEXT, LEAD_SIZE, Lead, TWO_LINE_H};
pub(crate) use rows::{DOT_SIZE, draw_dot, draw_lead};

#[path = "menu_groups.rs"]
mod groups;

#[path = "menu_glass.rs"]
mod glass;
pub use glass::{Glass, HINT_CONTRAST, KEPT, TEXT_CONTRAST};

#[path = "menu_kmail.rs"]
mod kmail;
pub use kmail::{ChipTone, FILTER_H, FilterKey};

#[path = "menu_scrollbar.rs"]
pub(crate) mod scrollbar;
pub use scrollbar::BAR_TIMER;

#[path = "menu_bar_hold.rs"]
mod bar_hold;
pub(crate) use bar_hold::MenuBarHold;

#[derive(Clone, Debug)]
pub struct Item<T> {
    pub id: T,
    pub label: String,
    pub hint: String,
    /// An icon from `glyph`, or empty.
    pub icon: &'static str,
    pub enabled: bool,
    pub checked: bool,
    /// The item is a toggle or one of a set of choices: its menu keeps room for a check mark
    /// whether it is on or off, so the rows do not shift between openings.
    pub checkable: bool,
    pub separator_before: bool,
}

impl<T> Item<T> {
    pub fn new(id: T, label: impl Into<String>) -> Item<T> {
        Item {
            id,
            label: label.into(),
            hint: String::new(),
            icon: "",
            enabled: true,
            checked: false,
            checkable: false,
            separator_before: false,
        }
    }
    /// The shortcut shown at the item's right, as the table writes it ("Ctrl+S"); printed the
    /// platform's way ([`crate::keys::label_owned`]: "⌘S" on a Mac).
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = crate::keys::label_owned(hint);
        self
    }
    pub fn icon(mut self, icon: &'static str) -> Self {
        self.icon = icon;
        self
    }
    pub fn sep(mut self) -> Self {
        self.separator_before = true;
        self
    }
    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = on;
        self.checkable = true;
        self
    }

    /// Makes this a radio item for [`Menu::new_marked`] or a
    /// [`crate::submenu::MarkedNode`]. It shows a dot in the check column when `on` is true
    /// and leaves the mark blank otherwise. The application chooses which item is on; picking
    /// a radio item returns its id without changing any marks.
    pub fn radio(self, on: bool) -> MarkedItem<T> {
        MarkedItem {
            item: self.checked(on),
            radio: true,
            rich: rows::Rich::default(),
        }
    }
}

/// A menu item carrying its kind of mark. Use [`Item::radio`] for a radio item or `.into()`
/// for an ordinary item or toggle. Keeping the kind here lets existing [`Item`] literals
/// keep their fields unchanged.
#[derive(Clone, Debug)]
pub struct MarkedItem<T> {
    item: Item<T>,
    radio: bool,
    /// A danger, heading, multi-check or two-line row ([`rows`]); the default is a plain one.
    rich: rows::Rich,
}

impl<T> MarkedItem<T> {
    /// The id of the item the row holds, for a cascade that makes a placeholder row from it.
    pub(crate) fn id(&self) -> &T {
        &self.item.id
    }

    /// Sets the row's check mark, for a cascade that keeps the state of a multi-check row it
    /// built a menu from.
    pub(crate) fn set_checked_mark(&mut self, on: bool) {
        self.item.checked = on;
    }

    /// The row's label.
    pub(crate) fn label(&self) -> &str {
        &self.item.label
    }

    /// The same row (label, mark kind, danger and the rest) with another id, for a caller that
    /// numbers the rows itself.
    pub(crate) fn with_id<U>(self, id: U) -> MarkedItem<U> {
        let i = self.item;
        MarkedItem {
            item: Item {
                id,
                label: i.label,
                hint: i.hint,
                icon: i.icon,
                enabled: i.enabled,
                checked: i.checked,
                checkable: i.checkable,
                separator_before: i.separator_before,
            },
            radio: self.radio,
            rich: self.rich,
        }
    }
}

/// Two marked items are equal when every part of the row is, the id included.
impl<T: PartialEq> PartialEq for MarkedItem<T> {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.item, &other.item);
        a.id == b.id
            && a.label == b.label
            && a.hint == b.hint
            && a.icon == b.icon
            && a.enabled == b.enabled
            && a.checked == b.checked
            && a.checkable == b.checkable
            && a.separator_before == b.separator_before
            && self.radio == other.radio
            && self.rich == other.rich
    }
}

impl<T> From<Item<T>> for MarkedItem<T> {
    fn from(item: Item<T>) -> Self {
        Self {
            item,
            radio: false,
            rich: rows::Rich::default(),
        }
    }
}

/// A label read for access keys: what is drawn, and which character, if any, is the access key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Access {
    /// The label as drawn: every `&&` is one `&`, and the marking `&` is gone.
    pub text: String,
    /// The byte range in `text` of the marked character.
    pub key: Option<Range<usize>>,
}

/// What a matching access key did in a menu that cycles through duplicate matches.
pub(crate) enum AccessMatch<T> {
    Unique(T),
    Highlighted,
}

/// Reads `label` for access keys. `&x` marks `x` (the first mark in the label is the access key;
/// a later `&y` drops its `&` and marks nothing), `&&` is a literal `&`, and a `&` before white
/// space or at the end of the label is a literal `&` as well.
pub fn parse_access(label: &str) -> Access {
    let mut text = String::with_capacity(label.len());
    let mut key = None;
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '&' {
            text.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('&') => {
                chars.next();
                text.push('&');
            }
            Some(next) if !next.is_whitespace() => {
                chars.next();
                if key.is_none() {
                    key = Some(text.len()..text.len() + next.len_utf8());
                }
                text.push(next);
            }
            _ => text.push('&'),
        }
    }
    Access { text, key }
}

/// `text` with every `&` doubled, for a label that comes from data (a file name, a completion)
/// and goes into a menu that reads access keys.
pub fn escape_access(text: &str) -> String {
    text.replace('&', "&&")
}

/// The access key of `label`, if it marks one.
pub fn access_key_of(label: &str) -> Option<char> {
    if !label.contains('&') {
        return None;
    }
    let parsed = parse_access(label);
    parsed.key.and_then(|k| parsed.text[k].chars().next())
}

/// Whether the typed `typed` is the access key `key`: equal, or equal in Unicode lower case.
pub fn same_letter(key: char, typed: char) -> bool {
    key == typed || key.to_lowercase().eq(typed.to_lowercase())
}

const ROW: f32 = 32.0;
const SEP: f32 = 9.0;
/// The padding above the first row and below the last, and at each side of the rows.
pub(crate) const PAD: f32 = 5.0;
/// The widest a menu grows by its rows, unless given another limit ([`Menu::max_width`]).
pub const MAX_WIDTH: f32 = 420.0;
/// The widest limit [`Menu::max_width`] takes.
pub const MAX_WIDTH_LIMIT: f32 = 2000.0;

/// How far from its place a menu starts when it is drawn by
/// [`Menu::draw_in_presence`], in logical px.
pub const MENU_DROP: f32 = 6.0;

/// How a menu comes in ([`Menu::draw_in_entering`]); every one is a fade as well.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Entrance {
    /// [`MENU_DROP`] px down into place (up, for a menu above its anchor).
    Drop,
    /// From its top edge down ([`crate::anim::unfold`]), as a menu hanging from its control;
    /// a menu above its anchor rises instead.
    Unfold,
    /// [`MENU_DROP`] px sideways into place, as a submenu beside its row: from the left, or from
    /// the right for one `leftward` of its parent.
    Side { leftward: bool },
    /// A fade in place, and nothing else: what a closing menu does.
    Fade,
}

/// The room the arrow of a row that opens a submenu takes at the row's right, in place of a
/// hint.
const ARROW: f32 = 28.0;

/// How a menu is drawn: its corners, its shadow, its rows and the gaps between them, in logical
/// px. It changes the frame and the geometry only; the text, the marks, the icons, the arrow and
/// the colours (the [`Palette`]'s `popup`, `popup_line` and `hover`) are the same in every look.
///
/// [`Look::ROUNDED`] is the look every menu has had, and what a menu that is given none draws,
/// pixel for pixel. [`Look::FLAT`] is square, with no shadow, shorter rows and a highlight across
/// the whole row, for an application whose own chrome is flat. One that wants something between
/// starts from either and changes fields (`let mut look = Look::FLAT; look.row = 24.0;`); the
/// struct is `non_exhaustive`, so a field added later breaks no application.
///
/// A size that is not finite, is negative, or is out of all reason (a row under 1 px or over
/// 256, any other size over 64) is taken as the rounded look's own, so a look read from a
/// settings line cannot break a menu. The shadow's strength is held to 0..=2, and one that is
/// not finite is 1.
///
/// Deliberately not here: colours (they are the palette's, or [`crate::tokens`]'), the text's
/// size, and the motion of [`Menu::draw_in_presence`], which every look shares.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Look {
    /// The radius of the menu's corners; 0 is square.
    pub radius: f32,
    /// Whether a soft shadow is drawn round the menu.
    pub shadow: bool,
    /// How dark that shadow is ([`Painter::shadow_with`]): 1 is the shadow menus have always
    /// had, 0.5 half as dark, 0 none; [`sane`](Look::sane) holds it to 0..=2.
    pub shadow_strength: f32,
    /// Whether that shadow is the soft one a web page draws, in place of
    /// [`Painter::shadow_with`]'s: [`Painter::soft_shadow`] with [`Shade::POPUP`] (a wide layer
    /// well below the menu and a tight one just under it) at `shadow_strength`, times
    /// [`LIGHT_SHADOW`] on a light palette; a joined menu's control casts [`Shade::TAB`]
    /// ([`join_under`]). Off in [`Look::ROUNDED`] and [`Look::FLAT`], so a menu draws as it
    /// always has until its application turns it on.
    pub soft_shadow: bool,
    /// The height of a row.
    pub row: f32,
    /// The room above the first row and below the last.
    pub pad: f32,
    /// The room between the menu's side and a row's, and so its highlight's. 1 keeps a full-row
    /// highlight inside the menu's 1 px line.
    pub inset: f32,
    /// The radius of the highlight's corners; 0 is square.
    pub hover_radius: f32,
    /// The room a separator takes before its row; the line is drawn across its middle.
    pub separator: f32,
    /// The gap between a menu and a submenu beside it ([`crate::submenu::GAP`] in the rounded
    /// look).
    pub gap: f32,
    /// The size of a label, in logical px ([`TEXT`], 13.5, in both looks here). The menu is
    /// measured at the same size, so its width follows.
    pub text: f32,
    /// Whether the check mark and the icon share one column ([`ONE_LEAD`] px wide, the label
    /// after it; a checked item shows its mark there, else its icon), as a web page's menus
    /// lay them out, in place of a column each. A menu with neither has a [`NO_LEAD`] px
    /// margin before its labels. Off in both looks here.
    pub one_lead: bool,
    /// The menu's fill shows the window's content under it, blurred and tinted with the fill's
    /// colour ([`Glass`]), in place of the flat fill; `None`, as in both looks here, is the
    /// opaque menu every application has had.
    pub glass: Option<Glass>,
}

/// The size of a menu label in [`Look::ROUNDED`] and [`Look::FLAT`].
pub const TEXT: f32 = 13.5;
/// The shared column of [`Look::one_lead`], from the row's left side to the label.
pub const ONE_LEAD: f32 = 30.0;
/// The margin before a label in a [`Look::one_lead`] menu with no marks and no icons.
pub const NO_LEAD: f32 = 14.0;

impl Look {
    /// The look every menu has had: 8 px corners with a shadow, 32 px rows, 5 px of padding at
    /// every side, a highlight with 5 px corners, 9 px before a separator, submenus 2 px off.
    pub const ROUNDED: Look = Look {
        radius: 8.0,
        shadow: true,
        shadow_strength: 1.0,
        soft_shadow: false,
        row: ROW,
        pad: PAD,
        inset: PAD,
        hover_radius: 5.0,
        separator: SEP,
        gap: crate::submenu::GAP,
        text: TEXT,
        one_lead: false,
        glass: None,
    };

    /// Square and flat: no corners and no shadow, 26 px rows with 4 px above and below, a
    /// square highlight across the whole row inside the menu's line, 9 px before a separator,
    /// and submenus against their menu with no gap.
    pub const FLAT: Look = Look {
        radius: 0.0,
        shadow: false,
        shadow_strength: 1.0,
        soft_shadow: false,
        row: 26.0,
        pad: 4.0,
        inset: 1.0,
        hover_radius: 0.0,
        separator: SEP,
        gap: 0.0,
        text: TEXT,
        one_lead: false,
        glass: None,
    };

    /// This look with every size that is out of reason taken from [`Look::ROUNDED`], and the
    /// shadow's strength held to 0..=2 (1 when it is not finite).
    pub fn sane(self) -> Look {
        let d = Look::ROUNDED;
        let ok = |v: f32, lo: f32, hi: f32, d: f32| {
            if v.is_finite() && (lo..=hi).contains(&v) {
                v
            } else {
                d
            }
        };
        Look {
            radius: ok(self.radius, 0.0, 64.0, d.radius),
            shadow: self.shadow,
            shadow_strength: if self.shadow_strength.is_finite() {
                self.shadow_strength.clamp(0.0, 2.0)
            } else {
                d.shadow_strength
            },
            soft_shadow: self.soft_shadow,
            row: ok(self.row, 1.0, 256.0, d.row),
            pad: ok(self.pad, 0.0, 64.0, d.pad),
            inset: ok(self.inset, 0.0, 64.0, d.inset),
            hover_radius: ok(self.hover_radius, 0.0, 64.0, d.hover_radius),
            separator: ok(self.separator, 0.0, 64.0, d.separator),
            gap: ok(self.gap, 0.0, 64.0, d.gap),
            text: ok(self.text, 6.0, 48.0, d.text),
            one_lead: self.one_lead,
            glass: self.glass.map(Glass::sane),
        }
    }
}

impl Look {
    /// The strength of the soft shadow on `pal`: [`shadow_strength`](Look::shadow_strength),
    /// times [`LIGHT_SHADOW`] on a light palette.
    pub(crate) fn soft_strength(&self, pal: &Palette) -> f32 {
        self.shadow_strength * if pal.dark { 1.0 } else { LIGHT_SHADOW }
    }
}

impl Default for Look {
    /// [`Look::ROUNDED`].
    fn default() -> Look {
        Look::ROUNDED
    }
}

/// How a menu placed by [`Menu::around`] or [`Menu::beside`] stands to its rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Around {
    /// Below the rectangle, flipped above or to the left when it does not fit.
    Below(Rect),
    /// Beside the rectangle (an item as wide as its menu), on the left first when `true`.
    Beside(Rect, bool),
    /// Below the rectangle, flipped above or to the left when it does not fit, and not over it:
    /// where it fits on neither side it is cut to the room on the roomier side and scrolls (a
    /// drop-down's list, which must not hide its field), unless not even one row would show on
    /// either side, where it is placed as [`Around::Below`] places it.
    Clear(Rect),
    /// Below the rectangle as [`submenu::around_by`](crate::submenu::around_by) places it, for
    /// a cascade's root given a [`RootAlign`](crate::submenu::RootAlign) or a
    /// [`RootFit`](crate::submenu::RootFit).
    By(Rect, crate::submenu::RootAlign, crate::submenu::RootFit),
}

/// Draws the card of a popup in `look`: its shadow, if the look has one, then the fill and the
/// line, as a menu draws them. Lifted out of [`Menu::draw_in`] so that another popup (the
/// title-row search) draws the same frame; the menu calls it and draws as it did.
pub(crate) fn draw_card(p: &mut Painter, pal: &Palette, rect: Rect, look: &Look) {
    if look.shadow {
        if look.soft_shadow {
            let k = look.soft_strength(pal);
            p.soft_shadow(rect, look.radius, &Shade::POPUP, k);
        } else {
            p.shadow_with(rect, look.radius, pal.dark, look.shadow_strength);
        }
    }
    p.frame(rect, look.radius, pal.popup, pal.popup_line);
}

#[derive(Clone)]
pub struct Menu<T> {
    pub items: Vec<Item<T>>,
    /// Radio marks keyed by row, like `branches`; an absent entry is an ordinary row.
    radio_rows: Vec<bool>,
    /// Danger, heading, multi-check and two-line rows ([`rows`]), keyed by row; empty in a
    /// menu of plain rows.
    rich: Vec<rows::Rich>,
    /// Block boundaries keyed by the ordinal of their first option. A missing name
    /// still marks the end of the previous heading's sticky region.
    option_groups: Vec<(usize, Option<String>)>,
    /// Where the menu hangs from: its top-left corner, or its top-right when `align_right`.
    anchor: (f32, f32),
    align_right: bool,
    /// The anchor is the menu's bottom edge, not its top.
    above: bool,
    pub hover: Option<usize>,
    /// The row highlighted by the pointer, as distinct from the keyboard highlight.
    pointer_hover: Option<usize>,
    rect: Rect,
    rows: Vec<Rect>,
    theme_input: ThemeInput,
    /// How far the rows are scrolled up, in logical px; zero unless the menu is taller than the
    /// room it was placed in.
    scroll: f32,
    /// The height all the rows need, padding included.
    content: f32,
    /// The mouse on the scrollbar ([`bar_press`](Self::bar_press)); idle unless the application
    /// gives the menu those events.
    bar: scroll::BarPointer,
    /// Whether [`route_pointer`](Self::route_pointer) asks the scrollbar first even before a
    /// press on it: the list of a widget that gives the bar its presses. Off in a menu the
    /// application made.
    bar_mouse: bool,
    /// The scroll that `rows` have their places for.
    laid_at: f32,
    /// What the scrollbar did since the keyboard last lit a row, which decides what Enter and
    /// the arrow keys do with no row lit (`menu_scrollbar.rs`).
    bar_use: scrollbar::BarUse,
    /// A row the keyboard moved to, brought into view by the next `place`.
    reveal: Option<usize>,
    /// Labels are read for access keys ([`parse_access`]).
    pub(crate) access: bool,
    /// The configured text area's root can show both a shortcut hint and a submenu arrow.
    pub(crate) submenu_hints: bool,
    /// Whether the marked letters are drawn underlined.
    access_visible: bool,
    /// Placed by a rectangle ([`around`](Self::around), [`beside`](Self::beside)) rather than
    /// from `anchor`.
    pub(crate) around: Option<Around>,
    /// The last placement by a rectangle put the menu to the left of it, or above it.
    went_left: bool,
    went_up: bool,
    /// Which rows open a submenu and draw an arrow; empty in a menu without submenus.
    branches: Vec<bool>,
    /// How the menu is drawn, made sane when it was given.
    look: Look,
    /// The least width the menu is placed at ([`min_width`](Self::min_width)); zero for none.
    pub(crate) min_w: f32,
    /// The widest the rows may make the menu ([`max_width`](Self::max_width)).
    max_w: f32,
    /// The highlighted row is drawn in the palette's accent with `on_accent`
    /// ([`set_high_contrast`](Self::set_high_contrast)).
    high_contrast: bool,
    /// Each row's hover fill, while [`draw_in_animated`](Self::draw_in_animated) draws.
    fade: Option<Vec<f32>>,
    /// The room between rows ([`row_gap`](Self::row_gap)); 0 for none.
    row_gap: f32,
    /// The columns of a one-line row ([`columns`](Self::columns)): check, lead, label.
    cols: Option<(f32, f32, f32)>,
    /// The filter field in the header ([`with_filter`](Self::with_filter)).
    filter: Option<Box<kmail::Filter>>,
    pub(crate) picker: Option<Box<crate::submenu::picker::Level<T>>>,
    /// The blurred copy of what is under a frosted menu ([`Look::glass`]), kept between draws.
    glass: glass::Held,
}

/// The extra transform used by the last theme-motion draw, in input coordinates.
#[derive(Clone, Copy, Debug)]
enum ThemeInput {
    Rest,
    Hidden,
    Moved { scale: f32, dx: f32, dy: f32 },
}

/// The width of the check-mark column in a menu that also has icons.
const MARK: f32 = 20.0;
/// The shared icon box for the check and radio marks, in logical px.
const MARK_SIZE: f32 = 14.0;

fn draw_mark(p: &mut Painter, radio: bool, x: f32, y: f32, ink: Rgb) {
    if radio {
        let radius = MARK_SIZE / 4.0;
        p.rbox(
            Rect::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius),
            radius,
            ink,
        );
    } else {
        p.icon(crate::glyph::CHECK, MARK_SIZE, x, y, ink);
    }
}

impl<T: Clone> Menu<T> {
    /// Whether the menu has a check-mark column and an icon column.
    fn mark_columns(&self) -> (bool, bool) {
        (
            self.items
                .iter()
                .enumerate()
                .any(|(i, item)| item.checkable || self.is_radio(i)),
            self.items.iter().any(|i| !i.icon.is_empty()) || self.has_inline_leads(),
        )
    }

    pub fn new(items: Vec<Item<T>>, x: f32, y: f32, align_right: bool) -> Menu<T> {
        Menu {
            items,
            radio_rows: Vec::new(),
            rich: Vec::new(),
            option_groups: Vec::new(),
            anchor: (x, y),
            align_right,
            above: false,
            hover: None,
            pointer_hover: None,
            rect: Rect::default(),
            rows: Vec::new(),
            theme_input: ThemeInput::Rest,
            scroll: 0.0,
            content: 0.0,
            bar: scroll::BarPointer::new().timer_name(BAR_TIMER),
            bar_mouse: false,
            laid_at: 0.0,
            bar_use: scrollbar::BarUse::No,
            reveal: None,
            access: false,
            submenu_hints: false,
            access_visible: !crate::keys::MAC,
            around: None,
            went_left: false,
            went_up: false,
            branches: Vec::new(),
            look: Look::ROUNDED,
            min_w: 0.0,
            max_w: MAX_WIDTH,
            high_contrast: false,
            fade: None,
            row_gap: 0.0,
            cols: None,
            filter: None,
            picker: None,
            glass: glass::Held::default(),
        }
    }

    /// Opens at the same point as [`Menu::new`], with a mix of ordinary items, toggles and
    /// radio items. Convert ordinary items and toggles with `.into()` and make radio items
    /// with [`Item::radio`]. The mark kind belongs to the row index: keep the row order, or
    /// make a new menu when reordering the items. Change `items[i].checked` to update selection.
    pub fn new_marked(
        items: impl IntoIterator<Item = MarkedItem<T>>,
        x: f32,
        y: f32,
        align_right: bool,
    ) -> Self {
        let mut radio_rows = Vec::new();
        let mut rich = Vec::new();
        let items = items
            .into_iter()
            .enumerate()
            .map(|(i, marked)| {
                if marked.radio {
                    radio_rows.resize(i + 1, false);
                    radio_rows[i] = true;
                }
                if marked.rich != rows::Rich::default() {
                    rich.resize(i + 1, rows::Rich::default());
                    rich[i] = marked.rich;
                }
                marked.item
            })
            .collect();
        let mut menu = Self::new(items, x, y, align_right);
        menu.radio_rows = radio_rows;
        menu.rich = rich;
        menu
    }

    /// Whether row `index` is a radio item, selected or not. An index past the last row is
    /// never a radio item. Read `items[index].checked` for the selection.
    pub fn is_radio(&self, index: usize) -> bool {
        index < self.items.len() && self.radio_rows.get(index).copied().unwrap_or(false)
    }

    /// The same menu drawn in `look` (default [`Look::ROUNDED`]), its sizes made
    /// [`sane`](Look::sane). It changes where the rows are, so a menu given a look while open
    /// is placed again by the next `place` or draw.
    pub fn with_look(mut self, look: Look) -> Self {
        self.look = look.sane();
        self
    }

    /// Changes the look of a menu that was made already ([`with_look`](Self::with_look)), for an
    /// application whose own code made it. It takes effect at the next `place` or draw.
    pub fn set_look(&mut self, look: Look) {
        self.look = look.sane();
    }

    /// The look the menu is drawn in.
    pub fn look(&self) -> Look {
        self.look
    }

    /// Anchors the menu to `anchor` and keeps it on screen at any corner: a context menu on a
    /// selected word or a cell, a drop-down under a button, or one at a right-click, which is a
    /// rectangle of no size at the pointer. The menu opens below the anchor with its left edge
    /// at the anchor's left; where it would cross the bottom of the area it opens above the
    /// anchor instead, and where it would cross the right it opens to the left, its right edge at
    /// the anchor's right. When it fits on neither side it goes to the side with more room and
    /// is pushed inside the area, over the anchor; one taller than the area scrolls. This takes
    /// the place of the point given to [`new`](Self::new), of its `align_right` and of
    /// [`above`](Self::above). The geometry is [`submenu::around`](crate::submenu::around).
    pub fn around(mut self, anchor: Rect) -> Self {
        self.around = Some(Around::Below(anchor));
        self
    }

    /// Moves a settings menu with its control after the page is laid out again.
    pub(crate) fn follow_control(&mut self, control: Rect, gap: f32) {
        let x = if self.align_right {
            control.right()
        } else {
            control.x
        };
        self.anchor = (x, control.bottom() + gap);
        match &mut self.around {
            Some(Around::Below(rect)) => *rect = control,
            Some(Around::Clear(rect)) => {
                *rect = Rect {
                    y: control.y - gap,
                    h: control.h + 2.0 * gap,
                    ..control
                };
            }
            _ => {}
        }
    }

    /// Places the menu beside `item` as a submenu: `item` is the row that opens it, as wide as
    /// its menu ([`Menu::rect`]'s `x` and `w`, the row's `y` and `h`). The menu goes to the
    /// right of it with its first row level with the item, or to the left first when `leftward`
    /// (the menu it comes from opened to the left, so its submenus carry on that way); it flips
    /// to the other side when it would leave the area, and slides up to stay inside it. The
    /// geometry is [`submenu::beside`](crate::submenu::beside).
    pub fn beside(mut self, item: Rect, leftward: bool) -> Self {
        self.around = Some(Around::Beside(item, leftward));
        self
    }

    /// Makes the menu at least `w` logical px wide, as a drop-down's list is at least as wide as
    /// its field. The widest row still widens it, the menu's own limit (420 px, or
    /// [`max_width`](Self::max_width)) and the area it
    /// is placed in still narrow it, and a width that is not finite or not positive asks for
    /// nothing. A menu not given one is as wide as before.
    pub fn min_width(mut self, w: f32) -> Self {
        self.set_min_width(w);
        self
    }

    /// Lets the menu grow to `w` logical px for its widest row, in place of [`MAX_WIDTH`] (420),
    /// for a menu whose rows need more (a From menu of long addresses). The area it is placed in
    /// still narrows it. It only widens: a width under [`MAX_WIDTH`], or not finite, is taken as
    /// [`MAX_WIDTH`]; one over [`MAX_WIDTH_LIMIT`] is held to it. The menus a cascade, a
    /// drop-down or a combo box make inside themselves keep [`MAX_WIDTH`]. A menu not given one is as wide as before.
    pub fn max_width(mut self, w: f32) -> Self {
        self.set_max_width(w);
        self
    }

    /// [`max_width`](Self::max_width) on a menu already made: the next placement uses it.
    pub fn set_max_width(&mut self, w: f32) {
        self.max_w = if w.is_finite() && w >= 1.0 {
            w.clamp(MAX_WIDTH, MAX_WIDTH_LIMIT)
        } else {
            MAX_WIDTH
        };
    }

    /// The widest the rows may make the menu: [`MAX_WIDTH`] unless
    /// [`max_width`](Self::max_width) said otherwise.
    pub fn max_width_limit(&self) -> f32 {
        self.max_w
    }

    /// [`min_width`](Self::min_width) on a menu already made: the next placement uses it.
    pub(crate) fn set_min_width(&mut self, w: f32) {
        self.min_w = if w.is_finite() { w.max(0.0) } else { 0.0 };
    }

    /// Draws the highlighted row as Windows does under high contrast: filled with the palette's
    /// `accent` and its label, mark, icon and hint in `on_accent`, which for the system's
    /// contrast theme ([`crate::tokens::Tokens::from_system_colors`]) are its Highlight and
    /// HighlightText ([`crate::tokens::selected`]). Off by default: the row is filled with
    /// `hover` and keeps its colours, which under a contrast theme stays close to the popup.
    /// Pass the host's `Cx::high_contrast` or
    /// [`crate::platform::system_high_contrast`].
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
    }

    pub(crate) fn set_around(&mut self, around: Around) {
        self.around = Some(around);
    }

    /// Whether the last placement put the menu to the left of the rectangle it was placed by:
    /// flipped by [`around`](Self::around), or on the left by [`beside`](Self::beside). False
    /// for a menu placed from a point.
    pub fn opened_left(&self) -> bool {
        self.went_left
    }

    /// Whether the menu stands above its anchor: flipped above by the last placement of
    /// [`around`](Self::around), or, for a menu hung from a point, made [`above`](Self::above).
    pub fn opened_above(&self) -> bool {
        if self.around.is_some() {
            self.went_up
        } else {
            self.above
        }
    }

    /// Marks the rows at `rows` (indices into `items`) as rows that open a submenu: each draws a
    /// right-pointing arrow at its right in place of its hint, and the menu keeps room for it.
    /// An index past the last item is ignored. [`submenu::Cascade`](crate::submenu::Cascade)
    /// marks its menus this way; a menu marked by nobody draws as it always did.
    pub fn submenu_rows(mut self, rows: impl IntoIterator<Item = usize>) -> Self {
        for row in rows {
            if row < self.items.len() {
                if self.branches.len() <= row {
                    self.branches.resize(row + 1, false);
                }
                self.branches[row] = true;
            }
        }
        self
    }

    /// Whether row `index` opens a submenu ([`submenu_rows`](Self::submenu_rows)).
    pub fn opens_submenu(&self, index: usize) -> bool {
        self.branches.get(index).copied().unwrap_or(false)
    }

    /// Reads the labels of this menu for access keys: `Open &files…` marks `f`, `&&` is a
    /// literal `&`. Off by default, so a label with a `&` in it (a file name in a Recent menu, say)
    /// is drawn as it is. In a menu that has it on, label text that comes from data goes through
    /// [`escape_access`].
    pub fn access_keys(mut self, on: bool) -> Self {
        self.access = on;
        self
    }

    /// Whether the marked letters are drawn underlined (default: yes, always). An application
    /// that wants the Windows convention sets it to true only while the menu was opened with the
    /// keyboard or Alt is held, and calls this again when that changes.
    /// Never on a Mac, which has no access keys: the marks are still read, so a label's `&` is not
    /// drawn, and typing the letter still picks the item.
    pub fn set_access_visible(&mut self, on: bool) {
        self.access_visible = on && !crate::keys::MAC;
    }

    /// The label as drawn and its marked character: the label itself, borrowed, unless this menu
    /// reads access keys and the label has a `&`.
    pub(crate) fn shown<'a>(&self, label: &'a str) -> (Cow<'a, str>, Option<Range<usize>>) {
        if !self.access || !label.contains('&') {
            return (Cow::Borrowed(label), None);
        }
        let parsed = parse_access(label);
        (Cow::Owned(parsed.text), parsed.key)
    }

    /// For the key `typed` while the menu is open: the first enabled item whose access key it is
    /// (case-insensitively, by Unicode lower case) gets the highlight, and its id is returned for
    /// the application to act on as it does for Enter. `None` when no item has the key or the menu
    /// does not read access keys; the application then handles the key as before.
    /// It turns no mark over: for a multi-check row ([`Item::multi_check`]) call
    /// [`activate`](Self::activate) after it, as for Enter.
    pub fn access_key(&mut self, typed: char) -> Option<T> {
        if !self.access {
            return None;
        }
        let index = self.access_matches(typed).next()?;
        self.reveal_highlight(index);
        Some(self.items[index].id.clone())
    }

    /// Selects a unique match. With several matches, moves to the next one and wraps without
    /// choosing. Hidden or disabled rows never count toward a clash.
    pub(crate) fn cycle_access_key(&mut self, typed: char) -> Option<AccessMatch<T>> {
        if !self.access {
            return None;
        }
        let (index, unique) = {
            let mut matches = self.access_matches(typed);
            let first = matches.next()?;
            let second = matches.next();
            let index = match (second, self.hover) {
                (Some(second), Some(hover)) if hover >= first => std::iter::once(second)
                    .chain(matches)
                    .find(|&i| i > hover)
                    .unwrap_or(first),
                _ => first,
            };
            (index, second.is_none())
        };
        self.reveal_highlight(index);
        Some(if unique {
            AccessMatch::Unique(self.items[index].id.clone())
        } else {
            AccessMatch::Highlighted
        })
    }

    fn access_matches(&self, typed: char) -> impl Iterator<Item = usize> + '_ {
        self.items.iter().enumerate().filter_map(move |(i, item)| {
            (item.enabled
                && !self.hidden(i)
                && access_key_of(&item.label).is_some_and(|k| same_letter(k, typed)))
            .then_some(i)
        })
    }

    /// Makes the menu stand on its anchor: `y` is its bottom edge, for a menu opened from the
    /// bottom of a window.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    /// Places the menu inside a `width` x `height` window. Called by `draw`; call it before to
    /// know [`rect`](Self::rect).
    pub fn place(&mut self, p: &mut Painter, width: f32, height: f32) {
        self.place_in(p, Rect::new(0.0, 0.0, width, height));
    }

    /// Places the menu inside `area`, the part of the window it may use (the window less its
    /// title row, say), with a margin of a few px. The menu never rises above the area; one
    /// taller than the area is as tall as fits and scrolls ([`scroll_by`](Self::scroll_by)).
    pub fn place_in(&mut self, p: &mut Painter, area: Rect) {
        let new_query = self.follow_query();
        let (marks, icons) = self
            .picker
            .as_ref()
            .map_or_else(|| self.mark_columns(), |picker| (false, picker.has_icons()));
        let look = self.look;
        if self.hover.is_some_and(|i| self.hidden(i)) {
            self.set_keyboard_hover(None);
        }
        let (head, first) = (self.header_h(), self.first_shown());
        let lead = if let Some((_, _, label_x)) = self.cols {
            // The rows are drawn `inset` in from each side; the default inset is already in
            // the 4 px, so a wider one adds its excess at both sides.
            label_x + 4.0 + 2.0 * (look.inset - PAD).max(0.0)
        } else if look.one_lead {
            look.inset + if marks || icons { ONE_LEAD } else { NO_LEAD }
        } else {
            (if marks || icons { 40.0 } else { 14.0 }) + if marks && icons { MARK } else { 0.0 }
        };
        let w = if let Some(picker) = &self.picker {
            picker.natural_width(p, look.text, lead)
        } else {
            let mut w: f32 = 180.0;
            for (i, item) in self.items.iter().enumerate() {
                let arrow = self.opens_submenu(i);
                let hint = if (arrow && !self.submenu_hints) || item.hint.is_empty() {
                    0.0
                } else if self.has_hint_pill(i) {
                    // The pill is drawn at its own text size with padding, so it takes the room
                    // `draw_trailing` takes, with the same 10 px to spare.
                    self.pill_width(p, &item.hint) + 28.0
                } else {
                    p.measure(Face::Ui, 12.0, &item.hint) + 28.0
                };
                let hint = hint + if arrow { ARROW } else { 0.0 };
                if let Some(rich) = self.rich_width(p, i, hint) {
                    w = w.max(rich);
                    continue;
                }
                let (label, _) = self.shown(&item.label);
                w = w.max(lead + p.measure(Face::Ui, look.text, &label) + hint + 16.0);
            }
            self.option_group_width(p, w)
        };
        let w = w.max(self.min_w).min(self.max_w).min(area.w - 8.0);
        let content: f32 = head
            + 2.0 * look.pad
            + (0..self.items.len())
                .map(|n| {
                    self.row_h(n, &look) + self.before(n, &look, first) + self.option_heading_h(n)
                })
                .sum::<f32>();
        let h = if let Some(picker) = &self.picker {
            let count = picker.card_rows();
            let card =
                head + 2.0 * look.pad + count as f32 * look.row + (count - 1) as f32 * self.row_gap;
            card.min(if area.h.is_finite() {
                (area.h * 0.60).max(0.0)
            } else {
                0.0
            })
        } else {
            content
        };
        // The top of a menu that stands on its anchor's top, kept as it is (not rounded again).
        let mut stands = None;
        let (x, y, shown) = match self.around {
            Some(around) => {
                let placed = match around {
                    Around::Below(anchor) => crate::submenu::around(w, h, anchor, area),
                    Around::Clear(anchor) => crate::submenu::around_clear(w, h, anchor, area),
                    Around::By(anchor, align, fit) => {
                        crate::submenu::around_by(w, h, anchor, area, align, fit)
                    }
                    Around::Beside(item, leftward) => {
                        crate::submenu::beside_with(w, h, item, area, leftward, &look)
                    }
                };
                self.went_left = placed.left;
                self.went_up = placed.above;
                let (mut x, mut y) = (placed.rect.x, placed.rect.y);
                if let Around::Below(anchor) | Around::By(anchor, ..) = around {
                    // A menu hung from its anchor's right edge keeps that edge on the anchor's
                    // after rounding: x and w rounded apart could leave it most of a px short,
                    // and a joined menu (`joins`) apart from its control. So the right edge is
                    // rounded and the left taken from it; likewise the bottom of a menu standing
                    // on its anchor's top, whose top is then not rounded again (its height may be
                    // a fraction in a look of fractional sizes).
                    if placed.left && x == anchor.right() - placed.rect.w {
                        x = anchor.right().round() - w.round();
                    }
                    if placed.above && y == anchor.y - h {
                        y = anchor.y.round() - placed.rect.h;
                        stands = Some(y);
                    }
                }
                (x, y, placed.rect.h)
            }
            None => {
                let top = area.y.max(4.0);
                let bottom = area.bottom() - 4.0;
                let mut x = if self.align_right {
                    self.anchor.0 - w
                } else {
                    self.anchor.0
                };
                let mut y = if self.above {
                    (self.anchor.1 - h).max(top)
                } else {
                    // Where it was opened, even when that is in the title row (a tab's own
                    // menu); only being pushed up to fit stops at the area's top.
                    self.anchor.1
                };
                x = x.min(area.right() - w - 4.0).max(area.x + 4.0);
                if y + h > bottom {
                    y = (bottom - h).max(top);
                }
                (x, y, h.min(bottom - top))
            }
        };
        // Replacing the picker rows clears their rectangles and sets its own scroll rule.
        if self.picker.is_some() && !self.rows.is_empty() && shown < self.rect.h {
            self.reveal = self.hover;
        }
        let w = if self.picker.is_some() { w.max(0.0) } else { w };
        if !self.option_groups.is_empty() && shown < self.rect.h {
            self.reveal = self.hover;
        }
        self.rect = Rect::new(x.round(), stands.unwrap_or(y.round()), w.round(), shown);
        self.content = content;
        let max = (content - shown).max(0.0);
        if let Some(i) = self.reveal.take() {
            let (off, row) = self.span(i, &look);
            let view = (shown - head).max(0.0);
            if !self.option_groups.is_empty() {
                self.scroll = self.option_reveal_scroll(i, off, row);
            } else if off - look.pad < self.scroll {
                self.scroll = off - look.pad;
            } else if off + row + look.pad > self.scroll + view {
                self.scroll = off + row + look.pad - view;
            }
        }
        self.scroll = self.clamped_scroll(self.scroll, max);
        self.layout_rows(first);
        if new_query && self.picker.is_none() && self.hover.is_some_and(|i| !self.row_in_view(i)) {
            self.unlight();
        }
    }

    fn layout_rows(&mut self, first: usize) {
        let look = self.look;
        self.rows.clear();
        self.laid_at = self.scroll;
        let mut ry = self.rect.y + self.header_h() + look.pad - self.scroll;
        for i in 0..self.items.len() {
            ry += self.before(i, &look, first) + self.option_heading_h(i);
            let row = self.row_h(i, &look);
            self.rows.push(Rect::new(
                self.rect.x + look.inset,
                ry,
                (self.rect.w - 2.0 * look.inset).max(0.0),
                row,
            ));
            ry += row;
        }
    }

    pub(crate) fn picker_body_height(&self) -> f32 {
        (self.rect.h - self.header_h() - 2.0 * self.look.pad).max(0.0)
    }

    pub(crate) fn replace_picker_rows(
        &mut self,
        items: Vec<Item<T>>,
        selected: Option<usize>,
        scroll: crate::submenu::picker::ScrollAfterRows,
    ) {
        use crate::submenu::picker::ScrollAfterRows;
        self.items = items;
        let bar_use = self.bar_use;
        self.set_keyboard_hover(selected);
        // A branch opened by a click leaves the rows where the bar put them.
        self.bar_use = if scroll == ScrollAfterRows::Clamp {
            bar_use
        } else {
            scrollbar::BarUse::No
        };
        self.reveal = if scroll == ScrollAfterRows::Reveal {
            selected
        } else {
            None
        };
        if scroll == ScrollAfterRows::Top {
            self.back_to_top();
        }
        self.rows.clear();
    }

    #[cfg(feature = "host")]
    pub(crate) fn invalidate_picker_position(&mut self) {
        if let Some(picker) = &mut self.picker {
            picker.anchor_space = None;
            picker.caret = None;
            picker.pointer = None;
        }
        self.rect = Rect::default();
        self.rows.clear();
        self.reveal = self.hover;
    }

    pub fn draw(&mut self, p: &mut Painter, pal: &Palette, width: f32, height: f32) {
        self.draw_in(p, pal, Rect::new(0.0, 0.0, width, height));
    }

    /// Places the menu inside `area` ([`place_in`](Self::place_in)) and draws it.
    pub fn draw_in(&mut self, p: &mut Painter, pal: &Palette, area: Rect) {
        self.theme_input = ThemeInput::Rest;
        self.place_in(p, area);
        self.draw_placed(p, pal);
    }

    fn draw_placed(&mut self, p: &mut Painter, pal: &Palette) {
        let (marks, icons) = self.mark_columns();
        let look = self.look;
        // A frosted menu draws its own card; its lit rows let some of it through.
        let glass = self.draw_glass_card(p, pal);
        if !glass {
            draw_card(p, pal, self.rect, &look);
        }
        let lit_alpha = self.lit_alpha();
        let head = self.header_h();
        let body = Rect::new(
            self.rect.x,
            self.rect.y + head,
            self.rect.w,
            (self.rect.h - head).max(0.0),
        );
        let old = p.clip(if self.option_groups.is_empty() {
            body
        } else {
            self.option_viewport()
        });
        for (i, item) in self.items.iter().enumerate() {
            if self.hidden(i) {
                continue;
            }
            let r = self.rows[i];
            if let Some(picker) = &self.picker {
                if r.y < body.bottom() && r.bottom() > body.y && body.h > 0.0 {
                    if self.hover == Some(i) {
                        p.rbox_a(r, look.hover_radius, pal.hover, lit_alpha);
                        self.draw_glass_row_cue(p, r, pal.hover, lit_alpha, false);
                    } else if picker.pointer == Some(i) {
                        p.rbox_a(r, look.hover_radius, pal.hover, 0.5 * lit_alpha);
                    }
                    picker.draw_row(p, pal, i, r, look.text);
                }
                continue;
            }
            if item.separator_before && !self.filtering() {
                let line = Rect::new(
                    self.rect.x + 1.0,
                    r.y - look.separator / 2.0 - 0.5,
                    self.rect.w - 2.0,
                    1.0,
                );
                p.fill(line, pal.popup_line);
            }
            let lit = self.hover == Some(i) && item.enabled;
            let strong = lit && self.high_contrast;
            let current_on_glass = glass && self.is_current(i);
            let fade = self.fade.as_ref().and_then(|f| f.get(i).copied());
            match fade {
                // The current row draws its own highlight for the whole hover transition.
                _ if current_on_glass => {}
                // Under high contrast the highlight is at once, as the system's.
                Some(a) if !self.high_contrast && a < 1.0 => {
                    if a > 0.0 {
                        if look.hover_radius > 0.0 {
                            p.rbox_a(r, look.hover_radius, pal.hover, a * lit_alpha);
                        } else {
                            p.fill_a(r, pal.hover, a * lit_alpha);
                        }
                    }
                }
                _ => {
                    if lit {
                        let fill = if strong { pal.accent } else { pal.hover };
                        if look.hover_radius > 0.0 {
                            p.rbox_a(r, look.hover_radius, fill, lit_alpha);
                        } else {
                            p.fill_a(r, fill, lit_alpha);
                        }
                    }
                }
            }
            self.draw_current(p, pal, i, r, current_on_glass);
            if glass && lit {
                let alpha = if current_on_glass {
                    lit_alpha
                } else {
                    fade.unwrap_or(1.0).min(1.0) * lit_alpha
                };
                self.draw_glass_row_cue(p, r, pal.hover, alpha, current_on_glass);
            }
            if self.draw_rich(p, pal, i, r, strong) {
                continue;
            }
            let cur = self.is_current(i);
            // Under high contrast everything on the highlighted row reads on Highlight.
            let ink = |c| if strong { pal.on_accent } else { c };
            let color = ink(self.rich_ink(pal, i, if item.enabled { pal.text } else { pal.faint }));
            let mut x = r.x + 9.0;
            if let Some((check, lead, label)) = self.cols {
                // The caller's columns: the mark, the icon or lead, and the label.
                if item.checked && !cur {
                    draw_mark(p, self.is_radio(i), r.x + check, r.cy(), ink(pal.accent));
                }
                // A lead takes the icon's place.
                if !self.draw_inline_lead(p, i, r.x + lead, r.cy()) && !item.icon.is_empty() {
                    let c = ink(self.rich_ink(
                        pal,
                        i,
                        if item.enabled { pal.muted } else { pal.faint },
                    ));
                    p.icon(item.icon, 14.0, r.x + lead, r.cy(), c);
                }
                x = r.x + label;
            } else if look.one_lead {
                // One column for both, the label after it: the mark when the item is checked,
                // else its icon.
                let col = r.x + ONE_LEAD / 2.0;
                if item.checked && !cur {
                    draw_mark(p, self.is_radio(i), col, r.cy(), ink(pal.accent));
                } else if !self.draw_inline_lead(p, i, col, r.cy()) && !item.icon.is_empty() {
                    let c = ink(self.rich_ink(
                        pal,
                        i,
                        if item.enabled { pal.muted } else { pal.faint },
                    ));
                    p.icon(item.icon, 14.0, col, r.cy(), c);
                }
                x = r.x + if marks || icons { ONE_LEAD } else { NO_LEAD };
            } else if marks || icons {
                // The check mark has a column of its own before the icons, so an item shows both
                // what it is and whether it is on. A menu without icons has the mark where the
                // icons would be.
                let mut col = r.x + 18.0;
                if item.checked && !cur {
                    draw_mark(p, self.is_radio(i), col, r.cy(), ink(pal.accent));
                }
                if marks && icons {
                    col += MARK;
                }
                if icons && !self.draw_inline_lead(p, i, col, r.cy()) && !item.icon.is_empty() {
                    let c = ink(self.rich_ink(
                        pal,
                        i,
                        if item.enabled { pal.muted } else { pal.faint },
                    ));
                    p.icon(item.icon, 14.0, col, r.cy(), c);
                }
                x = col + 18.0;
            }
            let hint_w = self.draw_trailing(p, pal, i, r, strong);
            let (label, key) = self.shown(&item.label);
            let room = r.right() - x - hint_w - 8.0;
            p.text(Face::Ui, look.text, x, r.cy(), &label, color, room);
            if let Some(key) = key.filter(|_| self.access_visible) {
                // Only when the label was drawn whole: an elided one may have cut the letter.
                if p.measure(Face::Ui, look.text, &label) <= room {
                    p.underline_range(Face::Ui, look.text, x, r.cy(), &label, key, color);
                }
            }
        }
        p.restore(old);
        self.draw_option_headings(p, pal);
        if let Some((track, thumb)) = self.scrollbar() {
            scroll::draw_scrollbar(p, pal, track, thumb, self.bar_active());
        }
        if head > 0.0 {
            let old = p.clip(self.rect);
            self.draw_header(p, pal);
            p.restore(old);
        }
    }

    /// Places the menu inside `area` and draws it as it opens or closes: `t` is how present it
    /// is, 0 gone and 1 there, from [`Animator::presence`](crate::anim::Animator::presence) or
    /// a [`Transient`](crate::anim::Transient) that holds the menu while it closes. The menu
    /// fades as a whole and moves [`MENU_DROP`] px into place, downwards (upwards for a menu
    /// that opens [`above`](Self::above) its anchor). At 1 this is
    /// [`draw_in`](Self::draw_in), pixel for pixel; at 0 the menu is placed and nothing is
    /// drawn. A menu that is closing takes no pointer and no keys: the application has let go
    /// of it and only draws it.
    pub fn draw_in_presence(&mut self, p: &mut Painter, pal: &Palette, area: Rect, t: f32) {
        self.place_in(p, area);
        let drop = if self.opened_above() {
            MENU_DROP
        } else {
            -MENU_DROP
        };
        let bounds = self.shadow_bounds();
        crate::anim::pop(p, bounds, t, (0.0, drop), |p| self.draw_in(p, pal, area));
    }

    /// Places and draws a menu that fades in from 5 logical pixels above and grows from
    /// 97% around its top-left corner. Sample `travel` with
    /// [`MotionStyle::transition`](crate::controls::surface::MotionStyle::transition) and
    /// `opacity` with [`MotionStyle::fade`](crate::controls::surface::MotionStyle::fade).
    /// Both are 1 at rest. Pointer hits follow the painted menu, while the layout rectangles
    /// and keyboard focus stay in place. A fully transparent menu treats pointer presses as
    /// outside clicks.
    /// A closing menu is drawn with this same method after the caller releases its input.
    pub fn draw_in_theme_motion(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        travel: f32,
        opacity: f32,
    ) {
        self.place_in(p, area);
        if opacity <= 0.0 || opacity.is_nan() {
            self.theme_input = ThemeInput::Hidden;
            return;
        }
        let t = if travel.is_nan() {
            1.0
        } else {
            travel.clamp(0.0, 1.25)
        };
        self.theme_input = ThemeInput::Rest;
        if t == 1.0 && opacity >= 1.0 {
            return self.draw_placed(p, pal);
        }
        let progress = 1.0 - t;
        let scale = 1.0 - 0.03 * progress;
        let under = (opacity < 1.0).then(|| p.snapshot(self.theme_motion_bounds()));
        let origin = p.offset(
            self.rect.x * (1.0 - scale),
            self.rect.y * (1.0 - scale) - 5.0 * progress,
        );
        let original_scale = p.scale;
        let moved = p.origin();
        self.theme_input = ThemeInput::Moved {
            scale: (original_scale * scale) / original_scale,
            dx: (i64::from(moved.0) - i64::from(origin.0)) as f32 / original_scale,
            dy: (i64::from(moved.1) - i64::from(origin.1)) as f32 / original_scale,
        };
        p.scale *= scale;
        self.draw_placed(p, pal);
        p.scale = original_scale;
        p.restore_offset(origin);
        if let Some(under) = under {
            p.fade(&under, opacity);
        }
    }

    /// Everything [`Self::draw_in_theme_motion`] can touch for the last placed menu,
    /// including overshoot and its shadow. Use this for damage throughout the transition.
    pub fn theme_motion_bounds(&self) -> Rect {
        let b = self.shadow_bounds();
        // Keep room both for the initial dip into the shadow and for the largest scaled box
        // during an overshoot, plus device rounding of the transform.
        let pad = 0.03 * b.w.max(b.h) + 7.0;
        b.inset(-pad)
    }

    /// Everything [`draw_in_presence`](Self::draw_in_presence) and
    /// [`draw_in_entering`](Self::draw_in_entering) touch at any `t`, with any [`Entrance`], as
    /// last placed: the frame, its shadow, the drop or slide and a device pixel round them
    /// ([`crate::anim::pop_bounds`]). The damage to mark while the menu opens or closes, and on
    /// the frame after it closed.
    pub fn presence_bounds(&self) -> Rect {
        let b = self.shadow_bounds();
        let drop = if self.opened_above() {
            MENU_DROP
        } else {
            -MENU_DROP
        };
        let mut r = crate::anim::pop_bounds(b, (0.0, drop));
        for side in [(-MENU_DROP, 0.0), (MENU_DROP, 0.0)] {
            let s = crate::anim::pop_bounds(b, side);
            let (x, y) = (r.x.min(s.x), r.y.min(s.y));
            r = Rect::new(
                x,
                y,
                r.right().max(s.right()) - x,
                r.bottom().max(s.bottom()) - y,
            );
        }
        r
    }

    /// What the menu draws where it was last placed, its shadow included: the rectangle a
    /// fade or a slide of it must take whole. 18 px round it for the toolkit's shadow; the
    /// soft shadow's reach ([`soft_bounds`]) in a look with [`Look::soft_shadow`].
    pub(crate) fn shadow_bounds(&self) -> Rect {
        if self.look.shadow && self.look.soft_shadow {
            soft_bounds(self.rect, &Shade::POPUP)
        } else {
            self.rect.inset(-18.0)
        }
    }

    /// Places the menu inside `area` and draws it at presence `t` with the entrance `how`: the
    /// same as [`draw_in_presence`](Self::draw_in_presence) for [`Entrance::Drop`], and at 1
    /// [`draw_in`](Self::draw_in) pixel for pixel whatever `how` is.
    pub fn draw_in_entering(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        t: f32,
        how: Entrance,
    ) {
        self.draw_entering_with(p, area, t, how, |p, m| m.draw_in(p, pal, area));
    }

    /// As [`draw_in_entering`](Self::draw_in_entering), with the drawing given: `draw` draws
    /// the menu and anything that belongs to it (a submenu's arrow, a badge), all of it moving
    /// and fading as one thing. It is called with the menu placed, and not at all at 0.
    pub fn draw_entering_with(
        &mut self,
        p: &mut Painter,
        area: Rect,
        t: f32,
        how: Entrance,
        draw: impl FnOnce(&mut Painter, &mut Self),
    ) {
        self.place_in(p, area);
        let drop = if self.opened_above() {
            MENU_DROP
        } else {
            -MENU_DROP
        };
        let shift = match how {
            Entrance::Drop => (0.0, drop),
            // A menu above its control cannot unfold downward from it: it rises, as a dropped
            // one above does.
            Entrance::Unfold if self.opened_above() => (0.0, drop),
            Entrance::Unfold => {
                let (rect, bounds) = (self.rect, self.shadow_bounds());
                crate::anim::unfold(p, rect, bounds, t, |p| draw(p, self));
                return;
            }
            Entrance::Side { leftward: false } => (-MENU_DROP, 0.0),
            Entrance::Side { leftward: true } => (MENU_DROP, 0.0),
            Entrance::Fade => (0.0, 0.0),
        };
        let bounds = self.shadow_bounds();
        crate::anim::pop(p, bounds, t, shift, |p| draw(p, self));
    }

    /// Everything the menu draws where it was last placed, its shadow included: what a fade of
    /// it must take whole.
    pub fn drawn_bounds(&self) -> Rect {
        self.shadow_bounds()
    }

    /// [`draw_in`](Self::draw_in) with the hover row's fill fading in on the row the pointer or
    /// the keys reach and out on the one they left (roadmap X3), by
    /// [`crate::anim::document::HOVER`]. `id` names the menu in `anim`. At rest, and when the
    /// animator does not animate, this is `draw_in`, pixel for pixel; under high contrast the
    /// highlight is at once.
    pub fn draw_in_animated(
        &mut self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        anim: &mut crate::anim::Animator,
        id: impl crate::anim::AsId,
    ) {
        let id = crate::anim::Id::new(id);
        let fade = (0..self.items.len())
            .map(|i| {
                let on = self.hover == Some(i) && self.items[i].enabled;
                anim.toggle(id.with(("row", i)), on, crate::anim::document::HOVER)
            })
            .collect();
        self.fade = Some(fade);
        self.draw_in(p, pal, area);
        self.fade = None;
    }

    /// Where the menu was last placed.
    pub fn rect(&self) -> Rect {
        self.rect
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        self.pointer_position(x, y)
            .is_some_and(|(x, y)| self.rect.contains(x, y))
    }

    pub(crate) fn theme_hidden(&self) -> bool {
        matches!(self.theme_input, ThemeInput::Hidden)
    }

    /// The menu's visible rectangle in pointer coordinates for routing between menus.
    pub(crate) fn pointer_rect(&self) -> Rect {
        match self.theme_input {
            ThemeInput::Rest => self.rect,
            ThemeInput::Hidden => Rect::default(),
            ThemeInput::Moved { scale, dx, dy } => Rect::new(
                self.rect.x * scale + dx,
                self.rect.y * scale + dy,
                self.rect.w * scale,
                self.rect.h * scale,
            ),
        }
    }

    pub(crate) fn pointer_position(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        match self.theme_input {
            ThemeInput::Rest => Some((x, y)),
            ThemeInput::Hidden => None,
            ThemeInput::Moved { scale, dx, dy } => Some(((x - dx) / scale, (y - dy) / scale)),
        }
    }

    /// Updates the hovered row. Returns true if it changed. While a press on the scrollbar
    /// ([`bar_press`](Self::bar_press)) is down the move is the bar's, and no row lights up.
    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        if self.bar_press_down() {
            return self.bar_pointer(x, y).redraw();
        }
        let hit = self
            .pointer_position(x, y)
            .and_then(|(x, y)| {
                let in_options = if self.option_groups.is_empty() {
                    self.body_contains(x, y)
                } else {
                    self.option_viewport().contains(x, y)
                };
                in_options
                    .then(|| self.rows.iter().position(|r| r.contains(x, y)))
                    .flatten()
            })
            .filter(|&i| self.items.get(i).is_some_and(|item| item.enabled) && !self.hidden(i));
        if hit != self.hover {
            self.pointer_moved(self.hover, hit);
        }
        self.set_pointer_hover(hit)
    }

    /// Sets a pointer highlight when the caller has already hit-tested the row.
    pub(crate) fn set_pointer_hover(&mut self, hit: Option<usize>) -> bool {
        let before = (self.hover, self.pointer_hover_fill_only());
        self.hover = hit;
        self.pointer_hover = hit;
        before != (self.hover, self.pointer_hover_fill_only())
    }

    pub(crate) fn set_keyboard_hover(&mut self, hit: Option<usize>) {
        self.hover = hit;
        self.pointer_hover = None;
        if hit.is_some() {
            self.bar_use = scrollbar::BarUse::No;
        }
    }

    fn reveal_highlight(&mut self, index: usize) {
        self.set_keyboard_hover(Some(index));
        self.reveal = Some(index);
    }

    /// Moves the keyboard highlight by one enabled row.
    pub fn step(&mut self, forward: bool) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let mut i = self.hover.unwrap_or(if forward { n - 1 } else { 0 });
        for _ in 0..n {
            i = if forward {
                (i + 1) % n
            } else {
                (i + n - 1) % n
            };
            if self.items[i].enabled && !self.hidden(i) {
                self.reveal_highlight(i);
                return;
            }
        }
    }

    /// Moves the keyboard highlight to row `index` and brings it into view at the next
    /// placement, as [`step`](Self::step) does for the next row. Returns false, and changes
    /// nothing, for an index past the last item or a disabled item.
    pub fn highlight(&mut self, index: usize) -> bool {
        if !self.items.get(index).is_some_and(|i| i.enabled) || self.hidden(index) {
            return false;
        }
        self.reveal_highlight(index);
        true
    }

    /// Scrolls the rows down the list by `dy` logical px (negative goes back up) and moves the
    /// placed rows with it. Returns true if the menu moved. A menu that fits does not move.
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        if !self.option_groups.is_empty() && !dy.is_finite() {
            return false;
        }
        let max = (self.content - self.rect.h).max(0.0);
        let next = self.clamped_scroll(self.scroll + dy, max);
        let moved = next != self.scroll;
        let d = next - self.scroll;
        self.scroll = next;
        if self.option_groups.is_empty() {
            for r in &mut self.rows {
                r.y -= d;
            }
            self.laid_at += d;
        } else if moved && !self.rows.is_empty() {
            self.layout_rows(self.first_shown());
        }
        moved
    }

    /// Scrolls to `to` logical px from the top at the next placement, as far as the rows go: for
    /// a menu built again in place of an open one, which starts at the top otherwise. Give it the
    /// old menu's [`scroll`](Self::scroll), and set [`hover`](Self::hover) for a row to stay lit;
    /// [`highlight`](Self::highlight) would bring that row into view. Not a number is the top.
    pub fn scroll_to(&mut self, to: f32) {
        self.scroll = if to.is_nan() {
            0.0
        } else {
            to.clamp(0.0, f32::MAX)
        };
        self.reveal = None;
    }

    /// Scrolls to the end of the rows at the next placement (for a menu opened already scrolled,
    /// and for screenshots).
    pub fn scroll_to_end(&mut self) {
        self.scroll = f32::MAX;
    }

    /// Whether the menu is taller than the room it was placed in, so that it scrolls.
    pub fn scrolls(&self) -> bool {
        self.content > self.rect.h + 0.5
    }

    /// How far the rows are scrolled, in logical px.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Where row `index` was last placed, scrolling included (it may lie partly or wholly
    /// outside [`rect`](Self::rect)). An index past the last item gives an empty rectangle.
    pub fn row_rect(&self, index: usize) -> Rect {
        self.rows.get(index).copied().unwrap_or_default()
    }

    /// The highlighted item's id, for a click or Enter. None when the highlight names no item:
    /// the items were replaced by fewer while the menu was open.
    pub fn chosen(&self) -> Option<T> {
        let index = self.hover?;
        let item = self.items.get(index)?;
        (item.enabled && !self.hidden(index)).then(|| item.id.clone())
    }
}

/// Where row `index` of a menu with these `items` sits: its distance below the top of the placed
/// menu ([`Menu::rect`]) and its height, in logical pixels. A submenu opened beside an item
/// anchors on this, so no app needs to know the menu's padding, row height or separator gap.
/// An index past the last item gives the offset a row would have there. This is the rounded
/// look's layout; a menu drawn in another is [`row_span_with`].
/// A menu with headings or two-line rows ([`Item::heading`], [`Item::two_line`]) has rows of
/// its own heights: ask it [`Menu::row_rect`].
pub fn row_span<T>(items: &[Item<T>], index: usize) -> (f32, f32) {
    row_span_with(items, index, &Look::ROUNDED)
}

/// [`row_span`] for a menu drawn in `look` ([`Menu::with_look`]), its sizes made
/// [`sane`](Look::sane) as the menu makes them.
pub fn row_span_with<T>(items: &[Item<T>], index: usize, look: &Look) -> (f32, f32) {
    let look = look.sane();
    let mut y = look.pad;
    for (i, item) in items.iter().enumerate() {
        if item.separator_before {
            y += look.separator;
        }
        if i == index {
            return (y, look.row);
        }
        y += look.row;
    }
    (y, look.row)
}

#[cfg(test)]
#[path = "menu_tests.rs"]
mod tests;
