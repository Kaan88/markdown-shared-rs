//! An InfoBar in WinUI's sense: a tinted card that says something at one of four severities,
//! with a semibold title, a message that wraps, up to two action buttons (more, of chosen kinds,
//! opt in) and a close button.
//! Several of them stack one under the other inside any rectangle, so they can sit in a page as
//! well as across the top of a window.
//!
//! The model ([`InfoBar`]) holds only what the bar says; it reads no clock and calls nothing.
//! The caller owns the events: it passes the pointer's position to [`InfoBar::hit`], and the
//! hit under the pointer to [`draw_infobar`] as its hover state, then acts on the hit itself.
//! A caller that also tracks a held press or the keyboard passes all three to
//! [`draw_infobar_with`] in a [`Look`]. To move the keyboard through a bar's buttons, and to
//! know where each one is, it asks [`InfoBar::parts`] for their rectangles, which come from the
//! same layout that drawing and hits use. The height depends on the width because the message
//! wraps, so it is asked for with [`InfoBar::height`] and the same painter that draws.
//!
//! Opt in, for a bar that needs more (Barbican's invitation and blocked-images bars):
//! [`InfoBar::action_with`] gives each action its [`ActionKind`] and allows up to
//! [`MAX_KIND_ACTIONS`], wrapping them into rows, the [`ActionKind::Accent`] one being the
//! bar's primary action and the others quiet; [`InfoBar::inline_actions`] puts them on the
//! title row of a one-line bar when they fit, and on a bottom row at the right for any other;
//! [`InfoBar::side_actions`] puts them in a column at the right beside a bar's text of any
//! length, centred on it, when the text keeps its room and the bar gets no taller, and on that
//! bottom row otherwise;
//! [`InfoBar::overflow_after`] keeps the first few as buttons and puts the rest behind a "..."
//! button, which the caller opens as the menu of [`InfoBar::overflow_menu`] (a choice is the
//! same id a button reports); [`InfoBar::meta`] adds a muted line and [`InfoBar::slot`] a band
//! the caller draws in (chips). A bar that uses none of them lays out and draws as before.
//! [`InfoBar::set_action_enabled`] can also leave an action visible while it is unavailable.
//! Not here for those either: chips themselves (the caller's, in the slot), and actions that
//! shrink or turn into an overflow on their own when the bar is narrow (the caller says where).
//!
//! Deliberately not here: the pointer or keyboard state (the caller keeps it, and decides the
//! order focus moves in), dismissing a bar or storing a list of bars (the caller owns both),
//! motion (there is none, so an idle window stays idle), and the accessibility tree. The `a11y`
//! module has no info bar builder yet: there a bar is a group or a status whose name is its
//! title and message, and each action and the close button is a button, and the model here
//! carries everything that tree needs.
//!
//! Also not here: telling a high-contrast palette by its colours. A [`Palette`] has no field
//! that says it is high contrast, so the caller says so in [`Look::high_contrast`] (or to
//! [`severity_colors_in`]); the system's contrast theme
//! ([`crate::tokens::Tokens::from_system_colors`], what `Tokens::from_system` gives under
//! Windows high contrast) needs that flag. Without it only
//! [`crate::tokens::HIGH_CONTRAST_LIGHT`] and [`crate::tokens::HIGH_CONTRAST_DARK`] themselves,
//! recognised by identity, get the high-contrast colours.
//!
//! The action buttons are drawn by [`crate::notice::bar_button`], the one the bars across the
//! top of the page use, and the focus ring by [`crate::focus::draw_ring`], as for the other
//! widgets. The per-severity colours are defined once, in [`severity_colors`], for light, dark
//! and the two high-contrast palettes.

use std::collections::BTreeSet;

use crate::controls::button;
use crate::focus::draw_ring;
use crate::gfx::{Face, Painter, Rect, Rgb, mix, rgb};
use crate::glyph;
use crate::menu::{Item as MenuItem, Menu};
use crate::notice::{BAR_BUTTON_TEXT, bar_button, bar_button_w};
use crate::theme::Palette;
use crate::tokens::{HIGH_CONTRAST_DARK, HIGH_CONTRAST_LIGHT};

/// The most action buttons a bar carries; [`InfoBar::action`] ignores any past this.
pub const MAX_ACTIONS: usize = 2;
/// The most action buttons a bar carries when they are added with
/// [`InfoBar::action_with`], which ignores any past this.
pub const MAX_KIND_ACTIONS: usize = 6;
/// The size of the meta line's text ([`InfoBar::meta`]).
pub const META_TEXT: f32 = 12.0;
/// The height of the meta line.
pub const META_H: f32 = 16.0;
/// The least width the title and message keep beside actions on the title row
/// ([`InfoBar::inline_actions`]); with less, the actions go below.
pub const MIN_INLINE_TEXT: f32 = 160.0;
/// The tallest slot a bar reserves ([`InfoBar::slot`]).
pub const MAX_SLOT: f32 = 400.0;
/// The padding inside a bar, at every side.
pub const PAD: f32 = 12.0;
/// The gap between the message and the row of action buttons, between two of them, between
/// two rows of them, and above a slot.
pub const GAP: f32 = 8.0;
/// The gap [`stack_layout`] leaves between one bar and the next.
pub const STACK_GAP: f32 = 8.0;
/// The square the severity's glyph is drawn in.
pub const ICON: f32 = 16.0;
/// The close button's square, as in the bars of [`crate::notice`].
pub const CLOSE_SIZE: f32 = 24.0;
/// The height of an action button, as [`bar_button`] draws it.
pub const ACTION_H: f32 = 24.0;

