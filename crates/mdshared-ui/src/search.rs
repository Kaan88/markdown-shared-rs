//! The title-row search: a search field in the window's title row with a list of results under
//! it that does not take the window (Purge's TK-23). It is the anchored, non-modal sibling of the
//! command [`palette`](crate::palette): the same ranked, grouped results with their matches in
//! semibold and a footer of keys, but the page stays alive, the field keeps the keyboard, and
//! each result carries actions of its own ("Uninstall...", "Scan leftovers").
//!
//! # Who owns what
//!
//! [`Search`] keeps the field's text (a [`FramedField`], as [`ComboBox`](crate::combo::ComboBox)
//! keeps its text field), the results, their groups, the empty-state text, the footer, which row
//! and which of its actions is current, the scroll, and whether the list is open. The caller owns
//! the [`FieldInput`](crate::textfield::FieldInput) (the caret, the double click, the edit menu),
//! the field's rectangle (given to every call, so a resize needs no telling), the area the list
//! must stay inside (the window), where the keyboard is, **which results exist** and what an
//! action does. Events go in and an [`Outcome`] comes back.
//!
//! # The loop
//!
//! 1. The caller opens the list ([`Search::open`]) when the field is focused or Ctrl+K is
//!    pressed, and calls [`Search::set_results`] with what it ranked for the text
//!    ([`rank`] is a helper over `mdshared_app::fuzzy`; the module ranks nothing itself).
//! 2. A key or a press comes in. [`Outcome::Edited`] means the text changed: rank again and call
//!    `set_results` (the cursor goes back to the first row and the action to 0; the field is
//!    never touched). [`Outcome::Run`] means a result's action was chosen: do it. The list stays
//!    open; call [`Search::close`] if the action should close it.
//! 3. [`Outcome::Closed`] (Escape while the list is open, which also empties the text) and then
//!    [`Outcome::Leave`] (Escape again, with the list closed) are how the keyboard leaves: the
//!    caller moves the focus back to where it was. The module never moves the focus.
//!
//! # The press outside
//!
//! A press that lands neither on the card nor on the field closes the list and comes back
//! [`Outcome::Outside`]. The module does not say what happens to the press: **the caller
//! decides**, per Outcome, and the toolkit's menu rule (the press is used up) is the plain
//! choice. Purge's rule, which is the example to copy: *a press on the empty title row while the
//! list is open closes it and the press is used up (no window drag, no double-click maximise);
//! a press on a button while the list is open closes it and then the button runs.* So Purge
//! closes the list (and clears the text) on `Outside`, then passes the press on only when it
//! lands on a control with an action under it, otherwise it stops. Once the list is closed, a
//! press on the title row beside the field drags the window as usual. A press in the field or
//! in the card never drags: skip the window drag when [`Search::owns`] says the point is the
//! search's. A press on the field is never `Outside`; it is [`Outcome::Focus`] and reaches the
//! [`FieldInput`](crate::textfield::FieldInput), so the caret, the double click and the edit menu
//! work.
//!
//! # Keys (the field has the keyboard)
//!
//! Every key goes to the field while an input method is composing. Otherwise, with the list
//! open: Up and Down move the current row, wrapping at the ends and passing over headings, and
//! reset the action to the first; PageUp and PageDown move by a page and stop at the ends; Enter
//! runs the current action (on a disabled row it is [`Outcome::Taken`] and runs nothing: the row
//! can still be current, so its reason can be read); Tab moves to the row's next action, and from
//! the last action (or on a row with one) goes back to the field and is [`Outcome::Unused`], so
//! the caller's focus order moves on; Shift+Tab steps back and from the first action returns to
//! the field; Right enters the actions only with the caret at the end of the text, no selection
//! and a second action; Left steps back. With the action column, Right enters the leftmost
//! extra action and moves toward the primary, while Left moves toward the other actions when
//! there are any. Tab walks from the leftmost action to the primary, including on a row with
//! just the primary.
//! Tab from the primary is [`Outcome::Unused`]. Shift+Tab walks back in screen order and
//! returns to the query from the leftmost action. Escape inside the actions returns to the field,
//! otherwise closes and empties. Home, End, Ctrl+A and everything else are never taken: they
//! belong to the text. With the list closed, Down and Up open it ([`Outcome::Opened`]) and
//! Escape is [`Outcome::Leave`]. In the empty state its buttons are stops of Tab and Right, like
//! actions.
//!
//! # Drawing and the rest
//!
//! [`draw_search`] draws the field and, while open, the card (shadow, frame, headings, rows,
//! the current row's actions and its Enter keycap, the scrollbar, the footer or the empty state);
//! [`draw_search_list`] draws the card alone, and [`draw_search_presence`] with the open and close
//! motion ([`anim::pop`](crate::anim::pop)). The card is placed under the field by the same
//! rule as a drop-down's list (never over the field; flipped above, or cut and scrolled, where
//! there is no room) and is as wide as [`Search::with_width`] says, 780 px unless the area is
//! narrower. A picture lead is drawn by the closure given to the draw call, falling back to its
//! tile. With feature `host`, [`Search::input_event`] routes a window event; with feature
//! `a11y`, [`a11y::search_list`](crate::a11y) describes the list.
//!
//! Deliberately not here: ranking (see [`rank`] for the toolkit's way), the four-results-a-group
//! limit (the caller's list is shown as given, up to [`MAX_RESULTS`]), storing recent searches,
//! upper-casing or translating anything (group names, the Enter keycap's name aside, are drawn as
//! given), moving the focus, and the window drag. Not seen by a person.

use crate::controls::field::FramedField;
use crate::gfx::{Gfx, Rect};
use crate::keys::{KeyName, Mods};
use crate::menu::Look;
use crate::popup::PointerOutcome;
use crate::rows::Nav;
use crate::sections::Sections;
use mdshared_app::fuzzy;

#[path = "search_draw.rs"]
mod draw;
pub use draw::{draw_search, draw_search_list, draw_search_presence};

#[cfg(feature = "host")]
#[path = "search_input.rs"]
mod input;

/// The height of a result's row, in logical px.
pub const ROW_H: f32 = 40.0;
/// The height of a group's heading, in logical px.
pub const HEADING_H: f32 = crate::menu::HEADING_H;
/// The height of the footer's band, in logical px.
pub const FOOTER_H: f32 = 30.0;
/// The side of a row's lead, in logical px.
pub const LEAD: f32 = 28.0;
/// The tallest the card gets, in logical px.
pub const MAX_H: f32 = 620.0;
/// The width the card has when the area allows it, in logical px.
pub const WIDTH: f32 = 780.0;
/// The most results kept; the rest of a longer list are dropped.
pub const MAX_RESULTS: usize = 2_000;
/// The most actions a result keeps.
pub const MAX_ACTIONS: usize = 6;
/// The most buttons the empty state keeps.
pub const MAX_BUTTONS: usize = 2;

/// The room inside the card round its rows, in logical px.
pub(crate) const PAD: f32 = 6.0;
/// The room between the field and the card, in logical px.
pub(crate) const GAP: f32 = 4.0;
/// The room between the card and the area's sides when the width is cut to fit, in logical px.
pub(crate) const MARGIN: f32 = 12.0;
/// The height of an action's button, in logical px.
pub(crate) const BUTTON_H: f32 = 24.0;
const EMPTY_H: f32 = 150.0;
const EMPTY_H_PLAIN: f32 = 112.0;

