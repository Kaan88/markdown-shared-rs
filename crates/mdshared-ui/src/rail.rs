//! A navigation rail: a column of rows (an icon, a label and perhaps a count) down the side of a
//! window, one of them the current page, that collapses from labels to icons only. Model and
//! drawing; the caller owns the events and what a choice does.
//!
//! The model is [`Rail`]: the [`Item`]s, which one is selected, which one the keyboard is on,
//! which one is under the pointer or held down, and whether the rail is collapsed. It lays its
//! rows out in a rectangle the caller gives it ([`Rail::layout`]), answers where a point is
//! ([`Rail::hit`]), and takes the events the caller passes in (`press`, `release`, `cancel`,
//! `hover`, `leave`, `key`), each answering what happened. Nothing is stored between calls but
//! those few states, and no clock is read: the width between the two measures
//! ([`Rail::width`]) is asked of the [`Animator`], which moves it and, under reduced motion,
//! jumps. Collapsing and expanding change only that flag, so the selection and the keyboard's
//! place stay where they were.
//!
//! The rows: the items in the order they were given, those marked [`Item::at_foot`] pinned to
//! the bottom after the others, and the one optional collapse row ([`Rail::collapse_row`]) last
//! of all. All of them can be reached with the keyboard in both states: Up, Down, Home and End
//! move [`Rail::focused`], Enter and Space take the row. Arrow keys do not change the selection,
//! as a tab strip that activates on Enter does not; taking a row ([`Outcome::Chose`]) does.
//!
//! The keyboard: Tab is the caller's. When Tab comes into the rail the caller calls
//! [`Rail::enter`] (the keyboard goes to the selected row, as in a tab list, else the first);
//! when Tab leaves it calls `focus(None)`. Until then Enter and Space answer
//! [`Outcome::Ignored`].
//!
//! [`Rail::draw`] paints the requested background and draws the rows in the palette passed in.
//! [`Rail::draw_rows`] draws only the rows over a background painted by the caller.
//! The selected row has the palette's
//! `on` fill ([`tokens::selected`], which gives the accent under a high-contrast palette; set
//! [`Look::high_contrast`] when the palette is the system's contrast theme), a
//! 3 DIP accent rule at its leading edge and the semibold face; a row under the pointer or held
//! has the hover or press fill. An accent count shows as a filled pill at the right of an expanded row and a muted one as
//! plain muted text; a collapsed row draws none unless [`Look::collapsed_badges`]. The caller's own background
//! ([`Background`], flat or a wash from top to bottom) is drawn first when asked for; the text
//! and icons are the palette's `text`, so they keep their contrast over whatever the caller's
//! background is, as long as it is one the palette's `text` reads on.
//!
//! The rest of the mockup's look is opt-in on [`Look`], each off by default so that the default
//! look draws as it always did: the icon's inset ([`Look::icon_inset`]), the space above the
//! first row ([`Look::pad_top`]), a hover that is the text colour laid over what is beneath
//! with an outline under high contrast ([`Look::translucent_hover`]), a contrast floor for muted
//! text ([`Look::muted_floor`]), the rule's and the pill's measures ([`Look::rule_inset`],
//! [`Look::pill_h`], [`Look::count_text`], [`Look::fold_icon`]) and a tip on a labelled
//! expanded row ([`Look::tips_expanded`]).
//!
//! A collapsed rail draws no labels. [`Rail::tip`] then gives what a tooltip beside an icon says
//! (the label, the shortcut and the rectangle to anchor on) for the row under the pointer or on
//! the keyboard ([`Rail::tip_shown`]); [`Tip::place`] hands it to
//! [`Bubble::tip_shortcut_beside`], and the caller draws the bubble it gets above everything
//! else. With the feature `a11y`, [`Rail::a11y`] builds the tab list a screen reader reads, each
//! tab named with its count ("Programs, 27").
//!
//! Deliberately not here: the pages the rows lead to; the persistence of the collapsed state
//! (one bool for the caller's settings); the tooltip's delay and drawing (`overlay`); a
//! scrolling rail (a window too short for its rows clips them); motion of the rows themselves
//! (a fade of the hover fill, a slide of the selection) and drag to reorder.
//!
//! Sheets for a person to look at: `cargo test -p mdshared-ui rail_sheet -- --ignored`, then
//! open `target/specimen/rail-*.png`.

use crate::anim::{Animator, AsId, Id, fluent};
use crate::controls::display::{
    Badge as Pill, BadgeSize, badge_corner, badge_width_sized, draw_badge_sized,
};
use crate::cover::contrast;
use crate::focus::draw_ring;
use crate::gfx::{Along, Face, Painter, Rect, Rgb, mix};
use crate::glyph;
use crate::keys::KeyName;
use crate::overlay::{Bubble, ShortcutTip, Side};
use crate::theme::Palette;
use crate::tokens;

/// The id of the collapse row, which no [`Item`] may have: [`Outcome::Collapsed`] answers for
/// it, and [`Rail::focused`] names it. An item given this id is left out by [`Rail::new`].
pub const COLLAPSE: u32 = u32::MAX;

/// What lies behind the rail's rows. [`Rail::draw`] paints it over the whole rail rectangle.
/// [`Rail::draw_rows`] uses it to describe what the caller has already painted there.
/// More background choices may be added in the future.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// Nothing: the caller has painted what is behind (the window's title colour, say).
    #[default]
    None,
    /// One colour.
    Flat(Rgb),
    /// A colour at the top blending to another at the bottom, as `Painter::gradient` does
    /// along the vertical axis.
    Wash {
        /// The colour of the top edge.
        top: Rgb,
        /// The colour of the bottom edge.
        bottom: Rgb,
    },
}