/// The id [`Hit::Action`] carries for the "..." button of a bar that asked for
/// [`InfoBar::overflow_after`], in [`Parts::actions`] too. The button is told from the caller's
/// actions by its place in the layout, not by this id: an action of the caller with the id
/// `u32::MAX` is drawn and hit as any other (only the answer of [`InfoBar::hit`] is then the
/// same number as the "..." button's). When a bar has an overflow button, querying this id
/// with [`InfoBar::action_enabled`] or [`InfoBar::action_rect`] refers to the overflow button.
pub const OVERFLOW_ID: u32 = u32::MAX;
/// The width of the "..." button ([`InfoBar::overflow_after`]); its height is [`ACTION_H`].
pub const OVERFLOW_W: f32 = 30.0;

/// An error's glyph and frame ink on a dark palette that is not high contrast: WinUI's
/// critical foreground, about 7:1 on the dark page and 6:1 on the error card.
pub const DARK_ERROR_INK: Rgb = rgb(0xff99a4);

/// The title's face size, and the line it gets.
const TITLE_TEXT: f32 = 13.0;
const TITLE_H: f32 = 18.0;
/// The gap between the title's line and the message below it.
const TITLE_GAP: f32 = 2.0;
/// The message's face size.
const MESSAGE_TEXT: f32 = 12.5;
/// The corners of the card.
const RADIUS: f32 = 6.0;
/// The corners of an action button (as [`bar_button`] draws it) and of the close button's
/// square.
const BUTTON_RADIUS: f32 = 5.0;
/// How far the close button's square leans from the card's fill towards the text colour, under
/// the pointer and under the pointer while pressed (the lifts [`bar_button`] uses).
const CLOSE_HOVER: f32 = 0.10;
const CLOSE_PRESS: f32 = 0.16;

/// How serious a bar's news is. Each severity has a glyph and a colour of its own; the glyph
/// carries the meaning where colour does not (a high-contrast scheme).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Severity {
    /// Neutral news.
    Info,
    /// Something worked.
    Success,
    /// Something needs attention but did not fail.
    Warning,
    /// Something failed.
    Error,
}

impl Severity {
    /// The glyph [`crate::glyph`] draws for this severity: a circle with an i, a tick, a
    /// triangle with an exclamation mark, or a cross.
    pub fn glyph(self) -> &'static str {
        match self {
            Severity::Info => glyph::INFO,
            Severity::Success => glyph::CHECK,
            Severity::Warning => glyph::WARN,
            Severity::Error => glyph::CLOSE,
        }
    }
}

/// One of a bar's action buttons: the caller's id, given back in [`Hit::Action`], and the label
/// drawn on the button.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Action {
    /// The caller's id, given back in [`Hit::Action`].
    pub id: u32,
    /// The text on the button.
    pub label: String,
}

impl Action {
    /// An action with `id` and `label`; the id is the caller's and comes back in a hit.
    pub fn new(id: u32, label: impl Into<String>) -> Action {
        Action {
            id,
            label: label.into(),
        }
    }
}

/// How an action added with [`InfoBar::action_with`] is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[non_exhaustive]
pub enum ActionKind {
    /// Filled with the accent: the first action of a bar made with [`InfoBar::action`].
    Accent,
    /// A quiet button, a little darker or lighter than the bar: the second action of a bar
    /// made with [`InfoBar::action`].
    Secondary,
    /// No fill until the pointer is over it, the text alone on the card.
    Subtle,
}

/// What a point of a bar belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Hit {
    /// The action with this id.
    Action(u32),
    /// The close button.
    Close,
}

/// Where a bar's interactive controls are in the rectangle it was asked about, from
/// [`InfoBar::parts`]. These are the rectangles [`InfoBar::hit`] answers for.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Parts {
    /// Each enabled action's id and button, in the order they are drawn, left to right.
    pub actions: Vec<(u32, Rect)>,
    /// The close button's square, or `None` when the bar cannot be closed.
    pub close: Option<Rect>,
}

/// How [`draw_infobar_with`] draws a bar's controls just now, from the caller's own state. Each
/// field names the control it applies to, or `None` for none. A hit that is not on the bar (an
/// action id it does not have, or [`Hit::Close`] on a bar that cannot be closed) marks nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    /// The control under the pointer: it is lightened, as [`draw_infobar`] draws it.
    pub hover: Option<Hit>,
    /// The control a held press started on. It is drawn pressed while the pointer is still over
    /// it (`hover` names the same control), and as only hovered or at rest otherwise, as
    /// [`bar_button`] draws a press.
    pub pressed: Option<Hit>,
    /// The control the keyboard is on: the accent ring of [`crate::focus::draw_ring`] is drawn
    /// just outside it.
    pub focused: Option<Hit>,
    /// The palette is a high-contrast one (the host's `Cx::high_contrast`, or
    /// [`crate::platform::system_high_contrast`]), so the bar takes the high-contrast colours
    /// of [`severity_colors_in`]: the page as the fill and the ink as the frame. The system's
    /// own contrast theme ([`crate::tokens::Tokens::from_system_colors`]) needs it; the
    /// toolkit's two high-contrast palettes get those colours without it.
    pub high_contrast: bool,
}

/// An InfoBar's data: its severity, a title, a message, up to [`MAX_ACTIONS`] actions (or
/// [`MAX_KIND_ACTIONS`] with [`InfoBar::action_with`]) and
/// whether it can be closed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct InfoBar {
    severity: Severity,
    title: String,
    message: String,
    actions: Vec<Action>,
    disabled_actions: BTreeSet<u32>,
    closable: bool,
    /// Each action's kind, once one was added with [`InfoBar::action_with`]; empty before, when
    /// the first action is the accent and the second quiet.
    kinds: Vec<ActionKind>,
    /// The actions go on the title row when they fit ([`InfoBar::inline_actions`]).
    inline: bool,
    /// The actions go in a column beside the text when it keeps its room
    /// ([`InfoBar::side_actions`]).
    side: bool,
    /// How many actions show as buttons before the rest go behind a "..." button
    /// ([`InfoBar::overflow_after`]); `None` shows them all.
    overflow: Option<usize>,
    /// A muted line under the message ([`InfoBar::meta`]).
    meta: String,
    /// The height of the caller's slot under the message, in whole logical px
    /// ([`InfoBar::slot`]).
    slot: u32,
    /// The bar's own glyph in place of the severity's ([`InfoBar::icon`]).
    icon: Option<&'static str>,
    /// Where an Info bar's fill comes from ([`InfoBar::info_fill`]).
    info_fill: InfoFill,
}