/// What a result shows before its title. Match it with a `_` arm: more may be added.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Lead {
    /// A glyph from [`crate::glyph`], muted, centred in the lead's square.
    Glyph(&'static str),
    /// Initials in white on a rounded square of `fill` (a program's tile).
    Tile { text: String, fill: [u8; 3] },
    /// A picture the caller draws (the closure given to [`draw_search`]), identified by `key`;
    /// where it draws nothing, the tile of `initial` on `fill`.
    Picture {
        key: u64,
        initial: String,
        fill: [u8; 3],
    },
}

/// An action of a result: a button on its row, the first of which is the default (Enter runs
/// it).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Action {
    /// The application's number for it, given back by [`Outcome::Run`].
    pub id: u32,
    pub label: String,
    /// A glyph from [`crate::glyph`] before the label, or empty.
    pub glyph: &'static str,
}

impl Action {
    /// An action with no glyph.
    pub fn new(id: u32, label: impl Into<String>) -> Action {
        Action {
            id,
            label: label.into(),
            glyph: "",
        }
    }

    /// The same action with `glyph` (a path from [`crate::glyph`]) before its label.
    pub fn glyph(mut self, glyph: &'static str) -> Action {
        self.glyph = glyph;
        self
    }
}

/// One result. Results are listed in the caller's order; a heading is drawn where the group
/// changes, if the group has a label ([`Search::set_groups`]).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Found {
    /// The application's number for it, given back by [`Outcome::Run`].
    pub id: u32,
    /// The application's group number.
    pub group: u8,
    pub title: String,
    /// A second, muted line, or empty.
    pub detail: String,
    pub lead: Option<Lead>,
    /// The title is drawn in the fixed-width face (a path, a registry key), its matches in the
    /// accent colour, as there is no semibold of it.
    pub mono: bool,
    /// Its actions, in order; the first is the default.
    pub actions: Vec<Action>,
    /// Why it cannot be run, when it cannot: shown muted where the actions go. It can still be
    /// the current row.
    pub disabled: Option<String>,
    /// Chars of the title (indices, ascending) to draw as matches, as from
    /// [`mdshared_app::fuzzy::score`].
    pub marks: Vec<u32>,
}

impl Found {
    /// A result with a title and nothing else.
    pub fn new(id: u32, group: u8, title: impl Into<String>) -> Found {
        Found {
            id,
            group,
            title: title.into(),
            detail: String::new(),
            lead: None,
            mono: false,
            actions: Vec::new(),
            disabled: None,
            marks: Vec::new(),
        }
    }

    /// The muted second line.
    pub fn detail(mut self, detail: impl Into<String>) -> Found {
        self.detail = detail.into();
        self
    }

    /// What is drawn before the title.
    pub fn lead(mut self, lead: Lead) -> Found {
        self.lead = Some(lead);
        self
    }

    /// The title in the fixed-width face.
    pub fn mono_title(mut self) -> Found {
        self.mono = true;
        self
    }

    /// Adds an action (at most [`MAX_ACTIONS`]; the rest are dropped).
    pub fn action(mut self, action: Action) -> Found {
        if self.actions.len() < MAX_ACTIONS {
            self.actions.push(action);
        }
        self
    }

    /// Makes it a result that cannot be run, with the reason shown in place of its actions.
    pub fn disabled(mut self, reason: impl Into<String>) -> Found {
        self.disabled = Some(reason.into());
        self
    }

    /// The title's matched chars. Indices out of the title are ignored when drawing.
    pub fn marks(mut self, marks: Vec<u32>) -> Found {
        self.marks = marks;
        self
    }
}

/// What the list says when there are no results: a line of text and up to [`MAX_BUTTONS`]
/// buttons.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Empty {
    pub text: String,
    /// The buttons, as (id, label).
    pub buttons: Vec<(u32, String)>,
}

impl Empty {
    pub fn new(text: impl Into<String>) -> Empty {
        Empty {
            text: text.into(),
            buttons: Vec::new(),
        }
    }

    /// Adds a button (at most [`MAX_BUTTONS`]; the rest are dropped).
    pub fn button(mut self, id: u32, label: impl Into<String>) -> Empty {
        if self.buttons.len() < MAX_BUTTONS {
            self.buttons.push((id, label.into()));
        }
        self
    }
}

/// The band under the list: keys with what they do at the left, a note at the right.
#[derive(Clone, Debug, PartialEq, Default)]
#[non_exhaustive]
pub struct Footer {
    /// The keys, as (keys, what they do): the keys are as [`crate::overlay::draw_keycaps`] takes
    /// them ("Enter", "Ctrl+K", or "↑+↓" for two caps).
    pub keys: Vec<(String, String)>,
    pub note: String,
    /// A glyph before the note, or empty.
    pub note_glyph: &'static str,
    /// Whether the band is shaded: see [`Footer::shaded`].
    pub shaded: bool,
}

impl Footer {
    pub fn new() -> Footer {
        Footer::default()
    }

    /// Adds `keys` with `what` they do.
    pub fn key(mut self, keys: impl Into<String>, what: impl Into<String>) -> Footer {
        self.keys.push((keys.into(), what.into()));
        self
    }

    /// The note at the right.
    pub fn note(mut self, note: impl Into<String>) -> Footer {
        self.note = note.into();
        self
    }

    /// A glyph before the note.
    pub fn note_glyph(mut self, glyph: &'static str) -> Footer {
        self.note_glyph = glyph;
        self
    }

    /// The band is shaded, as the mockup draws it: a fill a little off the card's, over the
    /// whole footer, with the card's rounded bottom corners, under the line at its top. Off by
    /// default, when the footer is the card's own colour with only the line. Under a
    /// high-contrast palette the fill is left out (the line and the card's own colour stay), so
    /// the keys and the note read at the palette's own contrast.
    pub fn shaded(mut self) -> Footer {
        self.shaded = true;
        self
    }
}

/// What an event did. Redraw on everything but [`Unused`](Outcome::Unused) and
/// [`Taken`](Outcome::Taken). Match it with a `_` arm: more may be added.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Outcome {
    /// Not the search's: a key it does not use, a press with the list closed. The caller handles
    /// it as it would without the search.
    Unused,
    /// Taken; nothing it draws changed.
    Taken,
    /// Taken; draw again (the current row moved, a press is held).
    Redraw,
    /// A press landed on the field: give it the keyboard, pass the press to the field's
    /// [`FieldInput`](crate::textfield::FieldInput), and open the list if it is not.
    Focus,
    /// The text changed (and the list is open): rank again and call [`Search::set_results`].
    Edited,
    /// The list opened (a key opened it): set its results if they are stale.
    Opened,
    /// Escape closed the open list and emptied the text. The keyboard stays where it is.
    Closed,
    /// Escape with the list already closed: give the focus back to where it was.
    Leave,
    /// A press away from the card and the field closed the list. Whether the press goes on is the
    /// caller's: see the [module](self).
    Outside,
    /// Result `found`'s action `action` (their ids) was chosen, by Enter or a click. The list
    /// stays open.
    Run { found: u32, action: u32 },
    /// The empty state's button with this id was chosen.
    Button(u32),
}

impl Outcome {
    /// Whether the search took the event, so the caller does not pass it on. `Outside` is taken:
    /// whether the press also goes on is the caller's own decision.
    pub fn taken(&self) -> bool {
        !matches!(self, Outcome::Unused)
    }

    /// Whether the search needs drawing again.
    pub fn redraw(&self) -> bool {
        !matches!(self, Outcome::Unused | Outcome::Taken)
    }
}