/// The measures and the background of a rail, all in logical pixels.
///
/// The defaults are the shell's: 200 wide with labels, 64 with icons only, rows 36 high with a
/// radius of 6, 8 from the rail's edges. A value that is NaN, infinite or negative (zero, for the
/// row height and the text size) is replaced by its default wherever it is read.
/// Build with `..Look::default()`, or with `Look::default()` and the `with_*` builders: fields
/// will be added.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The width of an expanded rail, with labels.
    pub wide: f32,
    /// The width of a collapsed rail, with icons only.
    pub narrow: f32,
    /// The height of a row.
    pub row_h: f32,
    /// The corner radius of a row's fill.
    pub radius: f32,
    /// The space between the rail's edges and its rows, and above the first.
    pub pad: f32,
    /// The space between two rows.
    pub gap: f32,
    /// The size of an icon.
    pub icon: f32,
    /// The size of a label.
    pub text: f32,
    /// The width of the selected row's accent rule.
    pub rule: f32,
    /// The background that [`Rail::draw`] paints or that the caller describes to [`Rail::draw_rows`].
    pub background: Background,
    /// The system asks for high contrast (`Cx::high_contrast`, `platform::system_high_contrast`):
    /// the selected row is drawn in [`tokens::selected`]'s high-contrast pair, the palette's
    /// accent with `on_accent`. Set it whenever the palette comes from
    /// [`tokens::Tokens::from_system_colors`], which is not one of the toolkit's two
    /// high-contrast palettes and so is not recognised by itself. Off by default.
    pub high_contrast: bool,
    /// The height of the collapse row, the mockup's `.fold` (30). The other rows keep
    /// [`Look::row_h`].
    pub fold_h: f32,
    /// The collapse row is drawn in the palette's muted ink, as the mockup's fold row is, not
    /// in the text ink. On by default.
    pub fold_muted: bool,
    /// A collapsed row draws its count as the small badge on the corner of its icon
    /// ([`badge_corner`]). Off by default: the mockup draws no count in the compact rail, and
    /// the badge covers part of the icon. The count is in the row's tip and its accessible name
    /// either way.
    pub collapsed_badges: bool,
    /// A muted count in an expanded row is drawn as a framed pill (the toolkit's badge), not as
    /// plain muted text as the mockup has it. Off by default. An accent count is a filled pill
    /// either way.
    pub count_pill: bool,
    /// How far in from a row's leading edge an expanded row's icon starts (the mockup's 12 with a
    /// 16 icon, which puts its centre 20 in). `None` (the default) keeps the icon's centre where
    /// a collapsed row has it, half the narrow measure less the padding (24), so it does not
    /// move between the states; with `Some(inset)` it sits `inset` in while labels show, and the
    /// label follows it by 12 as before. A collapsed row (or one on its way, below half way) is
    /// not changed. Unusable numbers are `None`.
    pub icon_inset: Option<f32>,
    /// The space above the first row, where the sides and the foot keep [`Look::pad`] (the
    /// mockup pads the rail 4 above and 8 around). `None` (the default) is [`Look::pad`]. This
    /// moves the head rows' places in [`Rail::layout`], so hits and accessibility bounds follow.
    pub pad_top: Option<f32>,
    /// A hovered or held row is drawn as the text colour laid over whatever is beneath (6 % for a
    /// hover, 10 % held; the mockup's `color-mix(text 6%, transparent)`), so a wash shows through
    /// it, not as the palette's opaque `hover` and `press`. Under a contrast palette (or with
    /// [`Look::high_contrast`]), where so faint a tint would not show, the row is outlined in
    /// the palette's accent (the system's Highlight) and not filled. Off by default.
    pub translucent_hover: bool,
    /// The least contrast, as a ratio (4.5 is WCAG AA for text), that the muted text (a muted
    /// count and the collapse row) keeps against what it lies on: the background where the row is,
    /// then the hover or selection fill. Text that already reads is left as the palette has it;
    /// text that does not is lifted toward the palette's `text`, in twentieths, only as far as it
    /// needs. With [`Background::None`] what lies beneath is taken to be the palette's `title`
    /// (the window's own colour for a rail, as in the mockup). `None` (the default) leaves the
    /// muted ink as it is. A number that is not finite is `None`.
    pub muted_floor: Option<f32>,
    /// The accent rule's inset from the row's top and from its bottom (the mockup's 9 on a 36
    /// row, an 18 high rule). `None` (the default) is the rule 16 high, centred. Its width is
    /// [`Look::rule`].
    pub rule_inset: Option<f32>,
    /// The height of an accent count's pill (the mockup's 16). `None` (the default) is the
    /// toolkit's badge. With `Some(h)` the pill is `h` high and round, its width the count's
    /// text and 6 either side (at least `h`, rounded to whole pixels), set 12 in from the row's
    /// right edge as a muted count is; the framed pill of [`Look::count_pill`] is not changed.
    pub pill_h: Option<f32>,
    /// The size of a count's text: a muted count and a pill made by [`Look::pill_h`] (the
    /// mockup's 11.5). `None` (the default) is [`Look::text`] less 1.5.
    pub count_text: Option<f32>,
    /// The size of the collapse row's glyph (the mockup's 15). `None` (the default) is
    /// [`Look::icon`]. Its label follows it by 12.
    pub fold_icon: Option<f32>,
    /// An expanded rail also gives a tip for a labelled row ([`Rail::tip`]): the label and the
    /// shortcut, as the mockup's `title` "Programs (Ctrl+1)". A collapsed rail's tip is not
    /// changed. Off by default: an expanded rail has no tip.
    pub tips_expanded: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            wide: 200.0,
            narrow: 64.0,
            row_h: 36.0,
            radius: 6.0,
            pad: 8.0,
            gap: 2.0,
            icon: 14.0,
            text: 13.0,
            rule: 3.0,
            background: Background::None,
            high_contrast: false,
            fold_h: 30.0,
            fold_muted: true,
            collapsed_badges: false,
            count_pill: false,
            icon_inset: None,
            pad_top: None,
            translucent_hover: false,
            muted_floor: None,
            rule_inset: None,
            pill_h: None,
            count_text: None,
            fold_icon: None,
            tips_expanded: false,
        }
    }
}