impl InfoBar {
    /// A closable bar of `severity` with `title` above `message`. Either text may be empty; a
    /// bar with no title starts its message at the top, and one with neither text nor actions is
    /// a card of the smallest height.
    pub fn new(
        severity: Severity,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> InfoBar {
        InfoBar {
            severity,
            title: title.into(),
            message: message.into(),
            actions: Vec::new(),
            disabled_actions: BTreeSet::new(),
            closable: true,
            kinds: Vec::new(),
            inline: false,
            side: false,
            overflow: None,
            meta: String::new(),
            slot: 0,
            icon: None,
            info_fill: InfoFill::Accent,
        }
    }

    /// Chooses where an Information bar's fill comes from: [`InfoFill::Accent`] (the default,
    /// a tint of the palette's accent) or [`InfoFill::Fixed`] (the same blue for every accent).
    /// Only an Info bar on a palette that is not high contrast reads it; the other severities
    /// and the high-contrast colours ignore it. It lives on the bar, not on [`Look`], because
    /// `Look`'s fields are public and an application may build it with a literal: a new field
    /// would stop that compiling.
    pub fn info_fill(mut self, fill: InfoFill) -> InfoBar {
        self.info_fill = fill;
        self
    }

    /// Where this bar's Information fill comes from, as set by [`InfoBar::info_fill`].
    pub fn info_fill_kind(&self) -> InfoFill {
        self.info_fill
    }

    /// Adds an action button with `id` and `label`. It adds nothing once the bar has two actions
    /// of any kind: a bar built this way has room for two. A newly added action enables its id,
    /// including any other action with that id.
    pub fn action(mut self, id: u32, label: impl Into<String>) -> InfoBar {
        if self.actions.len() < MAX_ACTIONS {
            if !self.kinds.is_empty() {
                self.kinds.push(legacy_kind(self.actions.len()));
            }
            self.disabled_actions.remove(&id);
            self.actions.push(Action::new(id, label));
        }
        self
    }

    /// Adds an action button with `id`, `label` and its own `kind`, so that no action is the
    /// accent unless asked. Up to [`MAX_KIND_ACTIONS`]; a call past that adds nothing. Actions
    /// added before with [`InfoBar::action`] keep their look (the first the accent, the second
    /// quiet). Below the text, actions that do not fit across the bar in one row wrap onto more
    /// rows, right-aligned. A newly added action enables its id, including any other action
    /// with that id.
    pub fn action_with(mut self, id: u32, label: impl Into<String>, kind: ActionKind) -> InfoBar {
        if self.actions.len() < MAX_KIND_ACTIONS {
            if self.kinds.is_empty() {
                self.kinds = (0..self.actions.len()).map(legacy_kind).collect();
            }
            self.kinds.push(kind);
            self.disabled_actions.remove(&id);
            self.actions.push(Action::new(id, label));
        }
        self
    }

    /// The kind action `index` is drawn as, or `None` past the last action.
    pub fn action_kind(&self, index: usize) -> Option<ActionKind> {
        (index < self.actions.len())
            .then(|| self.kinds.get(index).copied().unwrap_or(legacy_kind(index)))
    }

    /// Sets whether an existing action can be used. Actions start enabled. A disabled action
    /// keeps its position and size, and draws in the disabled style without hover, press or
    /// focus. Its button rectangle is available through [`Self::action_rect`]. It is left out of
    /// [`Self::parts`] and [`Self::hit`], and any overflow menu item for it is disabled. An unknown
    /// id changes nothing. If actions share an id, this sets them all.
    pub fn set_action_enabled(&mut self, id: u32, enabled: bool) {
        if enabled {
            self.disabled_actions.remove(&id);
        } else if self.actions.iter().any(|a| a.id == id) {
            self.disabled_actions.insert(id);
        }
    }

    /// Whether an action with this id exists and is enabled. Check this before invoking an
    /// action from saved keyboard focus or a held press, since it may have become disabled.
    /// If the bar has an overflow button, [`OVERFLOW_ID`] checks that button, which is enabled
    /// when at least one hidden action is enabled. Otherwise the id checks an app's action.
    pub fn action_enabled(&self, id: u32) -> bool {
        if id == OVERFLOW_ID && !self.overflowed().is_empty() {
            return self.overflow_enabled();
        }
        !self.disabled_actions.contains(&id) && self.actions.iter().any(|a| a.id == id)
    }

    /// Puts the actions on the title row, at the right (left of the close button), only when
    /// the bar is a single line: a title and nothing else (no message, no meta line, no slot),
    /// and the actions leave the title at least [`MIN_INLINE_TEXT`] px and its whole width. Any
    /// other bar, and one too narrow, puts its actions on a bottom row, right-aligned, as a bar
    /// that did not ask does. Off by default.
    pub fn inline_actions(mut self, on: bool) -> InfoBar {
        self.inline = on;
        self
    }

    /// Puts the actions in one row at the right of the bar, beside the title, message and meta
    /// line rather than under them, and centred top to bottom on that text: the message wraps
    /// narrower to make the room. For a bar whose message runs to a few lines (a spam warning, a
    /// blocked-images notice) this keeps the bar short. It applies only while the text keeps at
    /// least [`MIN_INLINE_TEXT`] px and the title its whole width beside the actions, and the
    /// narrowed message does not make the bar taller than the bottom row would; otherwise the
    /// actions go on the bottom row at the right, as for a bar that did not ask.
    /// A bar with a slot ([`InfoBar::slot`]) or no actions is laid out as without it.
    ///
    /// Where [`InfoBar::inline_actions`] also applies (a one-line bar that fits), that is used:
    /// both put the actions at the top right. Off by default; [`InfoBar::actions_inline`] stays
    /// about the title row alone, and [`InfoBar::actions_beside`] says whether this applied.
    pub fn side_actions(mut self, on: bool) -> InfoBar {
        self.side = on;
        self
    }

    /// Shows only the first `n` actions as buttons (at least one) and puts the rest behind a
    /// "..." button after them, [`OVERFLOW_W`] wide, which the caller opens as a menu with
    /// [`InfoBar::overflow_menu`]. Off by default; a bar with `n` actions or fewer has no such
    /// button. While at least one hidden action is enabled, the button is an entry of
    /// [`Parts::actions`] with the id [`OVERFLOW_ID`] and accepts pointer and keyboard input.
    /// With every hidden action disabled, it stays visible in the disabled button style.
    pub fn overflow_after(mut self, n: usize) -> InfoBar {
        self.overflow = Some(n.max(1));
        self
    }

    /// The actions behind the "..." button ([`InfoBar::overflow_after`]), in order: empty when
    /// the bar did not ask or has no more actions than it shows.
    pub fn overflowed(&self) -> &[Action] {
        match self.overflow {
            Some(n) if self.actions.len() > n.max(1) => &self.actions[n.max(1)..],
            _ => &[],
        }
    }

    /// A menu of the hidden actions ([`InfoBar::overflowed`]), hung from the "..." button when
    /// the bar is drawn in `rect`. Returns `None` when no hidden action is enabled. Each item's
    /// id is the action's own, so the menu's choice (`Menu::chosen`, `Menu::click`) is the same id a
    /// button's [`Hit::Action`] reports. The caller shows and routes the menu as any other
    /// ([`crate::popup`]) when [`InfoBar::hit`] answers `Hit::Action(OVERFLOW_ID)`.
    pub fn overflow_menu(&self, p: &mut Painter, rect: Rect) -> Option<Menu<u32>> {
        let hidden = self.overflowed();
        if !self.overflow_enabled() {
            return None;
        }
        let l = self.layout(p, rect);
        let button = l.overflow_button()?.1;
        let items = hidden
            .iter()
            .map(|a| {
                MenuItem::new(a.id, a.label.clone()).enabled(!self.disabled_actions.contains(&a.id))
            })
            .collect();
        Some(Menu::new(items, button.x, button.bottom(), false).around(button))
    }

    fn overflow_enabled(&self) -> bool {
        self.overflowed()
            .iter()
            .any(|a| !self.disabled_actions.contains(&a.id))
    }

    /// A line of muted text under the message (who sent an invitation, when, where), one line
    /// cut with an ellipsis. Empty, the default, is no line.
    pub fn meta(mut self, text: impl Into<String>) -> InfoBar {
        self.meta = text.into();
        self
    }

    /// Reserves a band `height` logical px high under the message and the meta line, as wide as
    /// the text, for the caller to draw in (a row of chips): [`InfoBar::slot_rect`] says where.
    /// Rounded to whole px and held to 0..=[`MAX_SLOT`]; a number that is not finite is 0, no
    /// slot.
    pub fn slot(mut self, height: f32) -> InfoBar {
        self.slot = if height.is_finite() {
            height.round().clamp(0.0, MAX_SLOT) as u32
        } else {
            0
        };
        self
    }

    /// Draws `glyph` (an icon path in [`crate::glyph`]'s form, such as `glyph::GLOBE` or
    /// the application's own paper clip or spelling mark) in
    /// place of the severity's own glyph, in the severity's ink and place. An empty path puts
    /// the severity's glyph back. The severity still chooses the colours.
    pub fn icon(mut self, glyph: &'static str) -> InfoBar {
        self.icon = (!glyph.is_empty()).then_some(glyph);
        self
    }

    /// The glyph the bar draws: its own ([`InfoBar::icon`]) or its severity's.
    pub fn glyph(&self) -> &'static str {
        self.icon.unwrap_or(self.severity.glyph())
    }