/// A result ranked by [`rank`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Ranked {
    /// The index of the title in what was given.
    pub index: usize,
    /// The title's matched chars, for [`Found::marks`]; empty for an empty query.
    pub marks: Vec<u32>,
}

/// Ranks `titles` against `query` with [`mdshared_app::fuzzy::score`], as the command palette
/// does: the best match first, equal scores in the order given, at most `limit`. An empty query
/// (or only spaces) keeps every title in order with no marks. Titles the query is not a
/// subsequence of are left out.
pub fn rank<S: AsRef<str>>(
    query: &str,
    titles: impl IntoIterator<Item = S>,
    limit: usize,
) -> Vec<Ranked> {
    let query = query.trim();
    let mut out: Vec<(i32, Ranked)> = Vec::new();
    for (index, title) in titles.into_iter().enumerate() {
        if let Some(m) = fuzzy::score(query, title.as_ref()) {
            out.push((
                m.score,
                Ranked {
                    index,
                    marks: m.positions,
                },
            ));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.index.cmp(&b.1.index)));
    out.into_iter().map(|(_, r)| r).take(limit).collect()
}

/// A line of the list, by its index in [`Sections`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// A group's heading: the group's number.
    Heading(u8),
    /// A result, by its index in the results.
    Row(usize),
}

/// What a press went down on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    None,
    Row(usize),
    Action(usize, usize, Rect, Rect),
    Button(usize),
    /// The scrollbar's thumb, grabbed this far below its top.
    Bar(f32),
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    None,
    Row(usize),
    Action(usize, usize),
    Button(usize),
    Bar,
}

/// Which lines were shortened or hidden in the last drawing of a result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Cut {
    /// The title did not fit.
    pub title: bool,
    /// The detail did not fit.
    pub detail: bool,
}

/// Identifies a result in one generation of a search's results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CutTooltipKey {
    generation: u64,
    index: usize,
}

/// The complete text and visible anchor of a shortened search result.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CutTooltip {
    /// The result's identity, which changes when the results or groups are replaced.
    pub key: CutTooltipKey,
    /// The complete title and, when present, detail on a second line.
    pub text: String,
    /// The visible part of the row, in logical pixels.
    pub anchor: Rect,
}

impl CutTooltip {
    /// Converts this candidate to the tooltip model's input.
    pub fn into_over(self) -> crate::tooltip::Over<CutTooltipKey> {
        crate::tooltip::Over {
            key: self.key,
            text: self.text,
            anchor: self.anchor,
        }
    }
}

/// The title-row search's text, results and open list. See the [module](self).
pub struct Search {
    field: FramedField,
    look: Look,
    high_contrast: bool,
    width: f32,
    groups: Vec<(u8, String)>,
    results: Vec<Found>,
    cuts: Vec<Option<Cut>>,
    empty: Option<Empty>,
    footer: Option<Footer>,
    /// Group headings in capitals: see [`Search::with_caps_headings`].
    caps_headings: bool,
    action_column: bool,
    open: bool,
    /// The current result, by index.
    current: Option<usize>,
    /// The current action of the current result; 0 is the default, and while the keyboard is in
    /// the field.
    action: usize,
    primary_focus: bool,
    /// The empty state's button the keyboard is on; action focus is tracked separately.
    button: Option<usize>,
    held: Held,
    over: Over,
    keyboard_tip: bool,
    /// The next layout brings the current row into view.
    reveal: bool,

    // What the last layout made.
    field_rect: Rect,
    area: Rect,
    card: Rect,
    list: Rect,
    footer_rect: Rect,
    body: Rect,
    sections: Sections,
    lines: Vec<Line>,
    /// The section index of each result.
    result_line: Vec<usize>,
    /// Each result's action widths, the Enter keycap's width, the empty state's button widths,
    /// and the scale they were measured at.
    action_w: Vec<Vec<f32>>,
    primary_w: f32,
    keycap_w: f32,
    button_w: Vec<f32>,
    button_rects: Vec<Rect>,
    measured_at: Option<u32>,
    results_version: u64,
    measured_version: u64,
    /// How many rows the last draw laid out, for the test that only the visible ones are.
    drawn: usize,
    /// How many times the list was built or closed, for damage.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    builds: u32,
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    pointer: Option<(f32, f32)>,
}

impl Default for Search {
    fn default() -> Search {
        Search::new(FramedField::new())
    }
}

fn finite(r: Rect) -> bool {
    [r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) && r.w > 0.0 && r.h > 0.0
}

/// Lets go of a press the window lost: [`cancel`](Self::cancel).
impl crate::press::LetGo for Search {
    fn let_go(&mut self) -> bool {
        self.cancel()
    }
}

impl Search {
    /// A closed search holding `field`'s text, with no results.
    pub fn new(field: FramedField) -> Search {
        let mut sections = Sections::new(0.0, ROW_H);
        sections.sticky_headings = false;
        Search {
            field,
            look: Look::ROUNDED,
            high_contrast: false,
            width: WIDTH,
            groups: Vec::new(),
            results: Vec::new(),
            cuts: Vec::new(),
            empty: None,
            footer: None,
            caps_headings: false,
            action_column: false,
            open: false,
            current: None,
            action: 0,
            primary_focus: false,
            button: None,
            held: Held::None,
            over: Over::None,
            keyboard_tip: false,
            reveal: false,
            field_rect: Rect::default(),
            area: Rect::default(),
            card: Rect::default(),
            list: Rect::default(),
            footer_rect: Rect::default(),
            body: Rect::default(),
            sections,
            lines: Vec::new(),
            result_line: Vec::new(),
            action_w: Vec::new(),
            primary_w: 0.0,
            keycap_w: 0.0,
            button_w: Vec::new(),
            button_rects: Vec::new(),
            measured_at: None,
            results_version: 1,
            measured_version: 0,
            drawn: 0,
            builds: 0,
            pointer: None,
        }
    }

    /// Sets whether the list uses high-contrast row drawing, off by default.
    pub fn set_high_contrast(&mut self, on: bool) {
        self.high_contrast = on;
    }

    /// Returns this search with high-contrast row drawing enabled or disabled.
    pub fn with_high_contrast(mut self, on: bool) -> Search {
        self.set_high_contrast(on);
        self
    }

    /// Aligns primary actions at a shared right edge when enabled. The Enter keycap's
    /// space is reserved on every row, and further actions extend to the left. Off by default.
    pub fn with_action_column(mut self, on: bool) -> Search {
        self.action_column = on;
        self.primary_focus = false;
        self
    }

    #[cfg(feature = "a11y")]
    pub(crate) fn action_column(&self) -> bool {
        self.action_column
    }

    /// Whether high-contrast row drawing was requested.
    pub fn high_contrast(&self) -> bool {
        self.high_contrast
    }

    /// The same search with the card drawn in `look` (its radius and shadow; its row sizes are
    /// not used: rows are [`ROW_H`] tall). Take it from the application's appearance
    /// ([`Appearance::menu_look`](crate::appearance::Appearance::menu_look)) so the list matches
    /// its menus.
    pub fn with_look(mut self, look: Look) -> Search {
        self.look = look.sane();
        self
    }

    /// The same search with the group headings in the mockup's caps style: the label in capitals,
    /// a little smaller and spaced out, in the muted ink. Off by default, when a heading is
    /// drawn as the caller wrote it. Only the drawing changes: the heading is as tall as before,
    /// and [`Search::heading_rect`], the rows and the accessible nodes are as without it (the
    /// nodes keep the label as written, so a screen reader does not spell it out).
    pub fn with_caps_headings(mut self) -> Search {
        self.caps_headings = true;
        self
    }