impl Look {
    /// The icon of an expanded row starts `inset` in from the row's edge: see
    /// [`Look::icon_inset`].
    pub fn with_icon_inset(mut self, inset: f32) -> Look {
        self.icon_inset = Some(inset);
        self
    }

    /// The space above the first row: see [`Look::pad_top`].
    pub fn with_pad_top(mut self, pad: f32) -> Look {
        self.pad_top = Some(pad);
        self
    }

    /// Hover and press laid over what is beneath, outlined under high contrast: see
    /// [`Look::translucent_hover`].
    pub fn with_translucent_hover(mut self) -> Look {
        self.translucent_hover = true;
        self
    }

    /// Keeps muted text at `ratio` against what it lies on: see [`Look::muted_floor`].
    pub fn with_muted_floor(mut self, ratio: f32) -> Look {
        self.muted_floor = Some(ratio);
        self
    }

    /// The accent rule's inset from the row's top and bottom: see [`Look::rule_inset`].
    pub fn with_rule_inset(mut self, inset: f32) -> Look {
        self.rule_inset = Some(inset);
        self
    }

    /// The height of an accent count's pill: see [`Look::pill_h`].
    pub fn with_pill_h(mut self, h: f32) -> Look {
        self.pill_h = Some(h);
        self
    }

    /// The size of a count's text: see [`Look::count_text`].
    pub fn with_count_text(mut self, size: f32) -> Look {
        self.count_text = Some(size);
        self
    }

    /// The size of the collapse row's glyph: see [`Look::fold_icon`].
    pub fn with_fold_icon(mut self, size: f32) -> Look {
        self.fold_icon = Some(size);
        self
    }

    /// An expanded rail gives a tip for a labelled row: see [`Look::tips_expanded`].
    pub fn with_tips_expanded(mut self) -> Look {
        self.tips_expanded = true;
        self
    }

    /// This look with every unusable number replaced by its default.
    fn clean(self) -> Look {
        let d = Look::default();
        let ok = |v: f32, d: f32| if v.is_finite() && v >= 0.0 { v } else { d };
        let pos = |v: f32, d: f32| if v.is_finite() && v > 0.0 { v } else { d };
        let some_ok = |v: Option<f32>| v.filter(|v| v.is_finite() && *v >= 0.0);
        let some_pos = |v: Option<f32>| v.filter(|v| v.is_finite() && *v > 0.0);
        Look {
            wide: ok(self.wide, d.wide),
            narrow: ok(self.narrow, d.narrow),
            row_h: pos(self.row_h, d.row_h),
            radius: ok(self.radius, d.radius),
            pad: ok(self.pad, d.pad),
            gap: ok(self.gap, d.gap),
            icon: pos(self.icon, d.icon),
            text: pos(self.text, d.text),
            rule: ok(self.rule, d.rule),
            background: self.background,
            high_contrast: self.high_contrast,
            fold_h: pos(self.fold_h, d.fold_h),
            fold_muted: self.fold_muted,
            collapsed_badges: self.collapsed_badges,
            count_pill: self.count_pill,
            icon_inset: some_ok(self.icon_inset),
            pad_top: some_ok(self.pad_top),
            translucent_hover: self.translucent_hover,
            muted_floor: some_pos(self.muted_floor),
            rule_inset: some_ok(self.rule_inset),
            pill_h: some_pos(self.pill_h),
            count_text: some_pos(self.count_text),
            fold_icon: some_pos(self.fold_icon),
            tips_expanded: self.tips_expanded,
        }
    }
}

/// What lies behind text in `row`: the caller's background at the row's top and at its bottom
/// (a wash differs between them), under the selected row's fill, or the hover or press fill
/// (a tint of the text colour over the background when [`Look::translucent_hover`], the
/// palette's own fill when not, the background itself under an outline).
#[allow(clippy::too_many_arguments)] // a row's place and every thing that decides its fill
fn row_grounds(
    pal: &Palette,
    look: &Look,
    area: Rect,
    row: Rect,
    selected_fill: Rgb,
    selected: bool,
    hot: Option<bool>,
    strong: bool,
) -> [Rgb; 2] {
    let at = |y: f32| match look.background {
        Background::Flat(c) => c,
        Background::Wash { top, bottom } => {
            mix(top, bottom, ((y - area.y) / area.h).clamp(0.0, 1.0))
        }
        Background::None => pal.title,
    };
    [row.y, row.bottom()].map(|y| {
        let ground = at(y);
        match hot {
            _ if selected => selected_fill,
            None => ground,
            Some(held) if look.translucent_hover => {
                if strong || look.high_contrast {
                    ground
                } else {
                    mix(ground, pal.text, if held { 0.10 } else { 0.06 })
                }
            }
            Some(true) => pal.press,
            Some(false) => pal.hover,
        }
    })
}

/// `base` as it is when it reads at `floor` against both `grounds`, else lifted toward `toward`
/// in twentieths only as far as it needs (`toward` itself at most). No floor leaves it.
fn lifted(base: Rgb, toward: Rgb, grounds: [Rgb; 2], floor: Option<f32>) -> Rgb {
    let Some(floor) = floor else { return base };
    (0..=20)
        .map(|i| mix(base, toward, i as f32 / 20.0))
        .find(|c| grounds.iter().all(|g| contrast(*c, *g) >= floor))
        .unwrap_or(toward)
}

/// A count on a row: muted, or filled with the accent (a run that is live).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badge {
    /// The number. Zero still shows; remove the badge to hide it.
    pub count: u64,
    /// Filled with the accent rather than muted.
    pub filled: bool,
}

impl Badge {
    /// A muted count.
    pub fn muted(count: u64) -> Badge {
        Badge {
            count,
            filled: false,
        }
    }

    /// A count filled with the accent.
    pub fn accent(count: u64) -> Badge {
        Badge {
            count,
            filled: true,
        }
    }
}