    /// The meta line's text, empty for none.
    pub fn meta_text(&self) -> &str {
        &self.meta
    }

    /// Where the caller's slot ([`InfoBar::slot`]) is when the bar is drawn in `rect`, or
    /// `None` when the bar has none. [`draw_infobar`] draws nothing there but the card.
    pub fn slot_rect(&self, p: &mut Painter, rect: Rect) -> Option<Rect> {
        self.layout(p, rect).slot
    }

    /// Whether the actions are on the title row when the bar is drawn in `rect`
    /// ([`InfoBar::inline_actions`]): false for a bar that did not ask, has no actions, or
    /// where they do not fit.
    pub fn actions_inline(&self, p: &mut Painter, rect: Rect) -> bool {
        self.layout(p, rect).inline
    }

    /// Whether the actions are in the column beside the text when the bar is drawn in `rect`
    /// ([`InfoBar::side_actions`]): false for a bar that did not ask, has no actions or a slot,
    /// is too narrow, or has them on the title row ([`InfoBar::actions_inline`]).
    pub fn actions_beside(&self, p: &mut Painter, rect: Rect) -> bool {
        self.layout(p, rect).side
    }

    /// Sets whether the bar has a close button. It has one unless this says otherwise.
    pub fn closable(mut self, on: bool) -> InfoBar {
        self.closable = on;
        self
    }

    /// The bar's severity.
    pub fn severity(&self) -> Severity {
        self.severity
    }

    /// The title drawn above the message.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// The message, wrapped to the width the bar is laid out in.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The actions in the order they are drawn, at most [`MAX_ACTIONS`] of them, or
    /// [`MAX_KIND_ACTIONS`] with [`InfoBar::action_with`].
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// Whether the close button is drawn. Its absence also removes [`Hit::Close`].
    pub fn is_closable(&self) -> bool {
        self.closable
    }