    /// Whether the headings are drawn in capitals.
    pub fn caps_headings(&self) -> bool {
        self.caps_headings
    }

    /// The same search with a card `width` px wide ([`WIDTH`] by default), cut to the area less
    /// 24 px. A width that is not a number, or under 120, is the default.
    pub fn with_width(mut self, width: f32) -> Search {
        self.width = if width.is_finite() && width >= 120.0 {
            width
        } else {
            WIDTH
        };
        self
    }

    /// The look the card is drawn in.
    pub fn look(&self) -> &Look {
        &self.look
    }

    /// The width asked for by [`with_width`](Self::with_width).
    pub fn width(&self) -> f32 {
        self.width
    }

    /// The framed field, for drawing it with your own [`field::Look`](crate::controls::field::Look)
    /// or reading its rectangles ([`FramedField::input_area`]).
    pub fn field(&self) -> &FramedField {
        &self.field
    }

    /// The framed field, for the caller's [`FieldInput`](crate::textfield::FieldInput) to edit.
    /// After an edit through it, call [`edited`](Self::edited).
    pub fn field_mut(&mut self) -> &mut FramedField {
        &mut self.field
    }

    /// The text in the field.
    pub fn text(&self) -> &str {
        self.field.text()
    }

    /// Empties the text. True when there was some. The results stay until the caller sets them.
    pub fn clear(&mut self) -> bool {
        let had = !self.field.is_empty();
        self.field.clear();
        had
    }

    /// Whether the list is open.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens the list under `field`, inside `area` (the window), with the cursor on the first
    /// result and the action at 0. The results stay; set them again if they are stale.
    pub fn open(&mut self, field: Rect, area: Rect) {
        self.field_rect = field;
        self.area = area;
        if !self.open {
            self.open = true;
            self.builds = self.builds.wrapping_add(1);
        }
        self.current = if self.results.is_empty() {
            None
        } else {
            Some(0)
        };
        self.action = 0;
        self.primary_focus = false;
        self.keyboard_tip = false;
        self.button = None;
        self.reveal = true;
        self.sections.scroll = 0.0;
    }

    /// Closes the list and drops what is held. The text stays. True when it was open.
    pub fn close(&mut self) -> bool {
        let was = std::mem::replace(&mut self.open, false);
        if was {
            self.builds = self.builds.wrapping_add(1);
        }
        self.held = Held::None;
        self.over = Over::None;
        self.keyboard_tip = false;
        self.cuts.clear();
        self.action = 0;
        self.primary_focus = false;
        self.button = None;
        self.card = Rect::default();
        self.list = Rect::default();
        self.footer_rect = Rect::default();
        self.body = Rect::default();
        was
    }

    /// Call after the field's [`FieldInput`](crate::textfield::FieldInput) reported an edit: the
    /// list opens if it was closed, the action goes back to 0, and the answer is
    /// [`Outcome::Edited`], which is the caller's cue to rank again.
    pub fn edited(&mut self) -> Outcome {
        self.keyboard_tip = false;
        if !self.open {
            self.open = true;
            self.builds = self.builds.wrapping_add(1);
            self.reveal = true;
        }
        self.action = 0;
        self.primary_focus = false;
        self.button = None;
        self.held = Held::None;
        Outcome::Edited
    }

    // ---- what the caller gives ---------------------------------------------------------------

    /// The groups' labels, as (group number, label). A group with no label, or an empty one, has
    /// no heading. A label is drawn as given: do not rely on it being upper-cased (a Turkish
    /// dotted i would break).
    pub fn set_groups(&mut self, groups: Vec<(u8, String)>) {
        self.groups = groups;
        self.results_version = self.results_version.wrapping_add(1);
        self.cuts.clear();
        self.keyboard_tip = false;
        let keep = self.current;
        self.rebuild();
        self.current = keep.filter(|&i| i < self.results.len());
    }

    /// Replaces the results, kept in the order given (at most [`MAX_RESULTS`]). The cursor goes
    /// to the first result, the action to 0 and the list to the top. The field is never touched.
    pub fn set_results(&mut self, mut results: Vec<Found>) {
        results.truncate(MAX_RESULTS);
        self.results = results;
        self.cuts.clear();
        self.results_version = self.results_version.wrapping_add(1);
        self.rebuild();
        self.current = if self.results.is_empty() {
            None
        } else {
            Some(0)
        };
        self.action = 0;
        self.primary_focus = false;
        self.button = None;
        self.held = Held::None;
        self.over = Over::None;
        self.keyboard_tip = false;
        self.sections.scroll = 0.0;
        self.reveal = true;
    }

    /// What the list says when there are no results (and the buttons under it), or `None` for
    /// nothing: with no results and no empty state the list is not drawn at all.
    pub fn set_empty(&mut self, empty: Option<Empty>) {
        self.empty = empty;
        self.results_version = self.results_version.wrapping_add(1);
        self.button = None;
    }

    /// The footer, or `None` for none.
    pub fn set_footer(&mut self, footer: Option<Footer>) {
        self.footer = footer;
    }