/// One row of a rail: what it is called to the caller, its icon, its label, and perhaps a count,
/// a shortcut for the tooltip and a place at the foot.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    id: u32,
    glyph: &'static str,
    label: String,
    shortcut: String,
    badge: Option<Badge>,
    foot: bool,
}

impl Item {
    /// A row the caller calls `id`, drawn with `glyph` (a path of the `glyph` module) and
    /// `label`.
    pub fn new(id: u32, glyph: &'static str, label: impl Into<String>) -> Item {
        Item {
            id,
            glyph,
            label: label.into(),
            shortcut: String::new(),
            badge: None,
            foot: false,
        }
    }

    /// Puts a count on the row.
    pub fn badge(mut self, badge: Badge) -> Item {
        self.badge = Some(badge);
        self
    }

    /// Pins the row to the bottom of the rail, after the rows that are not.
    pub fn at_foot(mut self) -> Item {
        self.foot = true;
        self
    }

    /// The shortcut a collapsed rail's tooltip names ("Ctrl+1"), as the caller writes it.
    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Item {
        self.shortcut = shortcut.into();
        self
    }

    /// The id the caller gave.
    pub fn id(&self) -> u32 {
        self.id
    }

    /// The label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The count on the row, if any.
    pub fn badge_of(&self) -> Option<Badge> {
        self.badge
    }
}

/// What an event did to a rail.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The event was not for the rail, or did nothing: leave it to whoever else wants it.
    Ignored,
    /// A key moved the keyboard (it may have stayed where it was, at an end): draw again.
    Moved,
    /// The row with this id was taken and is now selected: go to its page.
    Chose(u32),
    /// The collapse row was taken: the rail is now collapsed (`true`) or expanded. The rail's
    /// width changes under a pointer that has not moved, so call [`Rail::hover`] again with the
    /// pointer's last place at the new width (or [`Rail::leave`] if it is gone).
    Collapsed(bool),
}

/// What a collapsed row's tooltip says and where it points, from [`Rail::tip`].
#[derive(Clone, Debug, PartialEq)]
pub struct Tip {
    /// The id of the row.
    pub id: u32,
    /// The row's label.
    pub label: String,
    /// The row's shortcut, or "" for none.
    pub shortcut: String,
    /// The rectangle to anchor the bubble on: the row, stretched to the rail's edge, so the
    /// bubble clears the rail by its gap.
    pub anchor: Rect,
}

impl Tip {
    /// The bubble for this tip to the right of the rail in a `win_w` by `win_h` window:
    /// [`Bubble::tip_shortcut_beside`] on the right side with a 4 px gap. It flips and slides
    /// as that does, and gives an empty tip for geometry that cannot hold one.
    pub fn place(&self, p: &mut Painter, win_w: f32, win_h: f32) -> ShortcutTip {
        Bubble::tip_shortcut_beside(
            p,
            &self.label,
            &self.shortcut,
            self.anchor,
            win_w,
            win_h,
            Side::Right,
            4.0,
        )
    }
}