    /// The height this bar wants in a rectangle `width` wide, in which its message wraps. It is
    /// never negative; a width that is not a finite number is taken as zero, which makes the
    /// message one word per line.
    pub fn height(&self, p: &mut Painter, width: f32) -> f32 {
        self.layout(p, Rect::new(0.0, 0.0, finite(width), 0.0))
            .height
    }

    /// What the point `(x, y)` of `rect` belongs to, or `None` when it belongs to no control.
    /// The close button is answered first when the two would overlap in a very small rectangle.
    pub fn hit(&self, p: &mut Painter, rect: Rect, x: f32, y: f32) -> Option<Hit> {
        if !rect.contains(x, y) {
            return None;
        }
        let parts = self.parts(p, rect);
        if let Some(close) = parts.close
            && close.contains(x, y)
        {
            return Some(Hit::Close);
        }
        parts
            .actions
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|&(id, _)| Hit::Action(id))
    }

    /// The rectangles of the enabled buttons when the bar is drawn in `rect`. Use them to
    /// move keyboard focus or position another control. Disabled buttons are still drawn in
    /// their own rectangles and are omitted here. If an action and the close button overlap,
    /// [`Self::hit`] gives the point to the close button.
    pub fn parts(&self, p: &mut Painter, rect: Rect) -> Parts {
        let mut l = self.layout(p, rect);
        if !self.disabled_actions.is_empty() {
            let app_count = l.app_buttons().len();
            let overflow_enabled = self.overflow_enabled();
            let mut index = 0;
            l.actions.retain(|&(id, _)| {
                let enabled = if index < app_count {
                    !self.disabled_actions.contains(&id)
                } else {
                    overflow_enabled
                };
                index += 1;
                enabled
            });
        }
        Parts {
            actions: l.actions,
            close: l.close,
        }
    }

    /// The button's layout rectangle in logical pixels when the bar is drawn in `rect`, even
    /// while the button is disabled. Like [`Self::parts`], this rectangle is not clipped: if
    /// the bar is shorter than its buttons, it can extend outside `rect`, where nothing is
    /// drawn. Intersect it with `rect` when the visible area is needed.
    ///
    /// Returns `None` if the id has no button on the bar, including
    /// when it belongs only to actions in the overflow menu. When visible actions share an id,
    /// this gives the first button in layout order.
    ///
    /// As with [`Self::action_enabled`], [`OVERFLOW_ID`] refers to the "..." button when present.
    /// A bar without that button looks up the id as an ordinary action id.
    pub fn action_rect(&self, p: &mut Painter, rect: Rect, id: u32) -> Option<Rect> {
        let layout = self.layout(p, rect);
        if id == OVERFLOW_ID
            && let Some(&(_, button)) = layout.overflow_button()
        {
            return Some(button);
        }
        layout
            .app_buttons()
            .iter()
            .find_map(|&(action_id, button)| (action_id == id).then_some(button))
    }

    fn layout(&self, p: &mut Painter, rect: Rect) -> Layout {
        let l = self.layout_with(p, rect, self.side);
        if l.side {
            // The column only where it does not make the bar taller than the bottom row would.
            let below = self.layout_with(p, rect, false);
            if below.height < l.height {
                return below;
            }
        }
        l
    }

    /// The layout, with the actions beside the text when `side` and they fit there.
    fn layout_with(&self, p: &mut Painter, rect: Rect, side: bool) -> Layout {
        let close = self.closable.then(|| {
            Rect::new(
                rect.right() - PAD - CLOSE_SIZE,
                rect.y + PAD,
                CLOSE_SIZE,
                CLOSE_SIZE,
            )
        });
        let reserved = if close.is_some() {
            CLOSE_SIZE + 4.0
        } else {
            0.0
        };
        let text_x = rect.x + PAD + ICON + GAP;
        let full_w = (rect.right() - PAD - reserved - text_x).max(0.0);
        // The buttons: the actions shown, and the "..." button after them when some are hidden.
        let shown = match self.overflow {
            Some(n) => n.max(1).min(self.actions.len()),
            None => self.actions.len(),
        };
        let mut buttons: Vec<(u32, f32)> = self.actions[..shown]
            .iter()
            .map(|a| (a.id, bar_button_w(p, &a.label)))
            .collect();
        if shown < self.actions.len() {
            buttons.push((OVERFLOW_ID, OVERFLOW_W));
        }
        let widths: Vec<f32> = buttons.iter().map(|b| b.1).collect();
        let total = widths.iter().sum::<f32>() + GAP * widths.len().saturating_sub(1) as f32;
        // On the title row when asked, there are actions, the bar is one line (a title and no
        // message, meta line or slot), and the title keeps its room.
        let inline_w = full_w - total - GAP;
        let inline = self.inline
            && !buttons.is_empty()
            && self.message.is_empty()
            && self.meta.is_empty()
            && self.slot == 0
            && inline_w >= MIN_INLINE_TEXT
            && inline_w >= p.measure(Face::Semibold, TITLE_TEXT, &self.title);
        // Beside the text when asked, there are actions and no slot, and the title and the
        // narrowed text keep their room. The title row wins where it applies.
        let side = !inline
            && side
            && !buttons.is_empty()
            && self.slot == 0
            && inline_w >= MIN_INLINE_TEXT
            && inline_w >= p.measure(Face::Semibold, TITLE_TEXT, &self.title);
        let text_w = if inline || side { inline_w } else { full_w };
        let title_h = if self.title.is_empty() { 0.0 } else { TITLE_H };
        let title = Rect::new(text_x, rect.y + PAD, text_w, title_h);
        let message_top = rect.y + PAD + title_h + if title_h > 0.0 { TITLE_GAP } else { 0.0 };
        let message_h = p.paragraph_height(Face::Ui, MESSAGE_TEXT, text_w, &self.message);
        let message = Rect::new(text_x, message_top, text_w, message_h);
        let mut text_bottom = message_top + message_h;
        let meta = (!self.meta.is_empty()).then(|| {
            let r = Rect::new(text_x, text_bottom + TITLE_GAP, text_w, META_H);
            text_bottom = r.bottom();
            r
        });
        let slot = (self.slot > 0).then(|| {
            let r = Rect::new(text_x, text_bottom + GAP, text_w, self.slot as f32);
            text_bottom = r.bottom();
            r
        });
        let mut actions = Vec::with_capacity(buttons.len());
        let content = if inline {
            // Right-aligned before the close button, level with it.
            let mut x = text_x + text_w + GAP;
            for &(id, w) in &buttons {
                actions.push((id, Rect::new(x, rect.y + PAD, w, ACTION_H)));
                x += w + GAP;
            }
            (text_bottom - rect.y).max(PAD + ACTION_H)
        } else if side {
            // One row before the close button, centred on the text block, never above the
            // padding.
            let text_h = text_bottom - (rect.y + PAD);
            let y = rect.y + PAD + ((text_h - ACTION_H) / 2.0).max(0.0);
            let mut x = text_x + text_w + GAP;
            for &(id, w) in &buttons {
                actions.push((id, Rect::new(x, y, w, ACTION_H)));
                x += w + GAP;
            }
            (text_bottom - rect.y).max(PAD + ACTION_H)
        } else {
            let mut actions_top = text_bottom + if buttons.is_empty() { 0.0 } else { GAP };
            if close.is_some() {
                // The actions are right-aligned under the close button; under a short title and
                // message they would reach up into it.
                actions_top = actions_top.max(rect.y + PAD + CLOSE_SIZE + GAP);
            }
            // Rows of actions, right-aligned, as many as fit across the bar in each (at least
            // one). Actions from `action` alone stay in the one row they always had.
            let room = (rect.w - 2.0 * PAD).max(0.0);
            let mut rows: Vec<(usize, usize, f32)> = Vec::new();
            let mut first = 0;
            while first < widths.len() {
                let (mut end, mut w) = (first + 1, widths[first]);
                if self.kinds.is_empty() {
                    (end, w) = (widths.len(), total);
                }
                while end < widths.len() && w + GAP + widths[end] <= room {
                    w += GAP + widths[end];
                    end += 1;
                }
                rows.push((first, end, w));
                first = end;
            }
            let mut y = actions_top;
            for (n, &(from, to, w)) in rows.iter().enumerate() {
                if n > 0 {
                    y += ACTION_H + GAP;
                }
                let mut x = (rect.right() - PAD - w).max(rect.x + PAD);
                for &(id, w) in &buttons[from..to] {
                    actions.push((id, Rect::new(x, y, w, ACTION_H)));
                    x += w + GAP;
                }
            }
            // From the top edge: the padding, the title's line and the message, then the actions.
            if buttons.is_empty() {
                text_bottom - rect.y
            } else {
                (y - rect.y) + ACTION_H
            }
        };
        // A close button is the tallest thing a short bar may otherwise be too short for.
        let lowest = content.max(PAD + if self.closable { CLOSE_SIZE } else { 0.0 });
        Layout {
            height: lowest + PAD,
            icon: Rect::new(
                rect.x + PAD,
                rect.y + PAD + (TITLE_H - ICON) / 2.0,
                ICON,
                ICON,
            ),
            title,
            message,
            meta,
            slot,
            inline,
            side,
            actions,
            has_overflow: shown < self.actions.len(),
            close,
        }
    }
}