    fn label_of(&self, group: u8) -> Option<&str> {
        self.groups
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, l)| l.as_str())
            .filter(|l| !l.is_empty())
    }

    /// Builds the sections from the results: a heading where the group changes and has a label.
    fn rebuild(&mut self) {
        let mut sections = Sections::new(self.sections.view, ROW_H);
        sections.sticky_headings = false;
        self.lines.clear();
        self.result_line.clear();
        let mut i = 0;
        while i < self.results.len() {
            let group = self.results[i].group;
            let mut j = i;
            while j < self.results.len() && self.results[j].group == group {
                j += 1;
            }
            let heading = self.label_of(group).is_some();
            sections.add_group(j - i, heading.then_some(HEADING_H));
            if heading {
                self.lines.push(Line::Heading(group));
            }
            for k in i..j {
                self.result_line.push(self.lines.len());
                self.lines.push(Line::Row(k));
            }
            i = j;
        }
        self.sections = sections;
        self.builds = self.builds.wrapping_add(1);
    }

    // ---- what the caller asks ----------------------------------------------------------------

    /// The results as set.
    pub fn results(&self) -> &[Found] {
        &self.results
    }

    /// The label of `group`, as set by [`set_groups`](Self::set_groups) and not empty.
    pub fn group_label(&self, group: u8) -> Option<&str> {
        self.label_of(group)
    }

    /// The empty state, as set.
    pub fn empty(&self) -> Option<&Empty> {
        self.empty.as_ref()
    }

    /// The footer, as set.
    pub fn footer(&self) -> Option<&Footer> {
        self.footer.as_ref()
    }

    /// The current result's index in [`results`](Self::results), if any.
    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    /// The current result's id and the current action's index in its actions (0, the default,
    /// until Tab or Right moves it), or `None` with no current result.
    pub fn current(&self) -> Option<(u32, usize)> {
        let f = self.results.get(self.current?)?;
        Some((f.id, self.action.min(f.actions.len().saturating_sub(1))))
    }

    /// Whether the keyboard is on an action or an empty-state button, rather than in the field.
    /// The default action can be focused separately from the field in action-column mode.
    pub fn action_focus(&self) -> bool {
        self.action > 0 || self.primary_focus || self.button.is_some()
    }

    /// The empty state's button the keyboard is on, if any.
    pub fn button_focus(&self) -> Option<usize> {
        self.button
    }

    /// Whether `x`, `y` is the search's: the field, or the open card. A press there is not the
    /// window's to drag.
    pub fn owns(&self, field: Rect, x: f32, y: f32) -> bool {
        field.contains(x, y) || (self.open && self.card.contains(x, y))
    }

    /// The card as last laid out, or the empty rectangle while closed or with nothing to show.
    pub fn card(&self) -> Rect {
        self.card
    }

    /// Where the rows are (the card less its padding, above the footer).
    pub fn list_rect(&self) -> Rect {
        self.list
    }

    /// The footer's band; empty with no footer.
    pub fn footer_rect(&self) -> Rect {
        self.footer_rect
    }

    /// The rows' view height and how far they are scrolled, in logical px.
    pub fn scroll(&self) -> f64 {
        self.sections.clamp_scroll(self.sections.scroll)
    }

    /// The indices of the results the last layout shows (some of them part way), in order.
    pub fn visible(&self) -> Vec<usize> {
        self.sections
            .visible()
            .into_iter()
            .filter_map(|s| match self.lines.get(s) {
                Some(Line::Row(i)) => Some(*i),
                _ => None,
            })
            .collect()
    }

    /// How many rows the last draw laid out and drew.
    pub fn drawn_rows(&self) -> usize {
        self.drawn
    }

    /// The lines cut in the last drawing of visible result `i`, and its complete text. Returns
    /// `None` before drawing, after replacing results, or when the row was off screen.
    pub fn cut(&self, i: usize) -> Option<(Cut, &str, &str)> {
        let cut = self.cuts.get(i).copied().flatten()?;
        let found = self.results.get(i)?;
        Some((cut, &found.title, &found.detail))
    }

    /// The hovered row's tooltip candidate, or the keyboard-current row's after navigation.
    /// Call after drawing. The candidate's anchor is clipped to the visible list. Use
    /// [`Self::update_cut_tooltip`] to reset the delay when results change, and draw the shown
    /// text with `Bubble::tip_wrapped`. The caller owns the clock, redraws and keyboard focus.
    pub fn cut_tooltip(&self) -> Option<CutTooltip> {
        if !self.open {
            return None;
        }
        let i = if self.keyboard_tip {
            self.current?
        } else {
            match self.over {
                Over::Row(i) | Over::Action(i, _) => i,
                _ => return None,
            }
        };
        let (cut, title, detail) = self.cut(i)?;
        if !cut.title && !cut.detail {
            return None;
        }
        let text = if detail.is_empty() {
            title.to_string()
        } else {
            format!("{title}\n{detail}")
        };
        let row = self.row_rect(i)?;
        let x = row.x.max(self.list.x);
        let y = row.y.max(self.list.y);
        let right = row.right().min(self.list.right());
        let bottom = row.bottom().min(self.list.bottom());
        if right <= x || bottom <= y {
            return None;
        }
        Some(CutTooltip {
            key: CutTooltipKey {
                generation: self.results_version,
                index: i,
            },
            text,
            anchor: Rect::new(x, y, right - x, bottom - y),
        })
    }

    /// Updates a tooltip from the last draw. Replacing results or groups restarts its delay,
    /// including when the previous tooltip was already shown. Moving between rows in the same
    /// generation keeps the tooltip model's usual warm-neighbour behavior. Returns whether
    /// the visible tooltip changed, so the caller can redraw it.
    pub fn update_cut_tooltip(
        &self,
        tip: &mut crate::tooltip::Tooltip<CutTooltipKey>,
        now: std::time::Instant,
    ) -> bool {
        let old = tip.shown().or_else(|| tip.waiting()).map(|over| over.key);
        let candidate = self.cut_tooltip();
        let changed_generation = old.is_some_and(|key| key.generation != self.results_version);
        let was_shown = changed_generation && tip.shown().is_some();
        if changed_generation {
            tip.hide();
        }
        tip.hover(now, candidate.map(CutTooltip::into_over)) || was_shown
    }

    /// Where result `i`'s row is at the current scroll, whether or not it is in view. `None`
    /// before a layout, or for an index that is not a result.
    pub fn row_rect(&self, i: usize) -> Option<Rect> {
        let s = *self.result_line.get(i)?;
        finite(self.list).then(|| self.sections.rect(self.list, s))
    }

    /// Where result `i`'s heading is, if it has one at the top of its group.
    pub fn heading_rect(&self, i: usize) -> Option<Rect> {
        let s = *self.result_line.get(i)?;
        let before = s.checked_sub(1)?;
        matches!(self.lines.get(before), Some(Line::Heading(_)))
            .then(|| self.sections.rect(self.list, before))
    }

    /// How many of result `i`'s actions its row shows now: all of them for the current row and a
    /// hovered one, the first for the others, none for a disabled one.
    pub fn shown_actions(&self, i: usize) -> usize {
        let Some(f) = self.results.get(i) else {
            return 0;
        };
        if f.disabled.is_some() {
            return 0;
        }
        let all = self.current == Some(i)
            || matches!(self.over, Over::Row(r) | Over::Action(r, _) if r == i)
            || matches!(self.held, Held::Row(r) | Held::Action(r, _, _, _) if r == i);
        if all {
            f.actions.len()
        } else {
            f.actions.len().min(1)
        }
    }

    /// Where result `i`'s action `k` is drawn now, if its row shows it. The Enter keycap, when
    /// the row is current, is right of the actions. With the action column enabled, the primary
    /// is nearest the keycap and the other actions extend leftward.
    pub fn action_rect(&self, i: usize, k: usize) -> Option<Rect> {
        if k >= self.shown_actions(i) {
            return None;
        }
        self.action_rect_any(i, k)
    }

    /// [`action_rect`](Self::action_rect) for an action whether or not the row shows it now (the
    /// place it takes while the row is current), for the accessibility tree.
    pub fn action_rect_any(&self, i: usize, k: usize) -> Option<Rect> {
        let row = self.row_rect(i)?;
        let f = self.results.get(i)?;
        if f.disabled.is_some() {
            return None;
        }
        let widths = self.action_w.get(i)?;
        let n = f.actions.len();
        if k >= n || widths.len() < n {
            return None;
        }
        let mut right = row.right() - self.right_inset();
        if self.action_column || self.current == Some(i) {
            right -= self.keycap_w + 6.0;
        }
        if self.action_column {
            for (j, &w) in widths.iter().take(n).enumerate() {
                let w = if j == 0 { self.primary_w } else { w };
                if j == k {
                    return Some(Rect::new(right - w, row.cy() - BUTTON_H / 2.0, w, BUTTON_H));
                }
                right -= w + 4.0;
            }
            return None;
        }
        for j in (0..n).rev() {
            let w = widths[j];
            if j == k {
                return Some(Rect::new(right - w, row.cy() - BUTTON_H / 2.0, w, BUTTON_H));
            }
            right -= w + 4.0;
        }
        None
    }

    /// Where the Enter keycap of the current row is, if the row shows one (the row is current and
    /// can be run).
    pub fn keycap_rect(&self) -> Option<Rect> {
        let i = self.current?;
        let f = self.results.get(i)?;
        if f.disabled.is_some() || f.actions.is_empty() {
            return None;
        }
        let row = self.row_rect(i)?;
        Some(Rect::new(
            row.right() - self.right_inset() - self.keycap_w,
            row.cy() - 11.0,
            self.keycap_w,
            22.0,
        ))
    }

    /// The right edge's room in a row: more with a scrollbar over it.
    pub(crate) fn right_inset(&self) -> f32 {
        if self.sections.max_scroll() > 0.0 {
            16.0
        } else {
            8.0
        }
    }

    /// Where the empty state's button `k` is, while the empty state shows.
    pub fn button_rect(&self, k: usize) -> Option<Rect> {
        self.showing_empty()
            .then(|| self.button_rects.get(k).copied())?
    }

    /// Whether the card shows the empty state (no results, and an empty state was set).
    pub fn showing_empty(&self) -> bool {
        self.open && self.results.is_empty() && self.empty.is_some() && finite(self.card)
    }

    /// The scrollbar's track and thumb, when the rows overflow.
    pub(crate) fn bar(&self) -> Option<(Rect, Rect)> {
        if !finite(self.list) {
            return None;
        }
        self.sections.thumb(self.list)
    }

    // ---- layout ------------------------------------------------------------------------------

    /// Lays the list out for `field` inside `area` (logical px) with `gfx`, at `scale`: the
    /// events use the last layout, and drawing makes it again. A closed search lays out nothing.
    /// Call it before an event that may come before the first draw.
    pub fn layout(&mut self, gfx: &mut Gfx, field: Rect, area: Rect, scale: f32) {
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        self.layout_with(
            &mut |face, size, text| gfx.measure_at(face, size, text, scale),
            scale,
            field,
            area,
        );
    }

    pub(crate) fn layout_with(
        &mut self,
        m: &mut dyn FnMut(crate::gfx::Face, f32, &str) -> f32,
        scale: f32,
        field: Rect,
        area: Rect,
    ) {
        self.field_rect = field;
        self.area = area;
        self.card = Rect::default();
        self.list = Rect::default();
        self.footer_rect = Rect::default();
        self.body = Rect::default();
        self.button_rects.clear();
        if !self.open || !finite(field) || !finite(area) {
            return;
        }
        let has_rows = !self.results.is_empty();
        let showing_empty = !has_rows && self.empty.is_some();
        if !has_rows && !showing_empty {
            return;
        }
        self.measure(m, scale);

        let w = self.width.min(area.w - 2.0 * MARGIN).max(area.w.min(120.0));
        let footer_h = if self.footer.is_some() { FOOTER_H } else { 0.0 };
        let body_h = if has_rows {
            self.sections.content() as f32 + 2.0 * PAD
        } else if self.empty.as_ref().is_some_and(|e| !e.buttons.is_empty()) {
            EMPTY_H
        } else {
            EMPTY_H_PLAIN
        };
        let want = (body_h + footer_h).min(MAX_H);
        // Under the field, as wide as the card and centred on the field; kept off the area's
        // edge by the margin where it fits.
        let ax = (field.cx() - w / 2.0)
            .min(area.right() - MARGIN - w)
            .max(area.x + MARGIN);
        let anchor = Rect::new(ax, field.y, w, field.h + GAP);
        let placed = crate::submenu::around_clear(w, want, anchor, area);
        let r = placed.rect;
        let card = Rect::new(r.x.round(), r.y.round(), r.w.round(), r.h.round());
        if card.w <= 0.0 || card.h <= 0.0 {
            return;
        }
        let body_h = (card.h - footer_h).max(0.0);
        self.card = card;
        self.body = Rect::new(card.x, card.y, card.w, body_h);
        if footer_h > 0.0 && card.h > footer_h {
            self.footer_rect = Rect::new(card.x, card.bottom() - footer_h, card.w, footer_h);
        }
        if has_rows {
            self.list = Rect::new(
                card.x + PAD,
                card.y + PAD,
                (card.w - 2.0 * PAD).max(0.0),
                (body_h - 2.0 * PAD).max(0.0),
            );
            self.sections.view = self.list.h;
            self.sections.scroll = self.sections.clamp_scroll(self.sections.scroll);
            if self.reveal {
                self.reveal = false;
                if let Some(s) = self.current.and_then(|i| self.result_line.get(i)) {
                    self.sections.scroll = self.sections.reveal(*s);
                }
            }
        } else {
            self.layout_empty();
        }
    }

    fn layout_empty(&mut self) {
        let Some(e) = &self.empty else { return };
        let n = e.buttons.len().min(self.button_w.len());
        let total: f32 = self.button_w[..n].iter().sum::<f32>() + 8.0 * n.saturating_sub(1) as f32;
        let mut x = self.body.cx() - total / 2.0;
        let y = self.body.y + 22.0 + 40.0 + 10.0 + 18.0 + 14.0;
        for w in &self.button_w[..n] {
            self.button_rects
                .push(Rect::new(x.round(), y, *w, BUTTON_H));
            x += w + 8.0;
        }
    }

    /// Measures the actions' and buttons' labels when the results or the scale changed.
    fn measure(&mut self, m: &mut dyn FnMut(crate::gfx::Face, f32, &str) -> f32, scale: f32) {
        use crate::gfx::Face;
        if self.measured_at == Some(scale.to_bits())
            && self.measured_version == self.results_version
        {
            // The empty state may have changed on its own.
            if self.empty.as_ref().map_or(0, |e| e.buttons.len()) == self.button_w.len() {
                return;
            }
        }
        let width = |m: &mut dyn FnMut(Face, f32, &str) -> f32, label: &str, glyph: bool| {
            (m(Face::Ui, 12.0, label) + 20.0 + if glyph { 18.0 } else { 0.0 }).ceil()
        };
        self.action_w = self
            .results
            .iter()
            .map(|f| {
                f.actions
                    .iter()
                    .map(|a| width(m, &a.label, !a.glyph.is_empty()))
                    .collect()
            })
            .collect();
        self.primary_w = self
            .action_w
            .iter()
            .filter_map(|row| row.first().copied())
            .fold(0.0, f32::max);
        self.keycap_w = (m(Face::Ui, 12.0, "Enter") + 14.0).max(24.0).round();
        self.button_w = self
            .empty
            .as_ref()
            .map(|e| e.buttons.iter().map(|(_, l)| width(m, l, false)).collect())
            .unwrap_or_default();
        self.measured_at = Some(scale.to_bits());
        self.measured_version = self.results_version;
    }

    // ---- keys --------------------------------------------------------------------------------

    /// The current result's number of actions.
    fn action_count(&self) -> usize {
        match self.current.and_then(|i| self.results.get(i)) {
            Some(f) if f.disabled.is_none() => f.actions.len(),
            _ => 0,
        }
    }

    fn caret_at_end(&self) -> bool {
        let tf = self.field.field();
        let (caret, anchor) = tf.caret();
        caret == anchor && caret == tf.text().len()
    }

    /// Moves the current result by `nav`, wrapping for Up and Down. True when it changed.
    fn step(&mut self, nav: Nav) -> bool {
        let cursor = self.current.and_then(|i| self.result_line.get(i).copied());
        let next = match (nav, cursor) {
            (Nav::Down, c) => {
                let n = self.sections.nav(c, Nav::Down);
                if n == c || n.is_none() {
                    self.sections.nav(None, Nav::Home)
                } else {
                    n
                }
            }
            (Nav::Up, c) => {
                let n = self.sections.nav(c, Nav::Up);
                if n == c || n.is_none() {
                    self.sections.nav(None, Nav::End)
                } else {
                    n
                }
            }
            (nav, c) => self.sections.nav(c, nav),
        };
        let Some(Line::Row(i)) = next.and_then(|s| self.lines.get(s).copied()) else {
            return false;
        };
        let moved = self.current != Some(i);
        self.current = Some(i);
        self.action = 0;
        self.primary_focus = false;
        self.reveal = true;
        if let Some(s) = self.result_line.get(i) {
            self.sections.scroll = self.sections.reveal(*s);
        }
        moved
    }

    /// A key that is the search's, for the field that has the keyboard: the module's own keys,
    /// as the [module](self) lists them. Anything else is [`Outcome::Unused`], and the caller
    /// gives it to the field's [`FieldInput`](crate::textfield::FieldInput) (and calls
    /// [`edited`](Self::edited) if that reports an edit). While an input method is composing in
    /// the field every key is the field's. A key with Ctrl, Alt or Control held is not the
    /// search's.
    pub fn key(&mut self, key: &KeyName, mods: Mods) -> Outcome {
        if self.field.field().preedit().is_some() || mods.ctrl || mods.alt || mods.control {
            return Outcome::Unused;
        }
        if !self.open {
            return match key {
                KeyName::Down | KeyName::Up => {
                    self.open(self.field_rect, self.area);
                    self.keyboard_tip = true;
                    Outcome::Opened
                }
                KeyName::Escape => Outcome::Leave,
                _ => Outcome::Unused,
            };
        }
        let buttons = if self.results.is_empty() {
            self.empty.as_ref().map_or(0, |e| e.buttons.len())
        } else {
            0
        };
        match key {
            KeyName::Escape => {
                if self.results.is_empty() && self.empty.is_none() && self.text().is_empty() {
                    self.close();
                    return Outcome::Leave;
                }
                if self.action_focus() {
                    self.action = 0;
                    self.primary_focus = false;
                    self.button = None;
                    return Outcome::Redraw;
                }
                self.close();
                self.clear();
                Outcome::Closed
            }
            KeyName::Down | KeyName::Up => {
                self.button = None;
                self.keyboard_tip = true;
                let nav = if *key == KeyName::Down {
                    Nav::Down
                } else {
                    Nav::Up
                };
                self.step(nav);
                Outcome::Redraw
            }
            KeyName::PageDown | KeyName::PageUp => {
                self.button = None;
                self.keyboard_tip = true;
                let nav = if *key == KeyName::PageDown {
                    Nav::PageDown
                } else {
                    Nav::PageUp
                };
                self.step(nav);
                Outcome::Redraw
            }
            KeyName::Enter => {
                if let Some(k) = self.button {
                    return match self.empty.as_ref().and_then(|e| e.buttons.get(k)) {
                        Some((id, _)) => Outcome::Button(*id),
                        None => Outcome::Taken,
                    };
                }
                let Some(f) = self.current.and_then(|i| self.results.get(i)) else {
                    return Outcome::Unused;
                };
                if f.disabled.is_some() {
                    return Outcome::Taken;
                }
                match f.actions.get(self.action) {
                    Some(a) => Outcome::Run {
                        found: f.id,
                        action: a.id,
                    },
                    None => Outcome::Taken,
                }
            }
            KeyName::Tab if !mods.shift => {
                if buttons > 0 {
                    return match self.button {
                        None => {
                            self.button = Some(0);
                            Outcome::Redraw
                        }
                        Some(k) if k + 1 < buttons => {
                            self.button = Some(k + 1);
                            Outcome::Redraw
                        }
                        Some(_) => {
                            self.button = None;
                            Outcome::Unused
                        }
                    };
                }
                let n = self.action_count();
                if self.action_column {
                    if self.primary_focus || n == 0 {
                        self.action = 0;
                        self.primary_focus = false;
                        return Outcome::Unused;
                    }
                    self.action = self.action.checked_sub(1).unwrap_or(n - 1);
                    self.primary_focus = self.action == 0;
                    return Outcome::Redraw;
                }
                if self.action + 1 < n {
                    self.action += 1;
                    Outcome::Redraw
                } else {
                    self.action = 0;
                    Outcome::Unused
                }
            }
            KeyName::Tab => {
                if let Some(k) = self.button {
                    self.button = k.checked_sub(1);
                    return Outcome::Redraw;
                }
                if self.action_column && self.action_focus() {
                    let previous = self.action + 1;
                    self.action = if previous < self.action_count() {
                        previous
                    } else {
                        0
                    };
                    self.primary_focus = false;
                    return Outcome::Redraw;
                }
                if self.action > 0 {
                    self.action -= 1;
                    return Outcome::Redraw;
                }
                Outcome::Unused
            }
            KeyName::Right => {
                if let Some(k) = self.button {
                    if k + 1 < buttons {
                        self.button = Some(k + 1);
                        return Outcome::Redraw;
                    }
                    return Outcome::Taken;
                }
                if self.action > 0 {
                    if self.action_column {
                        self.action -= 1;
                        self.primary_focus = self.action == 0;
                        return Outcome::Redraw;
                    }
                    if self.action + 1 < self.action_count() {
                        self.action += 1;
                        return Outcome::Redraw;
                    }
                    return Outcome::Taken;
                }
                if self.primary_focus {
                    return Outcome::Taken;
                }
                if !self.caret_at_end() {
                    return Outcome::Unused;
                }
                if buttons > 0 {
                    self.button = Some(0);
                    return Outcome::Redraw;
                }
                if self.action_count() >= 2 {
                    self.action = if self.action_column {
                        self.action_count() - 1
                    } else {
                        1
                    };
                    return Outcome::Redraw;
                }
                Outcome::Unused
            }
            KeyName::Left => {
                if let Some(k) = self.button {
                    self.button = k.checked_sub(1);
                    return Outcome::Redraw;
                }
                if self.primary_focus {
                    if self.action_count() < 2 {
                        return Outcome::Taken;
                    }
                    self.primary_focus = false;
                    self.action = 1;
                    return Outcome::Redraw;
                }
                if self.action > 0 {
                    if self.action_column {
                        if self.action + 1 < self.action_count() {
                            self.action += 1;
                            return Outcome::Redraw;
                        }
                        return Outcome::Taken;
                    }
                    self.action -= 1;
                    return Outcome::Redraw;
                }
                Outcome::Unused
            }
            _ => Outcome::Unused,
        }
    }

    // ---- the pointer -------------------------------------------------------------------------

    /// What `x`, `y` is over in the open card, by the last layout.
    fn hit(&self, x: f32, y: f32) -> Over {
        if !self.open || !self.card.contains(x, y) {
            return Over::None;
        }
        if let Some((track, _)) = self.bar()
            && track.contains(x, y)
        {
            return Over::Bar;
        }
        if self.showing_empty() {
            return (0..self.button_rects.len())
                .find(|&k| self.button_rects[k].contains(x, y))
                .map_or(Over::None, Over::Button);
        }
        let Some(s) = self.sections.entry_at(self.list, x, y) else {
            return Over::None;
        };
        let Some(Line::Row(i)) = self.lines.get(s).copied() else {
            return Over::None;
        };
        for k in 0..self.shown_actions(i) {
            if self.action_rect(i, k).is_some_and(|r| r.contains(x, y)) {
                return Over::Action(i, k);
            }
        }
        Over::Row(i)
    }

    /// The pointer moved: updates the hover (a hovered row shows all its actions) and a
    /// scrollbar drag. `over` is true while the point is on the card, so what is under it
    /// ([`popup`](crate::popup)) is not lit. The field is not the card: its hover is the
    /// field's own.
    pub fn route_pointer(&mut self, x: f32, y: f32) -> PointerOutcome {
        let keyboard_tip = std::mem::replace(&mut self.keyboard_tip, false);
        if !x.is_finite() || !y.is_finite() || !self.open {
            return PointerOutcome::new(false, keyboard_tip);
        }
        if let Held::Bar(grab) = self.held {
            let changed = self.drag_bar(y - grab);
            return PointerOutcome::new(true, changed);
        }
        let now = self.hit(x, y);
        let changed = now != self.over || keyboard_tip;
        self.over = now;
        PointerOutcome::new(self.card.contains(x, y), changed)
    }

    fn drag_bar(&mut self, thumb_y: f32) -> bool {
        let Some((track, thumb)) = self.bar() else {
            return false;
        };
        let off = crate::scroll::offset_for_thumb(
            track,
            thumb.h,
            thumb_y,
            self.sections.content() as f32,
            self.list.h,
        );
        self.set_scroll(f64::from(off))
    }

    fn set_scroll(&mut self, to: f64) -> bool {
        let to = self.sections.clamp_scroll(to);
        let changed = (to - self.sections.clamp_scroll(self.sections.scroll)).abs() > f64::EPSILON;
        self.sections.scroll = to;
        changed
    }

    /// The wheel turned by `dy` logical px (positive towards the end) over `x`, `y`: over the
    /// card it scrolls the rows and the turn is the card's, whether or not it could move.
    pub fn route_wheel(&mut self, x: f32, y: f32, dy: f32) -> PointerOutcome {
        let keyboard_tip = std::mem::replace(&mut self.keyboard_tip, false);
        if !x.is_finite() || !y.is_finite() || !self.open || !self.card.contains(x, y) {
            return PointerOutcome::new(false, keyboard_tip);
        }
        let changed = dy.is_finite()
            && self.set_scroll(self.sections.clamp_scroll(self.sections.scroll) + f64::from(dy));
        let over = self.hit(x, y);
        let hover_changed = over != self.over;
        self.over = over;
        PointerOutcome::new(true, changed || hover_changed || keyboard_tip)
    }

    /// A left press at `x`, `y`, by the last layout. On the field it is [`Outcome::Focus`] (pass
    /// the press to the field's input too); on a row, an action, the empty state's button or the
    /// scrollbar it holds the press for [`release`](Self::release) and makes the row current;
    /// elsewhere in the card it is taken; anywhere else, with the list open, it closes the list
    /// and is [`Outcome::Outside`]. With the list closed anywhere but the field it is
    /// [`Outcome::Unused`]. An open list with no results and no empty state closes silently
    /// and leaves an outside press unused.
    pub fn press(&mut self, field: Rect, x: f32, y: f32) -> Outcome {
        self.held = Held::None;
        if !x.is_finite() || !y.is_finite() {
            return Outcome::Unused;
        }
        if field.contains(x, y) {
            return Outcome::Focus;
        }
        if !self.open {
            return Outcome::Unused;
        }
        if self.results.is_empty() && self.empty.is_none() {
            self.close();
            return Outcome::Unused;
        }
        if !self.card.contains(x, y) {
            self.close();
            return Outcome::Outside;
        }
        match self.hit(x, y) {
            Over::Bar => {
                if let Some((track, thumb)) = self.bar() {
                    if thumb.contains(x, y) {
                        self.held = Held::Bar(y - thumb.y);
                    } else {
                        self.drag_bar(y - thumb.h / 2.0);
                        self.held = Held::Bar(thumb.h / 2.0);
                    }
                    let _ = track;
                }
            }
            Over::Row(i) => {
                self.current = Some(i);
                self.action = 0;
                self.primary_focus = false;
                self.held = Held::Row(i);
            }
            Over::Action(i, k) => {
                let rect = self.action_rect_any(i, k).unwrap_or_default();
                let row = self.row_rect(i).unwrap_or_default();
                self.current = Some(i);
                self.action = k;
                self.primary_focus = false;
                self.held = Held::Action(i, k, rect, row);
            }
            Over::Button(k) => {
                self.held = Held::Button(k);
                self.button = Some(k);
            }
            Over::None => return Outcome::Taken,
        }
        Outcome::Redraw
    }

    /// The left button went up at `x`, `y`: a press held on a row, an action or a button chooses
    /// it when the point is still on the same one ([`Outcome::Run`], [`Outcome::Button`]), and a
    /// disabled row only ends the press. An action also requires its row to remain at its
    /// press-time rectangle. A drag of the scrollbar ends. With nothing held it is
    /// [`Outcome::Unused`] (it may be the field's).
    pub fn release(&mut self, x: f32, y: f32) -> Outcome {
        let held = std::mem::replace(&mut self.held, Held::None);
        let on = if x.is_finite() && y.is_finite() {
            self.hit(x, y)
        } else {
            Over::None
        };
        match held {
            Held::None => Outcome::Unused,
            Held::Bar(_) => Outcome::Redraw,
            Held::Row(i) => {
                if matches!(on, Over::Row(j) | Over::Action(j, _) if j == i)
                    && let Some(f) = self.results.get(i)
                {
                    return match (&f.disabled, f.actions.first()) {
                        (None, Some(a)) => Outcome::Run {
                            found: f.id,
                            action: a.id,
                        },
                        _ => Outcome::Redraw,
                    };
                }
                Outcome::Redraw
            }
            Held::Action(i, k, rect, row) => {
                if x.is_finite()
                    && y.is_finite()
                    && (rect.contains(x, y) || on == Over::Action(i, k))
                    && self.row_rect(i) == Some(row)
                    && let Some(f) = self.results.get(i)
                    && let Some(a) = f.actions.get(k)
                {
                    return Outcome::Run {
                        found: f.id,
                        action: a.id,
                    };
                }
                Outcome::Redraw
            }
            Held::Button(k) => {
                if on == Over::Button(k)
                    && let Some((id, _)) = self.empty.as_ref().and_then(|e| e.buttons.get(k))
                {
                    return Outcome::Button(*id);
                }
                Outcome::Redraw
            }
        }
    }

    /// Drops a press under way and chooses nothing, wherever the pointer goes next: for the
    /// window losing the pointer (`PressLost`, `Focus(false)`), where a release would act on what
    /// is under it. The list stays open and the current row where it is. True when a press was
    /// held (draw again).
    ///
    /// One call lets go of every such widget: this is the widget's
    /// [`press::LetGo`](crate::press::LetGo), for the list an application gives
    /// [`press::let_go_all`](crate::press::let_go_all) on a lost press, a lost keyboard and a
    /// change of scale.
    pub fn cancel(&mut self) -> bool {
        !matches!(std::mem::replace(&mut self.held, Held::None), Held::None)
    }

    /// The field lost the keyboard: closes the list and drops a press. True when anything
    /// changed (draw again). Whether the text stays is the caller's call.
    pub fn focus_lost(&mut self) -> bool {
        let held = self.cancel();
        self.close() | held
    }

    /// The entry of the sections at `s`, for tests that check the lines against a plain model.
    #[cfg(test)]
    pub(crate) fn entry_of(&self, s: usize) -> Option<crate::sections::Entry> {
        self.sections.entry(s)
    }

    #[cfg(test)]
    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines
    }

    #[cfg(test)]
    pub(crate) fn hover(&self) -> (Option<usize>, Option<(usize, usize)>) {
        match self.over {
            Over::Row(i) => (Some(i), None),
            Over::Action(i, k) => (None, Some((i, k))),
            _ => (None, None),
        }
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "search_looks_tests.rs"]
mod looks_tests;

#[cfg(all(test, feature = "host"))]
#[path = "search_host_tests.rs"]
mod host;