/// A rail's rows and the states of its pointer and keyboard. See the [module](self).
#[derive(Clone, Debug)]
pub struct Rail {
    /// The items, those at the head first and then those at the foot.
    items: Vec<Item>,
    /// The collapse row's two labels (collapsing, expanding), if there is one.
    collapse: Option<(String, String)>,
    collapsed: bool,
    selected: Option<u32>,
    focused: Option<u32>,
    hovered: Option<u32>,
    pressed: Option<u32>,
    id: Id,
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for Rail {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl Rail {
    /// A rail of `items`, expanded, with nothing selected. Those marked [`Item::at_foot`] go
    /// after the others, each group in the order given. A second item with an id already used,
    /// and one with [`COLLAPSE`], are left out.
    pub fn new(items: Vec<Item>) -> Rail {
        let mut seen = Vec::with_capacity(items.len());
        let mut kept = Vec::with_capacity(items.len());
        for it in items {
            if it.id != COLLAPSE && !seen.contains(&it.id) {
                seen.push(it.id);
                kept.push(it);
            }
        }
        // `false` sorts before `true`, and the sort is stable.
        kept.sort_by_key(|it| it.foot);
        Rail {
            items: kept,
            collapse: None,
            collapsed: false,
            selected: None,
            focused: None,
            hovered: None,
            pressed: None,
            id: Id::new("mdshared-ui::rail"),
        }
    }

    /// Adds the collapse row at the very foot: `collapse` is its label while the rail is
    /// expanded ("Collapse"), `expand` while it is collapsed ("Expand"). Its id is [`COLLAPSE`].
    pub fn collapse_row(mut self, collapse: &str, expand: &str) -> Rail {
        self.collapse = Some((collapse.to_owned(), expand.to_owned()));
        self
    }

    /// Names this rail's width in the animator; two rails on one animator need two names.
    pub fn with_id(mut self, id: impl AsId) -> Rail {
        self.id = Id::new(id);
        self
    }

    /// The items, head first and then foot, as the rows are laid out.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// How many rows there are: the items and the collapse row if there is one.
    pub fn rows(&self) -> usize {
        self.items.len() + usize::from(self.collapse.is_some())
    }

    /// The id of row `k` in layout order, [`COLLAPSE`] for the collapse row, `None` past the
    /// end.
    pub fn id_at(&self, k: usize) -> Option<u32> {
        match k.cmp(&self.items.len()) {
            std::cmp::Ordering::Less => Some(self.items[k].id),
            std::cmp::Ordering::Equal if self.collapse.is_some() => Some(COLLAPSE),
            _ => None,
        }
    }

    /// The position in layout order of the row with this id.
    pub fn index_of(&self, id: u32) -> Option<usize> {
        if id == COLLAPSE {
            return self.collapse.is_some().then_some(self.items.len());
        }
        self.items.iter().position(|it| it.id == id)
    }

    /// Whether the rail is collapsed to icons.
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// Collapses (`true`) or expands the rail. Nothing else changes: the selection and the
    /// keyboard's row stay, and the width follows on the animator ([`Self::width`]).
    pub fn set_collapsed(&mut self, collapsed: bool) {
        self.collapsed = collapsed;
    }

    /// The width of the rail now: [`Look::wide`] or [`Look::narrow`] by the state, moved
    /// between them on `anim` (167 ms; `Motion::SNAP` and so a jump under reduced motion, and
    /// the first frame that asks, are at the target at once). Ask on every frame while drawing,
    /// as with any animated value, and end the frame with `Animator::end_frame`.
    pub fn width(&self, anim: &mut Animator, look: &Look) -> f32 {
        let w = anim.value(self.id.with("width"), self.rest_width(look), fluent::MOVE);
        w.max(0.0)
    }

    /// The width the rail has at rest in its present state: [`Look::wide`] or [`Look::narrow`].
    pub fn rest_width(&self, look: &Look) -> f32 {
        let look = look.clean();
        if self.collapsed {
            look.narrow
        } else {
            look.wide
        }
    }

    /// The id of the selected row, if any.
    pub fn selected(&self) -> Option<u32> {
        self.selected
    }

    /// Selects the item with this id (a page the caller went to by itself). An id that is not
    /// an item's, including [`COLLAPSE`], changes nothing and answers `false`.
    pub fn set_selected(&mut self, id: u32) -> bool {
        if self.items.iter().any(|it| it.id == id) {
            self.selected = Some(id);
            true
        } else {
            false
        }
    }

    /// Puts a count on the item with this id, or takes it off (`None`): the queue's length while
    /// a run is live. Answers whether there is such an item.
    pub fn set_badge(&mut self, id: u32, badge: Option<Badge>) -> bool {
        match self.items.iter_mut().find(|it| it.id == id) {
            Some(it) => {
                it.badge = badge;
                true
            }
            None => false,
        }
    }

    /// The row the keyboard is on, drawn with a focus ring, or `None` while the rail does not
    /// have the keyboard.
    pub fn focused(&self) -> Option<u32> {
        self.focused
    }

    /// Gives the keyboard to the row with this id, or takes it away (`None`): the caller's Tab
    /// stop. An id that is not a row's is the same as `None`.
    pub fn focus(&mut self, id: Option<u32>) {
        self.focused = id.filter(|&i| self.index_of(i).is_some());
    }

    /// Gives the keyboard to the row a Tab into the rail should land on: the selected row, as
    /// in a tab list, else the first row. A Tab out of the rail is `focus(None)`.
    pub fn enter(&mut self) {
        self.focused = self.selected.or_else(|| self.id_at(0));
    }

    /// The row under the pointer, from the last [`Self::hover`].
    pub fn hovered(&self) -> Option<u32> {
        self.hovered
    }

    /// The row held down, from [`Self::press`] to [`Self::release`] or [`Self::cancel`].
    pub fn pressed(&self) -> Option<u32> {
        self.pressed
    }

    /// The rectangle of each row in `area`, in layout order. The rows fill the rail's width
    /// less [`Look::pad`] on each side; those at the head stack down from the top, and those at
    /// the foot (and the collapse row, last) stack up from the bottom. A rail too short for its
    /// rows lets the two groups overlap, the foot's rows on top, and a row past the area is cut
    /// by the drawing's clip. An area that is not a finite rectangle gives empty rectangles
    /// that no point is in.
    pub fn layout(&self, area: Rect, look: &Look) -> Vec<Rect> {
        let n = self.rows();
        if ![area.x, area.y, area.w, area.h]
            .into_iter()
            .all(f32::is_finite)
        {
            return vec![Rect::default(); n];
        }
        let look = look.clean();
        let head = self.items.iter().filter(|it| !it.foot).count();
        let w = (area.w - 2.0 * look.pad).max(0.0);
        let x = area.x + look.pad;
        let mut rects = vec![Rect::default(); n];
        let mut y = area.y + look.pad_top.unwrap_or(look.pad);
        for r in rects.iter_mut().take(head) {
            *r = Rect::new(x, y, w, look.row_h);
            y += look.row_h + look.gap;
        }
        // The foot's rows stack up from the bottom, the collapse row (shorter) lowest.
        let mut bottom = area.bottom() - look.pad;
        for k in (head..n).rev() {
            let h = if k >= self.items.len() {
                look.fold_h
            } else {
                look.row_h
            };
            rects[k] = Rect::new(x, bottom - h, w, h);
            bottom -= h + look.gap;
        }
        rects
    }

    /// The row a point is on (its id), or `None`: outside the rail, or between rows.
    pub fn hit(&self, area: Rect, look: &Look, x: f32, y: f32) -> Option<u32> {
        if !area.contains(x, y) {
            return None;
        }
        let rects = self.layout(area, look);
        // The last row wins where rows overlap, as the drawing puts it on top.
        let k = rects.iter().rposition(|r| r.contains(x, y))?;
        self.id_at(k)
    }

    /// A press at a point: takes the row under it as held down. Answers whether there was one
    /// (a press between rows is the caller's).
    pub fn press(&mut self, area: Rect, look: &Look, x: f32, y: f32) -> bool {
        self.pressed = self.hit(area, look, x, y);
        self.pressed.is_some()
    }

    /// The release of a press. When the pointer is on the row that was pressed, the row is taken:
    /// an item becomes the selection ([`Outcome::Chose`]), the collapse row toggles
    /// ([`Outcome::Collapsed`]). Released elsewhere, or with no press held (it was cancelled), it
    /// is [`Outcome::Ignored`]. Either way nothing is held down afterwards.
    pub fn release(&mut self, area: Rect, look: &Look, x: f32, y: f32) -> Outcome {
        let Some(held) = self.pressed.take() else {
            return Outcome::Ignored;
        };
        if self.hit(area, look, x, y) == Some(held) {
            self.take(held)
        } else {
            Outcome::Ignored
        }
    }

    /// Lets go of a press the window lost (`Event::PressLost` of `host`, `Focus(false)` without
    /// it): no row is held and nothing is taken, and a later release does nothing. Answers
    /// whether a row was held, which is whether to draw again.
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        self.pressed.take().is_some()
    }

    /// The pointer moved to a point: remembers the row under it for the hover fill and the tip.
    /// Answers whether that changed.
    pub fn hover(&mut self, area: Rect, look: &Look, x: f32, y: f32) -> bool {
        let now = self.hit(area, look, x, y);
        std::mem::replace(&mut self.hovered, now) != now
    }

    /// The pointer left the rail. Answers whether a row was hovered.
    pub fn leave(&mut self) -> bool {
        self.hovered.take().is_some()
    }

    /// A key. Up and Down move the keyboard one row, Home and End to the first and last, none of
    /// them wrapping and none of them changing the selection; with the keyboard on no row yet,
    /// Down and Home go to the first and Up and End to the last. Enter and Space take the row the
    /// keyboard is on, as a click does ([`Outcome::Chose`] or [`Outcome::Collapsed`]); with it on
    /// none they are [`Outcome::Ignored`]. Every other key, and any key of a rail with no rows,
    /// is [`Outcome::Ignored`]. The rows are the same collapsed and expanded.
    pub fn key(&mut self, key: &KeyName) -> Outcome {
        let n = self.rows();
        if n == 0 {
            return Outcome::Ignored;
        }
        let at = self.focused.and_then(|id| self.index_of(id));
        let to = match key {
            KeyName::Up => at.map_or(n - 1, |k| k.saturating_sub(1)),
            KeyName::Down => at.map_or(0, |k| (k + 1).min(n - 1)),
            KeyName::Home => 0,
            KeyName::End => n - 1,
            KeyName::Enter | KeyName::Space => {
                return match self.focused {
                    Some(id) => self.take(id),
                    None => Outcome::Ignored,
                };
            }
            _ => return Outcome::Ignored,
        };
        self.focused = self.id_at(to);
        Outcome::Moved
    }

    /// Takes a row: the same for a click and for Enter.
    fn take(&mut self, id: u32) -> Outcome {
        if id == COLLAPSE {
            if self.collapse.is_none() {
                return Outcome::Ignored;
            }
            self.collapsed = !self.collapsed;
            return Outcome::Collapsed(self.collapsed);
        }
        if self.index_of(id).is_none() {
            return Outcome::Ignored;
        }
        self.selected = Some(id);
        Outcome::Chose(id)
    }

    /// The label of a row as it reads now: the collapse row's depends on the state.
    fn label_of(&self, id: u32) -> Option<&str> {
        if id == COLLAPSE {
            let (collapse, expand) = self.collapse.as_ref()?;
            return Some(if self.collapsed { expand } else { collapse });
        }
        self.items
            .iter()
            .find(|it| it.id == id)
            .map(|it| it.label.as_str())
    }

    /// The tooltip of the row `id` while the rail is collapsed: its label, shortcut and anchor.
    /// An expanded rail shows its labels itself and has no tip, and neither does an id that is
    /// not a row's.
    ///
    /// With [`Look::tips_expanded`] an expanded rail gives a tip too, for an item whose label is
    /// not empty (the mockup's `title`, "Programs (Ctrl+1)"): the label as it is, with no count
    /// (the row shows its own) and the shortcut, anchored as a collapsed row's is. The collapse
    /// row has none then (its words are on the row), and neither has an item with no label.
    pub fn tip(&self, area: Rect, look: &Look, id: u32) -> Option<Tip> {
        if !self.collapsed {
            if !look.tips_expanded {
                return None;
            }
            let k = self.index_of(id)?;
            let it = self.items.get(k).filter(|it| !it.label.trim().is_empty())?;
            let row = self.layout(area, look)[k];
            return Some(Tip {
                id,
                label: it.label.clone(),
                shortcut: it.shortcut.clone(),
                anchor: Rect::new(row.x, row.y, (area.right() - row.x).max(row.w), row.h),
            });
        }
        let k = self.index_of(id)?;
        let row = self.layout(area, look)[k];
        let shortcut = self
            .items
            .get(k)
            .map_or_else(String::new, |it| it.shortcut.clone());
        // A collapsed row draws no count by default, so the tip says it: "Programs, 27".
        let label = match self.items.get(k).and_then(|it| it.badge) {
            Some(b) => format!(
                "{}, {}",
                self.label_of(id)?,
                mdshared_app::fmt::count(b.count)
            ),
            None => self.label_of(id)?.to_owned(),
        };
        Some(Tip {
            id,
            label,
            shortcut,
            anchor: Rect::new(row.x, row.y, (area.right() - row.x).max(row.w), row.h),
        })
    }

    /// The tip to show now: that of the row under the pointer, else of the row the keyboard is
    /// on, so a collapsed row names itself on hover and on focus. `None` when expanded (unless
    /// [`Look::tips_expanded`] and the row has a label) or when neither is on a row.
    pub fn tip_shown(&self, area: Rect, look: &Look) -> Option<Tip> {
        self.hovered
            .or(self.focused)
            .and_then(|id| self.tip(area, look, id))
    }

    /// Draws the rail in `area` (use [`Self::width`] for its width): the background, then each
    /// row. Changes nothing and records no hits. An area that is not a finite rectangle with a
    /// positive size draws nothing.
    ///
    /// Labels (and the counts beside them) show while the area is wider than half way
    /// between the two measures, in both directions of the move, and are cut to the room the row
    /// has; below that the rail draws icons only (and corner badges if asked). The icons stay where they
    /// are, so a rail on its way does not shuffle them.
    pub fn draw(&self, p: &mut Painter, pal: &Palette, area: Rect, look: &Look) {
        self.draw_impl(p, pal, area, look, true);
    }

    /// Draws the rows in `area` over a background the caller has already painted. The rows,
    /// including their state fills and focus rings, are drawn and clipped as in [`Self::draw`].
    /// A rail with no items and no collapse row draws nothing. An area with non-finite
    /// coordinates or a non-positive size also draws nothing.
    ///
    /// Set [`Look::background`] to describe the ground across `area`, such as a [`Background::Wash`]
    /// with the colours at its top and bottom. The rail uses that ground and each row's fill to
    /// choose muted ink when [`Look::muted_floor`] is set. [`Background::None`] uses the palette's
    /// `title` colour for this calculation: muted ink is lifted against `pal.title`. An app
    /// that paints its own wash must describe it in `Look::background`.
    pub fn draw_rows(&self, p: &mut Painter, pal: &Palette, area: Rect, look: &Look) {
        self.draw_impl(p, pal, area, look, false);
    }

    fn draw_impl(
        &self,
        p: &mut Painter,
        pal: &Palette,
        area: Rect,
        look: &Look,
        paint_background: bool,
    ) {
        if ![area.x, area.y, area.w, area.h]
            .into_iter()
            .all(f32::is_finite)
            || area.w <= 0.0
            || area.h <= 0.0
        {
            return;
        }
        let look = look.clean();
        if paint_background {
            match look.background {
                Background::Flat(c) => p.fill(area, c),
                Background::Wash { top, bottom } => {
                    p.gradient(area, 0.0, top, bottom, Along::Y, 1.0)
                }
                Background::None => {}
            }
        }
        let clip = p.clip(area);
        let (fill, ink) = tokens::selected(pal, look.high_contrast);
        let strong = fill != pal.on || ink != pal.text;
        // On an accent fill an accent-filled count would lose its pill, so it is drawn inverted.
        let inverted = Palette {
            field: ink,
            line: ink,
            text: fill,
            ..*pal
        };
        let labels = area.w > (look.wide + look.narrow) / 2.0;
        for (k, row) in self.layout(area, &look).into_iter().enumerate() {
            let Some(id) = self.id_at(k) else { break };
            let selected = self.selected == Some(id);
            let hot = if self.pressed == Some(id) {
                Some(true)
            } else {
                (self.hovered == Some(id)).then_some(false)
            };
            let grounds = row_grounds(pal, &look, area, row, fill, selected, hot, strong);
            let (face, colour) = if selected {
                (Face::Semibold, ink)
            } else if id == COLLAPSE && look.fold_muted {
                (
                    Face::Ui,
                    lifted(pal.muted, pal.text, grounds, look.muted_floor),
                )
            } else {
                (Face::Ui, pal.text)
            };
            if selected {
                p.rbox(row, look.radius, fill);
                // On an accent fill (a high-contrast palette) the rule is the ink, which the
                // accent would not show against, and it is set inside the row: at the edge
                // it would stand out of the fill against the window's own colour.
                let (x, c) = if strong {
                    (row.x + look.radius.min(4.0), ink)
                } else {
                    (row.x, pal.accent)
                };
                let rule = match look.rule_inset {
                    Some(v) => Rect::new(x, row.y + v, look.rule, (row.h - 2.0 * v).max(0.0)),
                    None => Rect::new(x, row.cy() - 8.0, look.rule, 16.0),
                };
                p.rbox(rule, look.rule / 2.0, c);
            } else if let Some(held) = hot {
                if look.translucent_hover {
                    if strong || look.high_contrast {
                        let outline = crate::focus::rounded_rect(row.inset(0.5), look.radius);
                        p.stroke_path(&outline, 1.0, pal.accent, 1.0);
                    } else {
                        let a = if held { 0.10 } else { 0.06 };
                        p.rbox_a(row, look.radius, pal.text, a);
                    }
                } else {
                    p.rbox(row, look.radius, if held { pal.press } else { pal.hover });
                }
            }
            // The icon's centre is the same in both states: half the collapsed row's width,
            // unless the caller asked for the mockup's inset while labels show.
            let cx = row.x + (look.narrow - 2.0 * look.pad).max(0.0) / 2.0;
            let size = if id == COLLAPSE {
                look.fold_icon.unwrap_or(look.icon)
            } else {
                look.icon
            };
            let cx = match look.icon_inset {
                Some(inset) if labels => row.x + inset + size / 2.0,
                _ => cx,
            };
            let glyph = match self.items.get(k) {
                Some(it) => it.glyph,
                None => glyph::SIDEBAR,
            };
            p.icon(glyph, size, cx, row.cy(), colour);
            let badge = self.items.get(k).and_then(|it| it.badge);
            let invert = selected && strong && badge.is_some_and(|b| b.filled);
            let (bpal, bfilled) = if invert {
                (&inverted, false)
            } else {
                (pal, badge.is_some_and(|b| b.filled))
            };
            if labels {
                let x = cx + size / 2.0 + 12.0;
                let mut right = row.right() - 10.0;
                let count_size = look.count_text.unwrap_or(look.text - 1.5);
                if let Some(b) = badge {
                    if let (true, Some(h)) = (b.filled, look.pill_h) {
                        let text = mdshared_app::fmt::count(b.count);
                        let w = (p.measure(Face::Semibold, count_size, &text) + 12.0)
                            .max(h)
                            .round();
                        let pill =
                            Rect::new(row.right() - 12.0 - w, (row.cy() - h / 2.0).round(), w, h);
                        let ink = if bfilled {
                            p.rbox(pill, h / 2.0, bpal.accent);
                            bpal.on_accent
                        } else {
                            p.frame(pill, h / 2.0, bpal.field, bpal.line);
                            bpal.text
                        };
                        p.text_center(Face::Semibold, count_size, pill, &text, ink);
                        right = pill.x - 8.0;
                    } else if b.filled || look.count_pill {
                        let size = BadgeSize::Normal;
                        let count = Pill::Count(b.count);
                        let w = badge_width_sized(p, count, size);
                        let pill =
                            Rect::new(right - w, row.cy() - size.height() / 2.0, w, size.height());
                        draw_badge_sized(p, bpal, pill, count, bfilled, size);
                        right = pill.x - 8.0;
                    } else {
                        // The mockup's muted count: plain text whose right edge is on the
                        // row's padding, so counts of any width end on one line.
                        let text = mdshared_app::fmt::count(b.count);
                        let w = p.measure(Face::Ui, count_size, &text);
                        let tone = if selected && strong {
                            ink
                        } else {
                            lifted(pal.muted, pal.text, grounds, look.muted_floor)
                        };
                        let edge = row.right() - 12.0;
                        p.text(
                            Face::Ui,
                            count_size,
                            edge - w,
                            row.cy(),
                            &text,
                            tone,
                            w + 2.0,
                        );
                        right = edge - w - 8.0;
                    }
                }
                if let Some(label) = self.label_of(id) {
                    p.text(
                        face,
                        look.text,
                        x,
                        row.cy(),
                        label,
                        colour,
                        (right - x).max(0.0),
                    );
                }
            } else if let Some(b) = badge.filter(|_| look.collapsed_badges) {
                let size = BadgeSize::Small;
                let count = Pill::Count(b.count);
                let icon = Rect::new(
                    cx - look.icon / 2.0,
                    row.cy() - look.icon / 2.0,
                    look.icon,
                    look.icon,
                );
                let w = badge_width_sized(p, count, size);
                draw_badge_sized(p, bpal, badge_corner(icon, w, size), count, bfilled, size);
            }
            if self.focused == Some(id) {
                draw_ring(p, pal, row, look.radius);
            }
        }
        p.restore(clip);
    }

    /// The accessibility nodes of the rail, added to `tree`: a tab list called `label` (author
    /// id `author`, which must differ between rails) with one tab for each item, each named with
    /// its count when it has one ("Programs, 27"), selected for the selected item, in the order
    /// the rows are laid out, with the bounds [`Self::layout`] gives. The collapse row, if there
    /// is one, is a button beside the list, not a tab, named by what it will do and expanded
    /// (`aria-expanded`) while the rail is. Add the ids that come back to the parent's children.
    ///
    /// A tab's id is `a11y::item_id(a11y::id(author), id as usize)` for the item's `id`, and the
    /// collapse button's is `a11y::id("{author}.collapse")`; [`Self::a11y_node`] and
    /// [`Self::a11y_row`] map one to the other. [`RailNodes::focus`] is the node of
    /// [`Self::focused`], to give `Tree::end`.
    #[cfg(feature = "a11y")]
    pub fn a11y(
        &self,
        tree: &mut crate::a11y::Tree,
        label: &str,
        author: &str,
        area: Rect,
        look: &Look,
    ) -> RailNodes {
        use crate::a11y;
        let rects = self.layout(area, look);
        let list_id = a11y::id(author);
        let mut ids = Vec::with_capacity(self.items.len());
        for (k, it) in self.items.iter().enumerate() {
            let name = match it.badge {
                Some(b) => format!("{}, {}", it.label, mdshared_app::fmt::count(b.count)),
                None => it.label.clone(),
            };
            let key = format!("{author}.{}", it.id);
            let tab_id = a11y::item_id(list_id, it.id as usize);
            let node = a11y::tab(&name, &key, rects[k], self.selected == Some(it.id), k);
            tree.add(tab_id, node);
            ids.push(tab_id);
        }
        let mut bounds = rects.iter().take(self.items.len()).copied();
        let first = bounds.next();
        let list_area = bounds.fold(first.unwrap_or_default(), |a, r| {
            let (x, y) = (a.x.min(r.x), a.y.min(r.y));
            Rect::new(
                x,
                y,
                a.right().max(r.right()) - x,
                a.bottom().max(r.bottom()) - y,
            )
        });
        tree.add(list_id, a11y::tab_list(label, author, list_area, ids));
        let collapse = self.label_of(COLLAPSE).map(|name| {
            let key = format!("{author}.collapse");
            let node_id = a11y::id(&key);
            let mut node = a11y::button(name, &key, rects[self.items.len()], false);
            node.set_expanded(!self.collapsed);
            tree.add(node_id, node);
            node_id
        });
        RailNodes {
            list: list_id,
            collapse,
            focus: self.focused.and_then(|f| self.a11y_node(author, f)),
        }
    }

    /// The node of the row `id` (an item's id, or [`COLLAPSE`]) in the tree [`Self::a11y`]
    /// builds for `author`, or `None` for an id that is not a row's.
    #[cfg(feature = "a11y")]
    pub fn a11y_node(&self, author: &str, id: u32) -> Option<accesskit::NodeId> {
        use crate::a11y;
        if id == COLLAPSE {
            self.collapse.as_ref()?;
            return Some(a11y::id(&format!("{author}.collapse")));
        }
        self.index_of(id)?;
        Some(a11y::item_id(a11y::id(author), id as usize))
    }

    /// The row a node of [`Self::a11y`]'s tree for `author` stands for (an item's id, or
    /// [`COLLAPSE`]): where an action of a screen reader (click, focus) is sent. `None` for a
    /// node that is not a row's.
    #[cfg(feature = "a11y")]
    pub fn a11y_row(&self, author: &str, node: accesskit::NodeId) -> Option<u32> {
        (0..self.rows())
            .filter_map(|k| self.id_at(k))
            .find(|&id| self.a11y_node(author, id) == Some(node))
    }
}

/// The nodes [`Rail::a11y`] added: the caller names both in its parent's children.
#[cfg(feature = "a11y")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RailNodes {
    /// The tab list.
    pub list: accesskit::NodeId,
    /// The collapse row's button, when the rail has one.
    pub collapse: Option<accesskit::NodeId>,
    /// The node of the row the keyboard is on ([`Rail::focused`]): a tab or the collapse
    /// button. `None` while the rail does not have the keyboard; pass it to `Tree::end` when
    /// it is `Some`.
    pub focus: Option<accesskit::NodeId>,
}

#[cfg(test)]
#[path = "rail_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rail_looks_tests.rs"]
mod looks_tests;

#[cfg(test)]
#[path = "rail_draw_rows_tests.rs"]
mod draw_rows_tests;