/// The kind of action `index` of a bar whose actions came from [`InfoBar::action`]: the first
/// the accent, the rest quiet.
fn legacy_kind(index: usize) -> ActionKind {
    if index == 0 {
        ActionKind::Accent
    } else {
        ActionKind::Secondary
    }
}

/// Everything [`draw_infobar`] places, computed once. The height is the bar's own, from its
/// top edge to its bottom edge; every other rectangle is in the frame it was laid out in.
struct Layout {
    height: f32,
    icon: Rect,
    title: Rect,
    message: Rect,
    /// The meta line, when the bar has one.
    meta: Option<Rect>,
    /// The caller's slot, when the bar has one.
    slot: Option<Rect>,
    /// The actions are on the title row.
    inline: bool,
    /// The actions are in the column beside the text.
    side: bool,
    actions: Vec<(u32, Rect)>,
    /// The last entry of `actions` is the synthetic "..." button, not an action of the app.
    /// Found by this flag and never by its id, so an app's own action with the id
    /// [`OVERFLOW_ID`] is an ordinary button.
    has_overflow: bool,
    close: Option<Rect>,
}

impl Layout {
    /// The synthetic "..." button, when the bar has one.
    fn overflow_button(&self) -> Option<&(u32, Rect)> {
        if self.has_overflow {
            self.actions.last()
        } else {
            None
        }
    }

    /// The buttons of the app's own actions: all but the synthetic one.
    fn app_buttons(&self) -> &[(u32, Rect)] {
        let n = self.actions.len() - usize::from(self.has_overflow);
        &self.actions[..n]
    }
}

/// `v` when it is a finite number, and zero otherwise.
fn finite(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// Where an Information fill comes from, for [`InfoBar::info_fill`],
/// [`severity_colors_with`] and [`crate::controls::display::StatusBadge::info_fill`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
#[non_exhaustive]
pub enum InfoFill {
    /// A tint of the palette's accent, so border, glyph and fill share one hue
    /// ([`severity_colors`]'s own behaviour).
    #[default]
    Accent,
    /// The blue `#EEF5FC` (light) or `#1B2A33` (dark) whatever the accent is; the border is
    /// the fill mixed 45% towards the original ink. An Info bar or an Info-tone status badge
    /// uses the accent as its original ink; other badge tones use their own ink.
    Fixed,
}

/// A severity's colours on one palette: `ink` for the glyph and the outline, `fill` for the
/// card behind, and `line` for the one-pixel frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SeverityColors {
    /// The glyph's colour, and the frame's on a high-contrast palette.
    pub ink: Rgb,
    /// The colour of the card behind the text.
    pub fill: Rgb,
    /// The colour of the one-pixel frame.
    pub line: Rgb,
}

/// The colours of `severity` on `pal`, in one place for light, dark and the two high-contrast
/// palettes. Info, warning and error take the palette's accent, warn and danger inks, so an
/// application's own accent reaches them. Success has no palette entry, and the fills and
/// the frame are this module's own (an Info fill is a tint of the accent, [`info_fill`]): they are light or dark by the palette's flag, and the high
/// contrast palettes (recognised by identity with [`HIGH_CONTRAST_LIGHT`] and
/// [`HIGH_CONTRAST_DARK`]) keep the page as the fill and the ink as the frame. A palette built
/// from one of those two, for example with another accent, is not recognised: see the module's
/// "Also not here".
pub fn severity_colors(severity: Severity, pal: &Palette) -> SeverityColors {
    severity_colors_in(severity, pal, false)
}

/// [`severity_colors`], told by the caller whether `pal` is a high-contrast palette. A
/// [`Palette`] has no field that says so, and the system's contrast theme
/// ([`crate::tokens::Tokens::from_system_colors`]) is not one of the toolkit's two, so a window
/// that follows the system passes its own flag here. `high_contrast` false still recognises
/// [`HIGH_CONTRAST_LIGHT`] and [`HIGH_CONTRAST_DARK`] by identity.
///
/// On a dark palette that is not high contrast, an error's ink is [`DARK_ERROR_INK`], as in
/// WinUI: the palette's `danger` is the close button's hover fill and reads at less than 3:1 as
/// a glyph or a frame on the dark surfaces.
pub fn severity_colors_in(
    severity: Severity,
    pal: &Palette,
    high_contrast: bool,
) -> SeverityColors {
    severity_colors_with(severity, pal, high_contrast, InfoFill::Accent)
}

/// [`severity_colors_in`] with the choice of where an Information fill comes from. With
/// [`InfoFill::Accent`] it is [`severity_colors_in`], byte for byte. With [`InfoFill::Fixed`]
/// an Info fill on a light or dark palette is `#EEF5FC` or `#1B2A33` for any accent. The high
/// contrast colours (the page as the fill) are kept as they are, and so are the other
/// severities.
pub fn severity_colors_with(
    severity: Severity,
    pal: &Palette,
    high_contrast: bool,
    info: InfoFill,
) -> SeverityColors {
    use Severity::*;
    let fixed = info == InfoFill::Fixed;
    let high_contrast = high_contrast || *pal == HIGH_CONTRAST_LIGHT || *pal == HIGH_CONTRAST_DARK;
    let ink = match severity {
        Info => pal.accent,
        Warning => pal.warn,
        Error if pal.dark && !high_contrast => DARK_ERROR_INK,
        Error => pal.danger,
        Success if high_contrast && pal.dark => rgb(0x7ee787),
        Success if high_contrast => rgb(0x006400),
        Success if pal.dark => rgb(0x6ccb5f),
        Success => rgb(0x0f7b0f),
    };
    let fill = if high_contrast {
        pal.page
    } else if pal.dark {
        match severity {
            Info if fixed => rgb(0x1b2a33),
            Info => info_fill(pal.accent, rgb(0x1b2a33), pal_default_accent(true), 0.12),
            Success => rgb(0x1d2b1d),
            Warning => rgb(0x332a1c),
            Error => rgb(0x34201e),
        }
    } else {
        match severity {
            Info if fixed => rgb(0xeef5fc),
            Info => info_fill(pal.accent, rgb(0xeef5fc), pal_default_accent(false), 0.10),
            Success => rgb(0xeffaef),
            Warning => rgb(0xfff7e6),
            Error => rgb(0xfdf1f0),
        }
    };
    let line = if high_contrast {
        ink
    } else {
        mix(fill, ink, 0.45)
    };
    SeverityColors { ink, fill, line }
}

/// The accent of the toolkit's own palette, [`crate::theme::DARK`] or [`crate::theme::LIGHT`]:
/// the one the Info fill below was drawn for.
fn pal_default_accent(dark: bool) -> Rgb {
    if dark {
        crate::theme::DARK.accent
    } else {
        crate::theme::LIGHT.accent
    }
}

/// An Info bar's fill for `accent`: the toolkit's blue tint `base` moved by `t` of the way the
/// accent is from the default accent `from`, so the fill is a tint of the accent's own hue. The
/// border and glyph are the accent, so all three are one family (a terracotta accent no longer
/// sits on a pale blue fill). For the default accent the shift is nothing and the fill is
/// exactly `base`.
fn info_fill(accent: Rgb, base: Rgb, from: Rgb, t: f32) -> Rgb {
    let ch = |i: usize| {
        (base[i] as f32 + t * (accent[i] as f32 - from[i] as f32))
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [ch(0), ch(1), ch(2)]
}

/// Draws `bar` in `rect`, which is usually one of [`stack_layout`]'s rectangles. `hover` is the
/// hit the pointer is over, from [`InfoBar::hit`], or `None`. Nothing is recorded: the caller
/// asks [`InfoBar::hit`] for its own hits.
///
/// The card is filled and framed in the severity's colours, the glyph is drawn at the left, the
/// title in the semibold face, the message wrapped below it and the actions right-aligned under
/// it; the first action is filled with the accent and the second is quiet. A bar that opted in
/// draws its actions by their [`ActionKind`], on the title row when [`InfoBar::inline_actions`]
/// fits them, and its meta line in the muted colour under the message. With `closable`, a
/// cross sits at the top right and takes the close hover. Everything is clipped to `rect`, so a
/// bar squeezed shorter than its content loses the bottom rather than drawing over what is
/// below it.
///
/// It is [`draw_infobar_with`] with only the hover set: no press and no focus ring.
pub fn draw_infobar(p: &mut Painter, pal: &Palette, rect: Rect, bar: &InfoBar, hover: Option<Hit>) {
    draw_infobar_with(
        p,
        pal,
        rect,
        bar,
        Look {
            hover,
            ..Look::default()
        },
    );
}

/// Draws `bar` in `rect` as [`draw_infobar`] does, with the hover, the press and the keyboard
/// focus of `look`, and changes nothing.
///
/// A pressed action is drawn as [`bar_button`] draws a press, and the pressed close button's
/// square leans further towards the text colour than its hover does; either shows only while
/// the pointer is still over that control. The focused control gets the accent ring of
/// [`crate::focus::draw_ring`] just outside its rectangle (the button, or the close button's
/// square), hovered or not. The ring lies in the card's padding, so the clip to `rect` cuts it
/// only when the bar is squeezed shorter than its content.
pub fn draw_infobar_with(p: &mut Painter, pal: &Palette, rect: Rect, bar: &InfoBar, look: Look) {
    let colors = severity_colors_with(bar.severity, pal, look.high_contrast, bar.info_fill);
    let l = bar.layout(p, rect);
    let clip = p.clip(rect);
    p.frame(rect, RADIUS, colors.fill, colors.line);
    p.icon(bar.glyph(), ICON, l.icon.cx(), l.icon.cy(), colors.ink);
    if !bar.title.is_empty() {
        p.text(
            Face::Semibold,
            TITLE_TEXT,
            l.title.x,
            l.title.cy(),
            &bar.title,
            pal.text,
            l.title.w,
        );
    }
    if !bar.message.is_empty() {
        p.paragraph(
            Face::Ui,
            MESSAGE_TEXT,
            l.message.x,
            l.message.y,
            l.message.w,
            &bar.message,
            pal.text,
        );
    }
    if let Some(meta) = l.meta {
        p.text(
            Face::Ui,
            META_TEXT,
            meta.x,
            meta.cy(),
            &bar.meta,
            pal.muted,
            meta.w,
        );
    }
    let disabled = button::Look {
        disabled: true,
        ..button::Look::default()
    };
    for (k, (action, (_, button))) in bar.actions.iter().zip(l.app_buttons()).enumerate() {
        if bar.disabled_actions.contains(&action.id) {
            if let (Some(_), ink) =
                button::draw_box(p, pal, *button, button::Kind::Secondary, disabled)
            {
                p.text_center(Face::Ui, BAR_BUTTON_TEXT, *button, &action.label, ink);
            }
            continue;
        }
        let id = Some(Hit::Action(action.id));
        if look.focused == id {
            draw_ring(p, pal, *button, BUTTON_RADIUS);
        }
        let (hovered, pressed) = (look.hover == id, look.pressed == id);
        match bar.action_kind(k) {
            Some(ActionKind::Subtle) => {
                if hovered {
                    let lift = if pressed { CLOSE_PRESS } else { CLOSE_HOVER };
                    p.rbox(*button, BUTTON_RADIUS, mix(colors.fill, pal.text, lift));
                }
                p.text_center(Face::Ui, BAR_BUTTON_TEXT, *button, &action.label, pal.text);
            }
            kind => {
                bar_button(
                    p,
                    pal,
                    button.x,
                    button.cy(),
                    &action.label,
                    kind == Some(ActionKind::Accent),
                    hovered,
                    pressed,
                );
            }
        }
    }
    if let Some(&(_, button)) = l.overflow_button() {
        let ink = if bar.overflow_enabled() {
            let id = Some(Hit::Action(OVERFLOW_ID));
            if look.focused == id {
                draw_ring(p, pal, button, BUTTON_RADIUS);
            }
            // A quiet button, as `bar_button` draws one, with the dots in place of a label.
            let lift = match (look.hover == id, look.pressed == id) {
                (true, true) => 0.16,
                (true, false) => 0.10,
                _ => 0.05,
            };
            p.rbox(button, BUTTON_RADIUS, mix(pal.bar, pal.text, lift));
            pal.text
        } else {
            let (_, ink) = button::draw_box(p, pal, button, button::Kind::Secondary, disabled);
            ink
        };
        p.icon(glyph::MORE, 16.0, button.cx(), button.cy(), ink);
    }
    if let Some(close) = l.close {
        if look.focused == Some(Hit::Close) {
            draw_ring(p, pal, close, BUTTON_RADIUS);
        }
        if look.hover == Some(Hit::Close) {
            let lift = if look.pressed == Some(Hit::Close) {
                CLOSE_PRESS
            } else {
                CLOSE_HOVER
            };
            p.rbox(close, BUTTON_RADIUS, mix(colors.fill, pal.text, lift));
        }
        p.icon(glyph::CLOSE, 10.0, close.cx(), close.cy(), pal.muted);
    }
    p.restore(clip);
}

/// Places `bars` one under the other, with [`STACK_GAP`] between them, starting at the top left
/// of `area`: the rectangle of each, in the order given. Every bar is as tall as
/// [`InfoBar::height`] says for the area's width; a bar that does not fit in what is left of
/// the area gets the height that is left, and the ones after it get none, so every rectangle
/// stays inside `area` and no two overlap. A width or height that is not a finite number is
/// taken as zero.
pub fn stack_layout(p: &mut Painter, area: Rect, bars: &[InfoBar]) -> Vec<Rect> {
    let x = if area.x.is_finite() { area.x } else { 0.0 };
    let top = if area.y.is_finite() { area.y } else { 0.0 };
    let w = finite(area.w);
    let bottom = top + finite(area.h);
    let mut y = top;
    let mut out = Vec::with_capacity(bars.len());
    for bar in bars {
        let remaining = (bottom - y).max(0.0);
        let h = bar.height(p, w).min(remaining);
        out.push(Rect::new(x, y, w, h));
        y = (y + h + STACK_GAP).min(bottom);
    }
    out
}

#[cfg(test)]
#[path = "infobar_tests.rs"]
mod tests;
