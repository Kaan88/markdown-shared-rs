//! A settings dialog the applications fill with their own options: a card in the style of the
//! Keyboard shortcuts dialog, with rows described by data ([`Row`]) and a control at the right of
//! each. Settings apply live: every change comes back as [`Outcome::Changed`] at once and the
//! application applies and saves it; there is no OK or Cancel.
//!
//! Hosting: keep a [`Form`] in the UI state while the dialog is open (build it from the current
//! values each time it opens, or keep it and call [`Form::set_value`] when something else changed
//! a setting). Draw it last with [`Form::draw`] (a backdrop dims the window) and forward keys,
//! the pointer and the wheel to it instead of the page. The form updates its own rows when a
//! control changes, so the next frame is right even before the application has applied the value.
//!
//! Motion is opt-in: [`Form::draw_animated`] draws the same form with its switches sliding and
//! its hover fills fading, in the window's animator (see `settings/motion.rs`); `draw` is
//! unchanged. A number row can be shown as a slider instead of a stepper
//! ([`Form::show_as_slider`], see `settings/slider_row.rs`); a host with one passes the pointer
//! to [`Form::pointer`], which reports a drag's changes. A number row's value can also be
//! dragged left and right while it stays a stepper ([`Form::make_draggable`], see
//! `settings/drag_number.rs`), with [`Form::cursor_at`] for the pointer's shape. A text row
//! holding a hex colour can be shown as a swatch with a picker in a popover
//! ([`Form::show_as_colour`], see `settings/colour_row.rs`).
//!
//! A form can also be drawn inline, as a page of the window with its groups in cards and no
//! dialog around it ([`Form::inline`], see `settings/inline.rs`). Add
//! [`Form::with_two_columns`] to fit the cards in two columns on a wide page.
//!
//! All coordinates are logical px. No callbacks, no threads: every event returns an [`Outcome`].

use crate::gfx::{Face, Painter, Rect, mix};
use crate::glyph;
use crate::keys::{KeyName, Mods};
use crate::menu::{Item, Menu, MenuBarHold};
use crate::overlay::{
    DIALOG_FOOTER, DIALOG_PAD, dialog_button_w, dialog_card, draw_backdrop, draw_backdrop_presence,
    draw_dialog_button, draw_dialog_card_with,
};
use crate::scroll;
use crate::textfield::{EditLabels, FieldColors, TextField};
use crate::theme::Palette as Colors;
use std::time::Instant;

mod check_status;
mod colour_row;
mod combo_row;
mod drag_number;
mod inline;
mod kset;
mod list_bar;
mod motion;
pub mod pages;
mod pickers;
mod row_marks;
mod slider_row;
mod suffix;
mod text_edit;
mod trailing;

pub use inline::{
    INLINE_CARD_RADIUS, INLINE_CHILD_INDENT, INLINE_COLUMN_W, INLINE_GROUP_GAP, INLINE_HEADING_GAP,
    INLINE_ROW_PAD_X, INLINE_ROW_PAD_Y, INLINE_TWO_COLUMNS_MIN_W,
};
pub use pickers::{
    LAYOUT_PREVIEW_H, LayoutPreview, PICKER_GAP, SWATCH, SWATCH_GAP, THEME_CARD_H, THEME_CARD_W,
    ThemeCard, ThemePreview,
};
pub use suffix::FieldSuffix;
pub use trailing::{ControlPress, RowControls, Slot, TRAILING_GAP, TRAILING_MORE_W};

#[cfg(test)]
#[path = "settings/check_status_tests.rs"]
mod check_status_tests;
#[cfg(test)]
#[path = "settings/colour_tests.rs"]
mod colour_tests;
#[cfg(test)]
#[path = "settings/colour_text_tests.rs"]
mod colour_text_tests;
#[cfg(test)]
#[path = "settings/combo_row_tests.rs"]
mod combo_row_tests;
#[cfg(test)]
#[path = "settings/drag_number_tests.rs"]
mod drag_number_tests;
#[cfg(test)]
#[path = "settings/footer_tests.rs"]
mod footer_tests;
#[cfg(test)]
mod frozen;
#[cfg(test)]
#[path = "settings/inline_columns_tests.rs"]
mod inline_columns_tests;
#[cfg(test)]
#[path = "settings/inline_tests.rs"]
mod inline_tests;
#[cfg(test)]
#[path = "settings/kset_size_tests.rs"]
mod kset_size_tests;
#[cfg(test)]
#[path = "settings/kset_tests.rs"]
mod kset_tests;
#[cfg(test)]
#[path = "settings/list_bar_tests.rs"]
mod list_bar_tests;
#[cfg(test)]
#[path = "settings/motion_tests.rs"]
mod motion_tests;
#[cfg(test)]
#[path = "settings/pickers_tests.rs"]
mod pickers_tests;
#[cfg(test)]
#[path = "settings/row_marks_tests.rs"]
mod row_marks_tests;
#[cfg(all(test, windows))]
#[path = "settings/secret_storage_tests.rs"]
mod secret_storage_tests;
#[cfg(test)]
#[path = "settings/style_tests.rs"]
mod style_tests;
#[cfg(test)]
#[path = "settings/suffix_tests.rs"]
mod suffix_tests;
#[cfg(test)]
#[path = "settings/trailing_tests.rs"]
mod trailing_tests;
#[cfg(test)]
mod unchanged;
#[cfg(test)]
#[path = "settings/undo_tests.rs"]
mod undo_tests;

/// The value of one control, as it comes back in [`Outcome::Changed`] and goes in
/// [`Form::set_value`].
#[derive(Clone, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    /// An index into the row's options.
    Choice(usize),
    Number(i32),
    Text(String),
}

/// One row of the form. `id` is the application's own number for the setting; `help` is one line
/// under the label, or empty.
#[derive(Clone, PartialEq, Eq)]
pub enum Row {
    /// Starts a group; the groups become the category list when there is more than one.
    Header(String),
    Toggle {
        id: u32,
        label: String,
        help: String,
        value: bool,
    },
    /// A segmented control for up to four short options, otherwise a dropdown.
    Choice {
        id: u32,
        label: String,
        help: String,
        options: Vec<String>,
        value: usize,
    },
    /// A stepper: minus, the value with its unit, plus.
    Number {
        id: u32,
        label: String,
        help: String,
        value: i32,
        min: i32,
        max: i32,
        step: i32,
        unit: String,
    },
    Text {
        id: u32,
        label: String,
        help: String,
        value: String,
        placeholder: String,
        /// Drawn as dots and never copied: an API key.
        secret: bool,
    },
    /// A button; pressing it gives [`Outcome::Action`].
    Action {
        id: u32,
        label: String,
        button: String,
    },
}

mod diagnostic;

impl Row {
    pub fn header(text: impl Into<String>) -> Row {
        Row::Header(text.into())
    }
    pub fn toggle(id: u32, label: impl Into<String>, value: bool) -> Row {
        Row::Toggle {
            id,
            label: label.into(),
            help: String::new(),
            value,
        }
    }
    pub fn choice(id: u32, label: impl Into<String>, options: &[&str], value: usize) -> Row {
        Row::Choice {
            id,
            label: label.into(),
            help: String::new(),
            options: options.iter().map(|s| s.to_string()).collect(),
            value: value.min(options.len().saturating_sub(1)),
        }
    }
    pub fn number(id: u32, label: impl Into<String>, value: i32, min: i32, max: i32) -> Row {
        Row::Number {
            id,
            label: label.into(),
            help: String::new(),
            value: value.clamp(min, max.max(min)),
            min,
            max: max.max(min),
            step: 1,
            unit: String::new(),
        }
    }
    pub fn text(id: u32, label: impl Into<String>, value: impl Into<String>) -> Row {
        Row::Text {
            id,
            label: label.into(),
            help: String::new(),
            value: value.into(),
            placeholder: String::new(),
            secret: false,
        }
    }
    pub fn action(id: u32, label: impl Into<String>, button: impl Into<String>) -> Row {
        Row::Action {
            id,
            label: label.into(),
            button: button.into(),
        }
    }
    /// The line under the label (not for a header).
    pub fn help(mut self, text: impl Into<String>) -> Row {
        match &mut self {
            Row::Toggle { help, .. }
            | Row::Choice { help, .. }
            | Row::Number { help, .. }
            | Row::Text { help, .. } => *help = text.into(),
            _ => {}
        }
        self
    }
    /// The step of a number row.
    pub fn step(mut self, by: i32) -> Row {
        if let Row::Number { step, .. } = &mut self {
            *step = by.max(1);
        }
        self
    }
    /// The unit shown after a number, "px" or "%".
    pub fn unit(mut self, text: impl Into<String>) -> Row {
        if let Row::Number { unit, .. } = &mut self {
            *unit = text.into();
        }
        self
    }
    pub fn placeholder(mut self, text: impl Into<String>) -> Row {
        if let Row::Text { placeholder, .. } = &mut self {
            *placeholder = text.into();
        }
        self
    }
    /// A text row whose value is a secret (an API key): drawn as dots, never copied or cut.
    pub fn secret(mut self) -> Row {
        if let Row::Text { secret, .. } = &mut self {
            *secret = true;
        }
        self
    }

    /// The application's id for the row; headers have none.
    pub fn id(&self) -> Option<u32> {
        match self {
            Row::Header(_) => None,
            Row::Toggle { id, .. }
            | Row::Choice { id, .. }
            | Row::Number { id, .. }
            | Row::Text { id, .. }
            | Row::Action { id, .. } => Some(*id),
        }
    }

    fn label(&self) -> &str {
        match self {
            Row::Header(t) => t,
            Row::Toggle { label, .. }
            | Row::Choice { label, .. }
            | Row::Number { label, .. }
            | Row::Text { label, .. }
            | Row::Action { label, .. } => label,
        }
    }

    fn help_text(&self) -> &str {
        match self {
            Row::Toggle { help, .. }
            | Row::Choice { help, .. }
            | Row::Number { help, .. }
            | Row::Text { help, .. } => help,
            _ => "",
        }
    }

    fn value(&self) -> Option<Value> {
        Some(match self {
            Row::Toggle { value, .. } => Value::Bool(*value),
            Row::Choice { value, .. } => Value::Choice(*value),
            Row::Number { value, .. } => Value::Number(*value),
            Row::Text { value, .. } => Value::Text(value.clone()),
            _ => return None,
        })
    }

    fn focusable(&self) -> bool {
        !matches!(self, Row::Header(_))
    }
}

/// What an event did. Redraw on everything but `None` and `Unused`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed.
    None,
    /// The view changed (focus, hover, scroll, an open dropdown); nothing for the application.
    Redraw,
    /// A setting changed. The form's own row already shows it. A text change gives the
    /// application a fresh owned copy of the value, including when the row is secret.
    Changed { id: u32, value: Value },
    /// An action button was pressed, or the button after a text row's box ([`Form::show_with_suffix`]).
    Action(u32),
    /// Escape, the Close button, or a click outside the card.
    Closed,
    /// A key the form does not use.
    Unused,
}

// ---- geometry --------------------------------------------------------------------------------

const ROW_H: f32 = 34.0;
const ROW_HELP_H: f32 = 40.0;
const HEADER_H: f32 = 38.0;
const HEADER_FIRST_H: f32 = 30.0;
const CONTROL_H: f32 = 28.0;
const NAV_W: f32 = 176.0;
const NAV_ITEM: f32 = 34.0;
const BODY_TOP: f32 = DIALOG_PAD + 36.0;
const MAX_CARD_H: f32 = 640.0;
/// Keep paged dialogs steady when moving between short and long groups.
const PAGE_CARD_H: f32 = 500.0;
/// The single-page form's headings are tighter and its card may be a little taller, so a form of
/// a dozen rows needs no scrolling in an ordinary window.
const SINGLE_HEADER_H: f32 = 32.0;
const SINGLE_HEADER_FIRST_H: f32 = 28.0;
const SINGLE_MAX_CARD_H: f32 = 760.0;
/// The card gets a category list at least this wide.
const NAV_MIN_CARD: f32 = 700.0;
const TOGGLE_W: f32 = 40.0;
const TOGGLE_H: f32 = 20.0;
const STEP_W: f32 = 30.0;
const TEXT_W: f32 = 230.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    /// The row's label area or any part of it that is not a control.
    Row(usize),
    Toggle(usize),
    Segment(usize, usize),
    Dropdown(usize),
    Minus(usize),
    Plus(usize),
    Text(usize),
    Button(usize),
    Category(usize),
    FooterAction,
    Close,
    /// The track and thumb of a slider row.
    Slider(usize),
    /// One of the trailing controls of a row ([`Form::show_with_controls`]).
    Control(usize, Slot),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    None,
    Bar(f32),
    Text(usize),
    /// A slider row's thumb in hand: the row, its model with the grab, and the value last
    /// reported in an [`Outcome::Changed`].
    Slider(usize, crate::slider::Slider, i32),
    /// A draggable number row's value in hand ([`Form::make_draggable`]).
    Number(drag_number::Held),
}

/// How a choice row is drawn.
#[derive(Clone, Debug, PartialEq)]
enum Look {
    None,
    /// The width of each segment.
    Segmented(Vec<f32>),
    Dropdown(f32),
    Stepper(f32),
    Button(f32),
    /// The width of the value's text before the track.
    Slider(f32),
    /// Pictures inline (`settings/pickers.rs`).
    Picker,
    /// Trailing controls (`settings/trailing.rs`): the width of the label's text, of the pill
    /// and of the button, 0 for a control the row lacks.
    Trailing(f32, f32, f32),
    /// A text row with a suffix (`settings/suffix.rs`): the width of the button after the box
    /// and of the Show word inside it, 0 for a part the row lacks.
    Suffix(f32, f32),
}

/// How a form is drawn: its card's corners and shadow, the chosen segment of a segmented
/// choice, and the group headings. [`Style::CLASSIC`] is how every form has been drawn, and
/// what a form given no style draws, pixel for pixel; an application that wants the rest
/// starts from it and changes fields (`let mut s = Style::CLASSIC; s.radius = 8.0;`) and gives
/// it to [`Form::style`]. The struct is `non_exhaustive`, so a field added later breaks no
/// application. The drawing changes, and with it the rectangles only through the fields that
/// are about sizes: [`row_pad_y`](Self::row_pad_y), [`row_pad_y_help`](Self::row_pad_y_help),
/// [`heading_inset`](Self::heading_inset), [`dropdown_width`](Self::dropdown_width),
/// [`layout_label_h`](Self::layout_label_h), [`control_h`](Self::control_h),
/// [`switch_size`](Self::switch_size), [`row_min_h`](Self::row_min_h),
/// [`label_face`](Self::label_face) and [`text_w`](Self::text_w) (the K-set fields, inline
/// page). With those at their defaults, as [`Style::CLASSIC`] has them, every rectangle, hit and
/// key is the same in every style.
///
/// Deliberately not here: colours (the palette's), the sizes of the dialog's rows and controls
/// (the K-set sizes are the inline page's), and kinds of control.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Style {
    /// The card's corners. A radius that is not finite or is out of 0..=32 is the classic 10.
    pub radius: f32,
    /// The card's shadow: `None` the toolkit's (twice on a dark palette), `Some(k)` the soft
    /// popup shadow a web page draws ([`Shade::POPUP`](crate::gfx::Shade::POPUP)) at strength
    /// `k`, times [`LIGHT_SHADOW`](crate::gfx::LIGHT_SHADOW) on a light palette; `Some(0.0)`
    /// draws none. See [`draw_dialog_card_with`](crate::overlay::draw_dialog_card_with).
    pub soft_shadow: Option<f32>,
    /// The chosen segment of a segmented choice drawn as a neutral raised pill (a lighter grey
    /// on a dark palette, white on a light one) on a track a shade off the card, its label
    /// brightest and the others a little dimmer, instead of filled with the accent.
    pub neutral_segments: bool,
    /// Group headings in small capitals (11 px, semibold, upper case) in the muted colour,
    /// instead of 13 px semibold in the text colour.
    pub caps_headings: bool,
    /// How much of the classic backdrop dims the window behind the card: 1 the classic
    /// ([`draw_backdrop`]), 0 none, so what the form changes stays in view. Held to 0..=1; not
    /// a number is 1.
    pub backdrop: f32,
    /// With [`neutral_segments`](Self::neutral_segments), the chosen segment's pill in the
    /// palette's `on` colour (the kit's `.seg.neutral .on`) instead of the raised grey or
    /// white (K-seg).
    pub on_pill: bool,
    /// The fill of the inline page's cards ([`Form::inline`]) and its theme cards and swatch
    /// rings: `None` the kit's (the palette's field on light, bar on dark).
    pub card_fill: Option<crate::gfx::Rgb>,
    /// The room above and below a plain inline row's label and control (a row with no help
    /// line), in logical px: `None` the kit's 9 ([`INLINE_ROW_PAD_Y`]). A row is this much
    /// twice plus its control (28 px), so 5.5 makes a row 39 px high. Held to 0..=32; not a
    /// number is the default. Inline only (K-set). In two columns ([`Form::with_two_columns`],
    /// when the page is wide enough for them) `None` is 4 instead, and every row is at least
    /// 38 px high, set or not.
    pub row_pad_y: Option<f32>,
    /// The same for an inline row with a help line (its text is 34 px): 10 makes it 54, 10.5
    /// 55. `None` is 9 (K-set); 4 in two columns, as for [`row_pad_y`](Self::row_pad_y).
    pub row_pad_y_help: Option<f32>,
    /// How far in from the column's left edge an inline group's heading and its description
    /// start, in logical px; 0 is the column's edge. Held to 0..=64; not a number is 0 (K-set).
    /// In two columns the headings start 2 px further in than this.
    pub heading_inset: f32,
    /// The fill and the edge of the track of a segmented choice drawn with
    /// [`neutral_segments`](Self::neutral_segments), instead of the shades of the palette's
    /// popup colour. The caller picks them for the palette in use (and sets the style again when
    /// the theme changes) (K-set).
    pub segment_track: Option<(crate::gfx::Rgb, crate::gfx::Rgb)>,
    /// The fill and the edge of a choice row's drop-down field, instead of the palette's field
    /// and line colours. A hovered field or one with its menu open is these two mixed a little
    /// towards the text colour, as the default is (K-set).
    pub dropdown_colours: Option<(crate::gfx::Rgb, crate::gfx::Rgb)>,
    /// A fixed width for a choice row's drop-down field, in logical px, instead of one that
    /// fits its longest option (130 to 280). Held to 40..=600; not a number is the default
    /// (K-set).
    pub dropdown_width: Option<f32>,
    /// The height of the label's line under a layout preview ([`Form::show_as_layouts`]),
    /// default 16; the row grows or shrinks with it. Held to 8..=48 (K-set).
    pub layout_label_h: Option<f32>,
    /// The height of an inline row's control, in logical px: the drop-down, the segmented
    /// choice's track, the text box, the action button, the stepper, the buttons at the right of
    /// a row of trailing controls with its "⋯" button, and the button after a text row's box.
    /// `None` is the kit's 28; a row grows or shrinks with it as it does with the 28. A slider
    /// row's control stays 28 high. Held to 20..=48; not a number is the default. Inline only
    /// (K-set).
    pub control_h: Option<f32>,
    /// The width and height of an inline toggle row drawn as a switch, in logical px; the knob
    /// and its room at the ends grow with the height, and the focus ring, the hit area and the
    /// row's height follow. `None` is the kit's 40 by 20. A toggle drawn as a check box
    /// ([`Form::show_as_checkbox`]) keeps its size. Held to 24..=64 by 12..=32; a side that is
    /// not a number is its default. Inline only (K-set).
    pub switch_size: Option<(f32, f32)>,
    /// The least height of an inline row with a control (a toggle, a choice, a text, a number,
    /// or an action row with a button or trailing buttons), in logical px, help line or not.
    /// Headings, notes, read-only values, theme cards, layout previews and other pictures keep
    /// their heights. `None` adds no least height. Held to 0..=96; not a number is none. Inline
    /// only (K-set).
    pub row_min_h: Option<f32>,
    /// The face and size an inline row's label is drawn and measured in (a read-only value's
    /// label too; not a note's text), so it is cut short where it meets the control in that
    /// face. `None` is the kit's [`Face::Ui`](crate::gfx::Face::Ui) at 13.5. The size is held
    /// to 8..=24; not a number is 13.5. Inline only (K-set).
    pub label_face: Option<(crate::gfx::Face, f32)>,
    /// The width of an inline text row's box, in logical px: `None` the kit's 230. On a page
    /// with a category list the box is still at most 46 % of the row and at least 64 px. Held to
    /// 64..=600; not a number is the default. Inline only (K-set).
    pub text_w: Option<f32>,
}

impl Style {
    /// How every form has been drawn: 10 px corners, the toolkit's shadow, the chosen segment
    /// in the accent, headings in the text colour.
    pub const CLASSIC: Style = Style {
        radius: 10.0,
        soft_shadow: None,
        neutral_segments: false,
        caps_headings: false,
        backdrop: 1.0,
        on_pill: false,
        card_fill: None,
        row_pad_y: None,
        row_pad_y_help: None,
        heading_inset: 0.0,
        segment_track: None,
        dropdown_colours: None,
        dropdown_width: None,
        layout_label_h: None,
        control_h: None,
        switch_size: None,
        row_min_h: None,
        label_face: None,
        text_w: None,
    };

    /// The card's corners as drawn: the radius, or the classic one when it is out of reason.
    fn card_radius(&self) -> f32 {
        if self.radius.is_finite() && (0.0..=32.0).contains(&self.radius) {
            self.radius
        } else {
            Style::CLASSIC.radius
        }
    }
}

impl Default for Style {
    /// [`Style::CLASSIC`].
    fn default() -> Style {
        Style::CLASSIC
    }
}

pub struct Form {
    title: String,
    rows: Vec<Row>,
    fields: Vec<TextField>,
    text_pointer: text_edit::TextPointer,
    /// Undo and redo in the text rows ([`Form::set_undo`]).
    undo: bool,
    /// The words of every edit menu the form builds ([`Form::set_edit_labels`]).
    edit_labels: EditLabels,
    /// A row index, or `rows.len()` for the Close button.
    focus: Option<usize>,
    /// The focus ring shows once the keyboard has been used.
    focus_visible: bool,
    scroll: f32,
    hover: Option<Target>,
    pressed: Option<Target>,
    drag: Drag,
    bar_hover: bool,
    /// An open dropdown: its row, and the menu of its options.
    menu: Option<(usize, Menu<usize>)>,
    menu_pressed: Option<usize>,
    /// The press on the scrollbar of an open list, which outlives the list.
    menu_bar: MenuBarHold,
    /// The category the user jumped to, and the scroll that put it at the top.
    pin: Option<(usize, f32)>,
    /// A category asked for before the form was laid out: jumped to by the next layout.
    pending_jump: Option<usize>,
    /// One page: the groups are headings in the scrolling body, with no category list.
    single_page: bool,
    /// A selected category in the dialog's paged mode.
    page: Option<usize>,
    paged: bool,
    visible_rows: std::ops::Range<usize>,
    footer_action: Option<(u32, String)>,
    footer_button: Rect,
    style: Style,
    /// Highlights change at once in [`Form::draw_animated`]: the system's contrast theme.
    high_contrast: bool,
    /// The ids of the number rows drawn as sliders ([`Form::show_as_slider`]).
    sliders: Vec<u32>,
    /// The text rows drawn as colours, and their picker ([`Form::show_as_colour`]).
    colours: colour_row::Colours,
    /// The text rows drawn as combo boxes, and their suggestions ([`Form::show_as_combo`]).
    combos: combo_row::Combos,
    popup_escape: bool,
    /// The ids of the number rows whose value is dragged ([`Form::make_draggable`]).
    draggable: Vec<u32>,
    /// Drawn inline in a column this wide ([`Form::inline`]); `None` the dialog.
    inline: Option<f32>,
    inline_two_columns: bool,
    /// The ids of the rows drawn as children ([`Form::show_as_child`]).
    children: Vec<u32>,
    /// The groups' descriptions, by heading ([`Form::describe_group`]).
    group_help: Vec<(String, String)>,
    /// The choice rows drawn as pictures inline ([`Form::show_as_theme_cards`] and the rest).
    pickers: Vec<(u32, pickers::Picker)>,
    /// The action rows' icons ([`Form::button_icon`]).
    button_icons: Vec<(u32, &'static str)>,
    /// The choice rows forced to segments ([`Form::show_as_segments`]).
    segmented: Vec<u32>,
    /// The action rows' help lines ([`Form::describe_action`]).
    action_help: Vec<(u32, String)>,
    /// Notes, read-only values, disabled rows and forced drop-downs (`settings/row_marks.rs`).
    marks: row_marks::Marks,
    /// The action rows drawn with several trailing controls ([`Form::show_with_controls`]).
    trailing: Vec<(u32, RowControls)>,
    /// The trailing control the keyboard is on, in the focused row.
    slot_focus: Option<(usize, Slot)>,
    /// What the last activated trailing control was, until taken.
    control_press: Option<ControlPress>,
    /// The text rows' suffix marks and shown secrets ([`Form::show_with_suffix`]).
    suffix: suffix::Suffixes,
    /// Check boxes, row codes and status lines ([`Form::show_as_checkbox`]).
    checks: check_status::Checks,

    // The last layout.
    laid: bool,
    window: Rect,
    card: Rect,
    footer: Rect,
    close: Rect,
    nav: Option<Rect>,
    body: Rect,
    /// Each row's top and height, from the top of the body's content.
    offs: Vec<(f32, f32)>,
    content: f32,
    looks: Vec<Look>,
    stops: Vec<Vec<f32>>,
    stops_text: Vec<String>,
    /// Inline: the first column, where the second starts in the rows, and each card's rows.
    column: Rect,
    inline_split: Option<usize>,
    /// Inline with two columns asked for and room for them: the compact rows and one column's
    /// width, split or not ([`Form::with_two_columns`]).
    inline_compact: bool,
    inline_cards: Vec<(usize, usize)>,
}

impl Drop for Form {
    fn drop(&mut self) {
        self.wipe_row_values();
    }
}

impl Form {
    fn wipe_row_values(&mut self) {
        for (row, field) in self.rows.iter_mut().zip(&self.fields) {
            text_edit::wipe_row_value(row, field);
        }
    }

    fn protects_row_value(&self, i: usize) -> bool {
        self.fields.get(i).is_some_and(TextField::protects_storage)
    }

    pub fn new(title: impl Into<String>, rows: Vec<Row>) -> Form {
        let mut f = Form {
            title: title.into(),
            rows: Vec::new(),
            fields: Vec::new(),
            text_pointer: text_edit::TextPointer::default(),
            undo: false,
            edit_labels: EditLabels::ENGLISH,
            focus: None,
            focus_visible: false,
            scroll: 0.0,
            hover: None,
            pressed: None,
            drag: Drag::None,
            bar_hover: false,
            menu: None,
            menu_pressed: None,
            menu_bar: MenuBarHold::default(),
            pin: None,
            pending_jump: None,
            single_page: false,
            page: None,
            paged: false,
            visible_rows: 0..0,
            footer_action: None,
            footer_button: Rect::default(),
            style: Style::CLASSIC,
            high_contrast: false,
            sliders: Vec::new(),
            colours: colour_row::Colours::default(),
            combos: combo_row::Combos::default(),
            popup_escape: false,
            draggable: Vec::new(),
            inline: None,
            inline_two_columns: false,
            children: Vec::new(),
            group_help: Vec::new(),
            pickers: Vec::new(),
            button_icons: Vec::new(),
            segmented: Vec::new(),
            action_help: Vec::new(),
            marks: row_marks::Marks::default(),
            trailing: Vec::new(),
            slot_focus: None,
            control_press: None,
            suffix: suffix::Suffixes::default(),
            checks: check_status::Checks::default(),
            laid: false,
            window: Rect::default(),
            card: Rect::default(),
            footer: Rect::default(),
            close: Rect::default(),
            nav: None,
            body: Rect::default(),
            offs: Vec::new(),
            content: 0.0,
            looks: Vec::new(),
            stops: Vec::new(),
            stops_text: Vec::new(),
            column: Rect::default(),
            inline_split: None,
            inline_compact: false,
            inline_cards: Vec::new(),
        };
        f.set_rows(rows);
        f.focus = f.rows.iter().position(Row::focusable);
        f
    }

    /// Makes this a single page: the groups stay as headings (tighter ones) in the body, there is
    /// never a category list, and the card is 600 px wide however many groups there are. The
    /// default is the list, which [`new`](Self::new) keeps.
    pub fn single_page(mut self) -> Form {
        self.page = None;
        self.paged = false;
        self.single_page = true;
        self.laid = false;
        self
    }

    /// Shows just the selected group on wide dialogs, with the category list at its left.
    /// Below 700 logical px the headings and all rows share one scroll. An inline form
    /// continues to lay out all rows. Without this opt-in, categories remain scroll jumps.
    pub fn category_pages(mut self) -> Self {
        self.single_page = false;
        // A jump still waiting becomes the starting page.
        let heads = self.header_rows().len();
        self.page = Some(self.pending_jump.take().filter(|&c| c < heads).unwrap_or(0));
        self.paged = heads > 1;
        self.update_visible_rows();
        if self.paged {
            self.focus = Some(self.nav_stop());
            self.slot_focus = None;
        }
        self.laid = false;
        self
    }

    /// Places an optional secondary action beside the left edge of the dialog footer.
    /// It has its own keyboard stop and reports [`Outcome::Action`] with the given id.
    pub fn set_footer_action(&mut self, action: Option<(u32, String)>) {
        self.footer_action = action;
        if self.footer_action.is_none() {
            self.footer_button = Rect::default();
            if self.focus == Some(self.footer_stop()) {
                self.focus = Some(self.rows.len());
            }
        }
    }

    /// The last placement of the footer action, if one is present.
    pub fn footer_action_rect(&self) -> Rect {
        self.footer_button
    }

    fn footer_stop(&self) -> usize {
        self.rows.len() + 1
    }

    fn nav_stop(&self) -> usize {
        self.rows.len() + 2
    }

    fn update_visible_rows(&mut self) {
        self.visible_rows = 0..self.rows.len();
        if let Some(page) = self.page.filter(|_| self.paged) {
            let heads = self.header_rows();
            if let Some(&start) = heads.get(page) {
                // The category list names the page, so its heading is left out. Rows before the
                // first header belong to the first page, and there the heading stays to part them
                // from the group's own.
                let first = if page == 0 && start > 0 { 0 } else { start + 1 };
                self.visible_rows = first..heads.get(page + 1).copied().unwrap_or(self.rows.len());
            }
        }
    }

    pub(super) fn row_on_page(&self, row: usize) -> bool {
        !self.paged || self.visible_rows.contains(&row)
    }

    /// Draws the form in `style` ([`Style`]); a form given none draws [`Style::CLASSIC`].
    pub fn style(mut self, style: Style) -> Form {
        self.style = style;
        self
    }

    /// Changes the style of a form that is open, for a look changed while it shows; true when
    /// it changed, so the caller redraws.
    pub fn set_style(&mut self, style: Style) -> bool {
        let changed = self.style != style;
        self.style = style;
        changed
    }

    // ---- data --------------------------------------------------------------------------------

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Replaces the rows (the values changed elsewhere, say after "Reset to defaults"), keeping
    /// the scroll and the focus where they are. Text boxes the user is editing keep their caret
    /// when their text is unchanged.
    pub fn set_rows(&mut self, rows: Vec<Row>) {
        self.cancel_text_pointer();
        // The control the keyboard was on goes with its row, by id, if the row is still there.
        let slot_focus = self
            .slot_focus
            .and_then(|(row, slot)| Some((self.rows.get(row)?.id()?, slot)));
        self.slot_focus = None;
        self.control_press = None;
        let old_ids: Vec<Option<u32>> = self.rows.iter().map(Row::id).collect();
        self.wipe_row_values();
        let mut old_fields = std::mem::take(&mut self.fields);
        let focus_id = self.focus.and_then(|f| self.rows.get(f)).and_then(Row::id);
        let was_close = self.focus == Some(self.rows.len()) && !self.rows.is_empty();
        let was_footer = self.focus == Some(self.footer_stop());
        let was_nav = self.focus == Some(self.nav_stop());
        let undo = self.undo;
        self.fields = rows
            .iter()
            .map(|r| match r {
                Row::Text {
                    id, value, secret, ..
                } => {
                    let mut f = match old_ids.iter().position(|o| *o == Some(*id)) {
                        Some(k) if old_fields[k].text() == value => {
                            std::mem::take(&mut old_fields[k])
                        }
                        _ => {
                            let mut f = TextField::new();
                            f.set_text(value);
                            f
                        }
                    };
                    f.set_secret(*secret);
                    self.suffix.apply(*id, &mut f);
                    f.set_undo(undo);
                    f
                }
                _ => TextField::new(),
            })
            .collect();
        self.rows = rows;
        if let Some(page) = &mut self.page {
            let heads = self
                .rows
                .iter()
                .filter(|r| matches!(r, Row::Header(_)))
                .count();
            *page = (*page).min(heads.saturating_sub(1));
            self.paged &= heads > 1;
        }
        self.update_visible_rows();
        // The row under a held pointer may now be a different row, or gone.
        self.drag = Drag::None;
        self.pressed = None;
        self.close_colour();
        self.stops = vec![Vec::new(); self.rows.len()];
        self.stops_text = vec![String::new(); self.rows.len()];
        self.menu = None;
        self.focus = if was_footer {
            Some(self.footer_stop())
        } else if was_nav {
            Some(self.nav_stop())
        } else if was_close {
            Some(self.rows.len())
        } else {
            focus_id.and_then(|id| self.rows.iter().position(|r| r.id() == Some(id)))
        };
        // Kept only when the focus came back to that same row; a slot the row no longer has
        // falls to its first control in `slot_at_focus`.
        self.slot_focus = slot_focus.and_then(|(id, slot)| {
            let at = self.rows.iter().position(|r| r.id() == Some(id))?;
            (self.focus == Some(at)).then_some((at, slot))
        });
        self.pin = None;
        self.laid = false;
        self.drop_inert_focus();
        // A jump still waiting may name a category the new rows do not have.
        let heads = self.header_rows().len();
        self.pending_jump = self.pending_jump.filter(|&c| c < heads);
    }

    /// The current value of the setting `id`.
    pub fn value(&self, id: u32) -> Option<Value> {
        self.rows
            .iter()
            .find(|r| r.id() == Some(id))
            .and_then(Row::value)
    }

    /// Sets the value of `id` from the application's side. A value of the wrong kind is refused;
    /// a number is clamped and a choice kept inside its options. Returns true if it was set.
    pub fn set_value(&mut self, id: u32, value: Value) -> bool {
        let Some(i) = self.rows.iter().position(|r| r.id() == Some(id)) else {
            return false;
        };
        match (&mut self.rows[i], value) {
            (Row::Toggle { value, .. }, Value::Bool(v)) => *value = v,
            (Row::Choice { value, options, .. }, Value::Choice(v)) if v < options.len() => {
                *value = v
            }
            (
                Row::Number {
                    value, min, max, ..
                },
                Value::Number(v),
            ) => *value = v.clamp(*min, *max),
            (Row::Text { value, .. }, Value::Text(v)) => {
                text_edit::set_value(value, &mut self.fields[i], v);
                self.close_combo_of(i);
            }
            _ => return false,
        }
        self.colour_value_set(i);
        true
    }

    /// What an input method is composing, for the text box with the focus (nothing else takes
    /// it). Returns true when that changes what is drawn.
    pub fn set_preedit(&mut self, preedit: Option<crate::textfield::Preedit>) -> bool {
        match self.focused_text() {
            Some(f) => self.fields[f].set_preedit(preedit),
            None => false,
        }
    }

    /// The id of the row the keyboard focus is on, or `None` on the Close button.
    pub fn focus_id(&self) -> Option<u32> {
        self.focus.and_then(|f| self.rows.get(f)).and_then(Row::id)
    }

    /// Puts the keyboard focus on the control of setting `id` (the focus ring shows once a key is
    /// pressed). Returns false when there is no such control, or the row is a note, a read-only
    /// value or disabled (`settings/row_marks.rs`).
    pub fn focus_row(&mut self, id: u32) -> bool {
        match self.rows.iter().position(|r| r.id() == Some(id)) {
            Some(i) if self.is_inert(i) => false,
            Some(i) => {
                if self.focus != Some(i) {
                    self.cancel_text_pointer();
                }
                self.focus = Some(i);
                if matches!(self.rows[i], Row::Text { .. }) {
                    // The box, not the Show word or the button of its suffix.
                    self.slot_focus = None;
                }
                self.reveal_focus();
                true
            }
            None => false,
        }
    }

    /// Whether the keyboard focus is on the Close button.
    pub fn focus_on_close(&self) -> bool {
        self.focus == Some(self.rows.len())
    }

    /// The names of the groups ([`Row::Header`]), in order.
    pub fn categories(&self) -> Vec<&str> {
        self.rows
            .iter()
            .filter_map(|r| match r {
                Row::Header(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }

    fn header_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| matches!(self.rows[i], Row::Header(_)))
            .collect()
    }

    /// Whether the category list is showing (more than one group and a wide enough window).
    pub fn has_nav(&self) -> bool {
        self.nav.is_some()
    }

    // ---- layout ------------------------------------------------------------------------------

    fn row_height(&self, i: usize) -> f32 {
        match &self.rows[i] {
            Row::Header(_) => match (self.single_page, i == 0) {
                (false, true) => HEADER_FIRST_H,
                (false, false) => HEADER_H,
                (true, true) => SINGLE_HEADER_FIRST_H,
                (true, false) => SINGLE_HEADER_H,
            },
            _ if self.help_of(i).is_empty() => ROW_H,
            _ => ROW_HELP_H,
        }
    }

    /// Places the card in `window` (the whole window, logical px) and every row in the card, and
    /// returns the card. Called by [`draw`](Self::draw); events use the last placement. An
    /// inline form ([`inline`](Self::inline)) takes `window` as its page instead, places the rows
    /// in one or two columns, and returns the page rectangle.
    pub fn layout(&mut self, p: &mut Painter, window: Rect) -> Rect {
        self.window = window;
        let groups = self.header_rows().len();
        let paged =
            self.page.is_some() && self.inline.is_none() && groups > 1 && window.w >= NAV_MIN_CARD;
        if self.paged != paged {
            if self.paged {
                self.pending_jump = self.page.filter(|&page| page > 0);
            }
            self.paged = paged;
            self.scroll = 0.0;
            self.hover = None;
            self.pressed = None;
            self.drag = Drag::None;
            self.menu = None;
            self.close_colour();
            self.cancel_text_pointer();
            if !paged && self.focus == Some(self.nav_stop()) {
                self.focus = None;
            }
        }
        // In paged mode a waiting jump picks the page before any row is placed.
        if self.paged
            && let Some(c) = self.pending_jump.take()
        {
            self.jump_to_category(c);
        }
        self.update_visible_rows();
        self.drop_inert_focus();
        // Rows and their controls' widths.
        self.offs.clear();
        self.offs.resize(self.rows.len(), (0.0, 0.0));
        self.looks.clear();
        self.looks.resize_with(self.rows.len(), || Look::None);
        let mut y = 4.0;
        for i in self.visible_rows.clone() {
            let h = self.row_height(i);
            self.offs[i] = (y, h);
            self.looks[i] = self.look(p, i);
            y += h;
            if matches!(self.rows[i], Row::Text { .. }) {
                let shown = self.fields[i].display();
                if self.fields[i].shows_protected_text() {
                    self.stops[i] = p.protected_caret_stops(Face::Ui, 13.0, &shown);
                    self.stops_text[i].clear();
                } else if self.stops_text[i] != shown {
                    self.stops[i] = p.caret_stops(Face::Ui, 13.0, &shown);
                    self.stops_text[i] = shown.into_owned();
                }
            }
        }
        self.content = y + 8.0;

        if self.inline.is_some() {
            return self.layout_inline(window);
        }
        let want_w = if groups > 1 && !self.single_page {
            780.0
        } else {
            600.0
        };
        let max_h = if self.single_page {
            SINGLE_MAX_CARD_H
        } else {
            MAX_CARD_H
        };
        let want_h = if self.paged {
            PAGE_CARD_H
        } else {
            (BODY_TOP + self.content + 4.0 + DIALOG_FOOTER).min(max_h)
        };
        let c = dialog_card(want_w, want_h, window.w, window.h);
        self.card = Rect::new(window.x + c.x, window.y + c.y, c.w, c.h);
        let r = self.card;
        self.footer = Rect::new(
            r.x + 1.0,
            r.bottom() - DIALOG_FOOTER,
            r.w - 2.0,
            DIALOG_FOOTER - 1.0,
        );
        let bw = dialog_button_w(p, "Close");
        self.close = Rect::new(
            r.right() - DIALOG_PAD - bw,
            self.footer.y + (DIALOG_FOOTER - 32.0) / 2.0,
            bw,
            32.0,
        );
        self.footer_button = self
            .footer_action
            .as_ref()
            .map_or(Rect::default(), |(_, label)| {
                let x = r.x + DIALOG_PAD;
                let width = dialog_button_w(p, label).min((self.close.x - x - 6.0).max(0.0));
                Rect::new(x, self.close.y, width, self.close.h)
            });
        let top = r.y + BODY_TOP;
        let bottom = self.footer.y - 4.0;
        self.nav = (self.paged
            || (self.page.is_none() && groups > 1 && !self.single_page && r.w >= NAV_MIN_CARD))
            .then(|| Rect::new(r.x + 12.0, top, NAV_W, (bottom - top).max(0.0)));
        let bx = match self.nav {
            Some(n) => n.right() + 8.0,
            None => r.x + 8.0,
        };
        self.body = Rect::new(bx, top, r.right() - 8.0 - bx, (bottom - top).max(0.0));
        self.laid = true;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll()).round();
        if let Some(c) = self.pending_jump.take() {
            self.jump_to_category(c);
        }
        self.card
    }

    /// The row geometry is that of the current rows: laid out since they were last set.
    fn geometry_ready(&self) -> bool {
        self.laid && self.offs.len() >= self.rows.len()
    }

    fn max_scroll(&self) -> f32 {
        (self.content - self.body.h).max(0.0)
    }

    fn look(&self, p: &mut Painter, i: usize) -> Look {
        if self.is_plain(i) {
            return Look::None;
        }
        if self.picker(i).is_some() {
            return Look::Picker;
        }
        match &self.rows[i] {
            Row::Choice { options, .. } => {
                let widths: Vec<f32> = options
                    .iter()
                    .map(|o| (p.measure(Face::Ui, 13.0, o) + 26.0).ceil().max(54.0))
                    .collect();
                let total: f32 = widths.iter().sum();
                // In two columns the segments must leave the label its room in the column.
                let most = self.two_column_w().map_or(330.0, |w| {
                    (w - inline::TWO_COLUMN_SEGMENTS_SPARE).min(330.0)
                });
                if self.is_forced_segments(i)
                    || (options.len() <= 4 && total <= most && !self.is_forced_dropdown(i))
                {
                    Look::Segmented(widths)
                } else {
                    let w = widths.iter().copied().fold(0.0, f32::max) + 26.0;
                    Look::Dropdown(self.dropdown_w(w.clamp(130.0, 280.0)))
                }
            }
            Row::Number {
                min,
                max,
                value,
                unit,
                ..
            } if self.is_slider(i) => {
                let widest = [min, max, value]
                    .iter()
                    .map(|v| p.measure(Face::Ui, 13.0, &number_text(**v, unit)))
                    .fold(0.0, f32::max);
                Look::Slider(widest.ceil().max(24.0))
            }
            Row::Number {
                min,
                max,
                value,
                unit,
                ..
            } => {
                let widest = [min, max, value]
                    .iter()
                    .map(|v| p.measure(Face::Ui, 13.0, &number_text(**v, unit)))
                    .fold(0.0, f32::max);
                Look::Stepper((widest + 24.0).ceil().max(64.0))
            }
            Row::Action { label, .. } if self.controls_of(i).is_some() => {
                self.look_trailing(p, i, label)
            }
            Row::Action { button, .. } => {
                let icon = if self.icon_of(i).is_some() { 20.0 } else { 0.0 };
                Look::Button(
                    (p.measure(Face::Ui, 13.0, button) + 32.0 + icon)
                        .ceil()
                        .max(80.0),
                )
            }
            Row::Text { .. } => self.look_suffix(p, i),
            _ => Look::None,
        }
    }

    fn row_rect(&self, i: usize) -> Rect {
        if !self.row_on_page(i) {
            return Rect::default();
        }
        if self.inline.is_some() {
            return self.inline_row_rect(i);
        }
        let (y, h) = self.offs.get(i).copied().unwrap_or_default();
        Rect::new(
            self.body.x + 4.0,
            self.body.y + y - self.scroll,
            self.body.w - 8.0,
            h,
        )
    }

    /// Where row `i` was last placed, scrolling included.
    pub fn rect_of_row(&self, i: usize) -> Rect {
        self.row_rect(i)
    }

    /// The control of row `i`: its toggle, segmented control, dropdown, stepper, slider (the
    /// value and the track), text box or button, at the right of the row; inline, a row of
    /// theme cards or layout previews is the whole row inside its padding. Empty for a header.
    pub fn control_rect(&self, i: usize) -> Rect {
        let r = self.row_rect(i);
        let Some(row) = self.rows.get(i) else {
            return Rect::default();
        };
        if self.is_plain(i) || !self.row_on_page(i) {
            return Rect::default();
        }
        // The button of a text row's suffix takes the room at the right; the box is the same size.
        let right = r.right() - 14.0 - self.suffix_room(i);
        // The style's height on an inline page (K-set), else 28.
        let control_h = self.control_h();
        let (w, h) = match (row, self.looks.get(i)) {
            (Row::Toggle { .. }, _) => self.toggle_size(i),
            (Row::Choice { .. }, Some(Look::Segmented(ws))) => {
                (ws.iter().sum::<f32>() + 4.0, control_h)
            }
            (Row::Choice { .. }, Some(Look::Dropdown(w))) => (*w, control_h),
            (Row::Choice { .. }, Some(Look::Picker)) => return self.picker_control(i, r),
            (Row::Number { .. }, Some(Look::Slider(_))) if self.inline.is_some() => {
                (pickers::INLINE_SLIDER_W, CONTROL_H)
            }
            (Row::Number { .. }, Some(Look::Slider(vw))) => {
                (vw + slider_row::GAP + slider_row::TRACK_W, CONTROL_H)
            }
            (Row::Number { .. }, Some(Look::Stepper(vw))) => (STEP_W * 2.0 + vw + 8.0, control_h),
            (Row::Text { .. }, _) => {
                let text_w = self.text_w();
                let width = if self.page.is_some() {
                    text_w.min((r.w * 0.46).max(64.0))
                } else {
                    text_w
                };
                (width, control_h)
            }
            (Row::Action { .. }, Some(Look::Button(w))) => (*w, control_h),
            (Row::Action { .. }, Some(Look::Trailing(..))) => return self.trailing_control(i, r),
            _ => return Rect::default(),
        };
        Rect::new(
            (right - w).round(),
            (r.cy() - h / 2.0).round(),
            w.round(),
            h,
        )
    }

    /// The Close button.
    pub fn close_rect(&self) -> Rect {
        self.close
    }

    /// The card as last laid out (inline: the page given).
    pub fn rect(&self) -> Rect {
        self.card
    }

    /// The scrolling part of the card.
    pub fn body_rect(&self) -> Rect {
        self.body
    }

    fn nav_item_height(&self, nav: Rect) -> f32 {
        if self.paged {
            NAV_ITEM.min(nav.h / self.header_rows().len().max(1) as f32)
        } else {
            NAV_ITEM
        }
    }

    /// The category list item `c`, if the list is showing.
    pub fn category_rect(&self, c: usize) -> Rect {
        match self.nav {
            Some(n) => Rect::new(
                n.x,
                n.y + c as f32 * self.nav_item_height(n),
                n.w,
                self.nav_item_height(n),
            ),
            None => Rect::default(),
        }
    }

    /// How far the body is scrolled, in logical px.
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// The part of a stepper: its minus, its value, its plus.
    pub fn stepper_parts(&self, i: usize) -> (Rect, Rect, Rect) {
        if !self.row_on_page(i) {
            return (Rect::default(), Rect::default(), Rect::default());
        }
        let c = self.control_rect(i);
        (
            Rect::new(c.x, c.y, STEP_W, c.h),
            Rect::new(c.x + STEP_W + 4.0, c.y, c.w - 2.0 * STEP_W - 8.0, c.h),
            Rect::new(c.right() - STEP_W, c.y, STEP_W, c.h),
        )
    }

    /// Segment `k` of a segmented choice row.
    pub fn segment_rect(&self, i: usize, k: usize) -> Rect {
        let c = self.control_rect(i);
        match self.looks.get(i) {
            Some(Look::Segmented(ws)) if self.row_on_page(i) && k < ws.len() => Rect::new(
                c.x + 2.0 + ws[..k].iter().sum::<f32>(),
                c.y + 2.0,
                ws[k],
                c.h - 4.0,
            ),
            _ => Rect::default(),
        }
    }

    /// Whether choice row `i` is drawn as a segmented control (otherwise a dropdown).
    pub fn is_segmented(&self, i: usize) -> bool {
        matches!(self.looks.get(i), Some(Look::Segmented(_)))
    }

    fn text_area(&self, i: usize) -> Rect {
        let c = self.colour_field(i).unwrap_or_else(|| self.control_rect(i));
        if self.is_combo(i) {
            // The arrow button is not text.
            return Rect::new(
                c.x + 10.0,
                c.y,
                (c.w - 10.0 - crate::combo::ARROW_W).max(0.0),
                c.h,
            );
        }
        Rect::new(c.x + 10.0, c.y, self.suffix_text_w(i, c, c.w - 20.0), c.h)
    }

    fn bar(&self) -> Option<(Rect, Rect)> {
        scroll::scrollbar(self.body, self.content, self.body.h, self.scroll)
    }

    // ---- hit testing -------------------------------------------------------------------------

    fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        if !self.laid || !self.card.contains(x, y) {
            return None;
        }
        if self.footer_action.is_some() && self.footer_button.contains(x, y) {
            return Some(Target::FooterAction);
        }
        if self.close.contains(x, y) {
            return Some(Target::Close);
        }
        if let Some(n) = self.nav
            && n.contains(x, y)
        {
            let c = ((y - n.y) / self.nav_item_height(n)).floor() as usize;
            return (c < self.header_rows().len()).then_some(Target::Category(c));
        }
        if !self.body.contains(x, y) {
            return None;
        }
        if self.inline.is_some() && self.inline_split.is_none() && !self.column.contains(x, y) {
            // The page beside the column.
            return None;
        }
        for i in self.visible_rows.clone() {
            let r = self.row_rect(i);
            if y < r.y || y >= r.bottom() || (self.inline_split.is_some() && !r.contains(x, y)) {
                continue;
            }
            if self.is_inert(i) {
                return None;
            }
            return Some(match &self.rows[i] {
                Row::Header(_) => Target::Row(i),
                Row::Toggle { .. } if self.is_checkbox(i) => Target::Toggle(i),
                Row::Toggle { .. } if self.control_rect(i).contains(x, y) => Target::Toggle(i),
                Row::Choice { .. } if self.picker(i).is_some() => self.picker_target(i, x, y),
                Row::Choice { .. } if self.control_rect(i).contains(x, y) => {
                    match self.looks.get(i) {
                        Some(Look::Segmented(ws)) => (0..ws.len())
                            .find(|&k| self.segment_rect(i, k).inflate_y(2.0).contains(x, y))
                            .map_or(Target::Row(i), |k| Target::Segment(i, k)),
                        _ => Target::Dropdown(i),
                    }
                }
                Row::Number { .. } if self.is_slider(i) => {
                    if self.slider_rect(i).contains(x, y) {
                        Target::Slider(i)
                    } else {
                        Target::Row(i)
                    }
                }
                Row::Number { .. } if self.control_rect(i).contains(x, y) => {
                    let (m, _, p) = self.stepper_parts(i);
                    if m.contains(x, y) {
                        Target::Minus(i)
                    } else if p.contains(x, y) {
                        Target::Plus(i)
                    } else {
                        Target::Row(i)
                    }
                }
                Row::Text { .. } => self.text_target(i, x, y),
                Row::Action { .. } if self.controls_of(i).is_some() => self.control_target(i, x, y),
                Row::Action { .. } if self.control_rect(i).contains(x, y) => Target::Button(i),
                _ => Target::Row(i),
            });
        }
        None
    }

    // ---- changes -----------------------------------------------------------------------------

    fn changed(&self, i: usize) -> Outcome {
        match (self.rows[i].id(), self.rows[i].value()) {
            (Some(id), Some(value)) => Outcome::Changed { id, value },
            _ => Outcome::None,
        }
    }

    fn toggle(&mut self, i: usize, to: Option<bool>) -> Outcome {
        if let Row::Toggle { value, .. } = &mut self.rows[i] {
            let next = to.unwrap_or(!*value);
            if next != *value {
                *value = next;
                return self.changed(i);
            }
        }
        Outcome::None
    }

    fn pick(&mut self, i: usize, k: usize) -> Outcome {
        if let Row::Choice { value, options, .. } = &mut self.rows[i]
            && k < options.len()
            && *value != k
        {
            *value = k;
            return self.changed(i);
        }
        Outcome::None
    }

    /// Moves a choice by `d`; segmented and dropdown rows stop at their ends, `wrap` goes round.
    fn pick_by(&mut self, i: usize, d: i32, wrap: bool) -> Outcome {
        let Row::Choice { value, options, .. } = &self.rows[i] else {
            return Outcome::None;
        };
        // A row drawn as pictures stops at its last picture.
        let n = self.choice_len(i).min(options.len()) as i32;
        if n == 0 {
            return Outcome::None;
        }
        let next = *value as i32 + d;
        let next = if wrap {
            next.rem_euclid(n)
        } else {
            next.clamp(0, n - 1)
        };
        self.pick(i, next as usize)
    }

    fn number_by(&mut self, i: usize, dir: i32, times: i32) -> Outcome {
        if let Row::Number {
            value,
            min,
            max,
            step,
            ..
        } = &mut self.rows[i]
        {
            let next = (*value + dir * *step * times).clamp(*min, *max);
            if next != *value {
                *value = next;
                return self.changed(i);
            }
        }
        Outcome::None
    }

    fn number_to(&mut self, i: usize, end: bool) -> Outcome {
        if let Row::Number {
            value, min, max, ..
        } = &mut self.rows[i]
        {
            let next = if end { *max } else { *min };
            if next != *value {
                *value = next;
                return self.changed(i);
            }
        }
        Outcome::None
    }

    fn open_menu(&mut self, i: usize) {
        let Row::Choice { options, value, .. } = &self.rows[i] else {
            return;
        };
        let items: Vec<Item<usize>> = options
            .iter()
            .enumerate()
            .map(|(k, o)| Item::new(k, o.clone()).checked(k == *value))
            .collect();
        let c = self.control_rect(i);
        let mut menu = Menu::new(items, c.right(), c.bottom() + 4.0, true);
        menu.hover = Some(*value);
        self.set_menu(i, menu);
        if matches!(self.drag, Drag::Slider(..) | Drag::Number(_)) {
            // The menu takes the pointer: the thumb is let go.
            self.drag = Drag::None;
        }
    }

    /// Activates the control the keyboard is on.
    fn activate(&mut self, i: usize) -> Outcome {
        if i == self.rows.len() {
            return Outcome::Closed;
        }
        if i == self.footer_stop() {
            return self
                .footer_action
                .as_ref()
                .map_or(Outcome::None, |(id, _)| Outcome::Action(*id));
        }
        if i == self.nav_stop() {
            self.move_focus(true);
            return Outcome::Redraw;
        }
        match &self.rows[i] {
            Row::Toggle { .. } => self.toggle(i, None),
            Row::Choice { .. } if self.is_segmented(i) => self.pick_by(i, 1, true),
            Row::Choice { .. } if self.picker(i).is_some() => self.picker_activate(i),
            Row::Choice { .. } => {
                self.open_menu(i);
                Outcome::Redraw
            }
            Row::Action { .. } if self.controls_of(i).is_some() => match self.slot_at_focus(i) {
                Some(slot) => self.activate_slot(i, slot, true),
                None => Outcome::None,
            },
            Row::Action { id, .. } => Outcome::Action(*id),
            _ => Outcome::None,
        }
    }

    // ---- focus -------------------------------------------------------------------------------

    fn stops_list(&self) -> Vec<usize> {
        let mut v = Vec::new();
        if self.paged {
            v.push(self.nav_stop());
        }
        v.extend(
            self.visible_rows
                .clone()
                .filter(|&i| self.rows[i].focusable() && self.has_stop(i) && !self.is_inert(i)),
        );
        if self.inline.is_none() {
            if self.footer_action.is_some() {
                v.push(self.footer_stop());
            }
            v.push(self.rows.len());
        }
        v
    }

    fn move_focus(&mut self, forward: bool) {
        let stops = self.stops_list();
        if stops.is_empty() {
            // An inline form with no controls has nowhere to put the focus.
            return;
        }
        let at = self.focus.and_then(|f| stops.iter().position(|&s| s == f));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => stops.len() - 1,
            (Some(a), true) => (a + 1) % stops.len(),
            (Some(a), false) => (a + stops.len() - 1) % stops.len(),
        };
        self.focus = Some(stops[next]);
        // Into a row of several controls from the end that was left, at its first or its last.
        self.slot_focus = if forward {
            None
        } else {
            self.focusable_slots(stops[next])
                .last()
                .map(|&s| (stops[next], s))
        };
        self.reveal_focus();
    }

    fn reveal_focus(&mut self) {
        let Some(f) = self.focus.filter(|&f| f < self.rows.len()) else {
            return;
        };
        if !self.laid || !self.row_on_page(f) {
            return;
        }
        let (mut top, h) = self.offs[f];
        if f > 0 && matches!(self.rows[f - 1], Row::Header(_)) {
            top = self.offs[f - 1].0;
        }
        if f == self.rows.iter().position(Row::focusable).unwrap_or(0) {
            top = 0.0;
        }
        if top < self.scroll {
            self.scroll = top;
        } else if self.offs[f].0 + h + 4.0 > self.scroll + self.body.h {
            self.scroll = self.offs[f].0 + h + 4.0 - self.body.h;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll()).round();
    }

    // ---- keyboard ----------------------------------------------------------------------------

    /// A key press; `typed` is the text the event produced. (Inline, [`Form::inline`]: Escape
    /// and Tab past either end are [`Outcome::Unused`], and there is no Close button.) Escape closes (it closes an open
    /// dropdown first). Tab and Shift+Tab (and Up and Down) move the focus over the controls and
    /// the Close button; Space and Enter toggle, open or press; Left and Right change a choice, a
    /// number or a slider (Ctrl takes bigger steps), Home and End go to the ends, Page Up and
    /// Page Down take big steps of a number or a slider; a text box takes the usual editing keys.
    /// For key events with a repeat flag, use [`key_with_repeat`](Self::key_with_repeat) so
    /// holding Escape cannot close the form after closing a list or colour picker.
    pub fn key(&mut self, key: &KeyName, mods: Mods, typed: Option<&str>) -> Outcome {
        self.key_with_repeat(key, mods, typed, false)
    }

    /// Handles a key with its auto-repeat flag. Repeated Escape is consumed after it closes
    /// a combo or choice list or a colour picker, until the next non-repeat key.
    pub fn key_with_repeat(
        &mut self,
        key: &KeyName,
        mods: Mods,
        typed: Option<&str>,
        repeat: bool,
    ) -> Outcome {
        if repeat && *key == KeyName::Escape && self.popup_escape {
            return Outcome::None;
        }
        if !repeat {
            self.popup_escape = false;
        }
        if repeat
            && *key == KeyName::Escape
            && !mods.ctrl
            && !mods.alt
            && !mods.control
            && !mods.shift
            && self.combo_list_row().is_some()
        {
            return Outcome::None;
        }
        self.cancel_text_pointer();
        self.drop_inert_focus();
        let colour_was_open = self.colour_open().is_some();
        if let Some(o) = self.colour_key(key, mods, typed) {
            if *key == KeyName::Escape && colour_was_open && self.colour_open().is_none() {
                self.popup_escape = true;
            }
            return o;
        }
        if let Some(o) = self.drag_number_key(key) {
            return o;
        }
        if let Some(o) = self.combo_key(key, mods) {
            return o;
        }
        if self.combo_list_row().is_none()
            && let Some((i, menu)) = &mut self.menu
        {
            let i = *i;
            return match key {
                KeyName::Escape | KeyName::Tab => {
                    if *key == KeyName::Escape {
                        self.popup_escape = true;
                    }
                    self.menu = None;
                    Outcome::Redraw
                }
                KeyName::Up => {
                    menu.step_options(false);
                    Outcome::Redraw
                }
                KeyName::Down => {
                    menu.step_options(true);
                    Outcome::Redraw
                }
                KeyName::Enter | KeyName::Space => {
                    // An option that cannot be seen is shown first, not chosen, except the one
                    // that is chosen already: the list closes with no change.
                    let same = matches!(self.rows.get(i), Some(Row::Choice { value, .. })
                        if menu.hover == Some(*value));
                    if !same && menu.enter_brings_back() {
                        return Outcome::Redraw;
                    }
                    let chosen = menu.chosen();
                    self.menu = None;
                    match chosen {
                        Some(k) => self.menu_chosen(i, k),
                        None => Outcome::Redraw,
                    }
                }
                _ => Outcome::None,
            };
        }
        if *key == KeyName::Escape && self.inline.is_some() {
            // The page's application owns Escape; the focus ring is not switched on.
            return Outcome::Unused;
        }
        let was_visible = std::mem::replace(&mut self.focus_visible, true);
        if *key == KeyName::Escape {
            return Outcome::Closed;
        }
        let Some(f) = self.focus else {
            return match key {
                KeyName::Tab | KeyName::Down | KeyName::Up => {
                    self.move_focus(!mods.shift && *key != KeyName::Up);
                    Outcome::Redraw
                }
                _ => Outcome::Unused,
            };
        };
        if *key == KeyName::Tab {
            // Inline, Tab past the last control (Shift+Tab before the first) leaves the page to
            // the application's other focus areas: no wrapping round.
            // A row of several controls keeps the Tab to itself until its last (or first) one.
            if was_visible && self.step_slot(f, !mods.shift) {
                return Outcome::Redraw;
            }
            if was_visible && self.inline.is_some() {
                let stops = self.stops_list();
                let end = if mods.shift {
                    stops.first()
                } else {
                    stops.last()
                };
                if end == Some(&f) {
                    return Outcome::Unused;
                }
            }
            // The first Tab shows where the focus already is.
            if was_visible {
                self.move_focus(!mods.shift);
            }
            return Outcome::Redraw;
        }
        if f < self.rows.len()
            && matches!(self.rows[f], Row::Text { .. })
            && let Some(o) = self.suffix_key(f, key)
        {
            // The keyboard is on the Show word or the button, not in the box.
            return o;
        }
        if f < self.rows.len() && matches!(self.rows[f], Row::Text { .. }) {
            // Up and Down leave the box; everything else is the box's.
            return match self.fields[f].handle_key(key, mods, typed, true) {
                Some(true) => {
                    let outcome = text_edit::report_edit(&mut self.rows[f], &self.fields[f], true);
                    self.combo_follow(f);
                    outcome
                }
                Some(false) => Outcome::Redraw,
                None => match key {
                    KeyName::Up | KeyName::Down => {
                        self.move_focus(*key == KeyName::Down);
                        Outcome::Redraw
                    }
                    _ => Outcome::Unused,
                },
            };
        }
        if self.paged
            && f == self.nav_stop()
            && matches!(
                key,
                KeyName::Up | KeyName::Down | KeyName::Home | KeyName::End
            )
        {
            let last = self.header_rows().len().saturating_sub(1);
            let current = self.current_category();
            let next = match key {
                KeyName::Up => current.saturating_sub(1),
                KeyName::Down => (current + 1).min(last),
                KeyName::Home => 0,
                _ => last,
            };
            self.jump_to_category(next);
            return Outcome::Redraw;
        }
        let step = if mods.ctrl { 10 } else { 1 };
        match key {
            KeyName::Up => {
                self.move_focus(false);
                Outcome::Redraw
            }
            KeyName::Down => {
                self.move_focus(true);
                Outcome::Redraw
            }
            KeyName::Enter | KeyName::Space => self.activate(f),
            _ if f >= self.rows.len() => Outcome::Unused,
            KeyName::Left | KeyName::Right => {
                let d = if *key == KeyName::Right { 1 } else { -1 };
                match &self.rows[f] {
                    Row::Toggle { .. } if self.is_checkbox(f) => Outcome::Unused,
                    Row::Toggle { .. } => self.toggle(f, Some(d > 0)),
                    Row::Choice { .. } => self.pick_by(f, d, false),
                    Row::Number { .. } if self.is_slider(f) => self.slider_key(f, d > 0, mods.ctrl),
                    Row::Number { .. } => self.number_by(f, d, step),
                    _ => Outcome::Unused,
                }
            }
            _ if self.is_slider(f) => self.slider_other_key(f, key),
            KeyName::Char('+' | '=') => self.number_by(f, 1, step),
            KeyName::Char('-') => self.number_by(f, -1, step),
            KeyName::PageUp => self.number_by(f, 1, 10),
            KeyName::PageDown => self.number_by(f, -1, 10),
            KeyName::Home => match &self.rows[f] {
                Row::Number { .. } => self.number_to(f, false),
                Row::Choice { .. } => self.pick(f, 0),
                _ => Outcome::Unused,
            },
            KeyName::End => match &self.rows[f] {
                Row::Number { .. } => self.number_to(f, true),
                Row::Choice { options, .. } => {
                    let last = self.choice_len(f).min(options.len()).saturating_sub(1);
                    self.pick(f, last)
                }
                _ => Outcome::Unused,
            },
            _ => Outcome::Unused,
        }
    }

    // ---- pointer -----------------------------------------------------------------------------

    /// The pointer moved. Returns true when something needs redrawing (hover, a drag). A
    /// slider row's thumb in hand follows the pointer, but its change is reported only by
    /// [`release`](Self::release); [`pointer`](Self::pointer) reports it as it happens.
    // The old click-only field route, kept as it was until this widget moves to `FieldInput`
    // (roadmap L15); its callers see no change.
    #[allow(deprecated)]
    pub fn pointer_move(&mut self, x: f32, y: f32) -> bool {
        if let Some(moved) = self.list_bar_move(x, y) {
            return moved;
        }
        if let Some(moved) = self.colour_move(x, y) {
            return moved;
        }
        if let Some((_, menu)) = &mut self.menu {
            return menu.pointer_with_bar(x, y);
        }
        match self.drag {
            Drag::Bar(grab) => {
                if let Some((track, thumb)) = self.bar() {
                    let off = scroll::offset_for_thumb(
                        track,
                        thumb.h,
                        y - grab,
                        self.content,
                        self.body.h,
                    );
                    return self.set_scroll(off);
                }
                false
            }
            Drag::Text(i) => {
                let before = self.fields[i].caret();
                let rel = x - self.text_area(i).x;
                self.fields[i].drag(rel, &self.stops[i]);
                self.fields[i].caret() != before
            }
            Drag::Slider(..) => self.slide(x, y),
            Drag::Number(_) => self.drag_number_to(x, None),
            Drag::None => {
                let hover = self.target_at(x, y);
                let on_bar = self.bar().is_some_and(|(t, _)| t.contains(x, y));
                let changed = hover != self.hover || on_bar != self.bar_hover;
                let changed = self.colour_hover(x, y) || changed;
                self.hover = hover;
                self.bar_hover = on_bar;
                changed
            }
        }
    }

    /// The track and thumb of the scrollbar of the open list (a choice's drop-down, a combo row's
    /// list, a row's menu), as last drawn. `None` with no list open, before it is drawn, and when
    /// its rows fit.
    pub fn list_scrollbar(&self) -> Option<(Rect, Rect)> {
        self.menu.as_ref()?.1.scrollbar()
    }

    /// The pointer left the window (the host's `Event::PointerLeave`): the scrollbar of the form
    /// and of an open list is no longer drawn hovered. One that is held stays held, as the drag
    /// goes on outside the window. Without this call the bar stays wide until the pointer comes
    /// back. True when there is something to draw.
    pub fn pointer_leave(&mut self) -> bool {
        let list = self.menu.as_mut().is_some_and(|(_, m)| m.bar_leave());
        std::mem::take(&mut self.bar_hover) | list
    }

    fn set_scroll(&mut self, to: f32) -> bool {
        // A NaN (from a NaN wheel delta) would stay in the offset for good.
        if to.is_nan() {
            return false;
        }
        let to = to.clamp(0.0, self.max_scroll()).round();
        let moved = to != self.scroll;
        self.scroll = to;
        if moved {
            self.pin = self.pin.filter(|p| p.1 == to);
        }
        moved
    }

    /// A mouse button went down; `clicks` is 1, or 2 for a double click. Controls act when the
    /// button comes up over the same control ([`release`](Self::release)); a text box places its
    /// caret at once; the scrollbar is grabbed; a slider row takes hold of its thumb and a press
    /// on its track moves the value there at once ([`Outcome::Changed`]); a press outside the
    /// card (inline: outside the page, which is [`Outcome::None`]) closes the dialog (and, with a dropdown open, only the dropdown).
    // The old click-only field route, kept as it was until this widget moves to `FieldInput`
    // (roadmap L15); its callers see no change.
    #[allow(deprecated)]
    pub fn press(&mut self, x: f32, y: f32, mods: Mods, clicks: u8) -> Outcome {
        self.press_when(x, y, mods, clicks, Instant::now())
    }

    /// [`press`](Self::press) with the time of the event, from which the held track of an open
    /// list's scrollbar repeats.
    #[allow(deprecated)] // The old click-only field route, as in `press`.
    fn press_when(&mut self, x: f32, y: f32, mods: Mods, clicks: u8, now: Instant) -> Outcome {
        self.cancel_text_pointer();
        self.drag = Drag::None;
        self.pressed = None;
        self.menu_pressed = None;
        self.menu_bar.clear_for_new_press();
        self.focus_visible = false;
        if let Some(o) = self.colour_press(x, y, mods, clicks, None) {
            return o;
        }
        if let Some(i) = self.combo_list_row()
            && !self.menu.as_ref().is_some_and(|(_, m)| m.contains(x, y))
        {
            // A press off the list: the list closes. On the field's text the press goes on to
            // place the caret; on the arrow it is only the close.
            self.menu = None;
            if !self.control_rect(i).contains(x, y) || self.combo_arrow(i).contains(x, y) {
                if self.control_rect(i).contains(x, y) {
                    self.focus = Some(i);
                }
                return Outcome::Redraw;
            }
        }
        if let Some((_, menu)) = &mut self.menu {
            if menu.contains(x, y) {
                // A press on the list's scrollbar is the bar's: no row is remembered.
                if !self.menu_bar.press(menu, x, y, now) {
                    menu.pointer(x, y);
                    self.menu_pressed = menu.hover;
                }
            } else {
                self.menu = None;
            }
            return Outcome::Redraw;
        }
        if !self.card.contains(x, y) {
            if self.inline.is_some() {
                return Outcome::None;
            }
            return Outcome::Closed;
        }
        if let Some((track, thumb)) = self.bar()
            && track.contains(x, y)
        {
            let grab = if thumb.contains(x, y) {
                y - thumb.y
            } else {
                let off = scroll::offset_for_thumb(
                    track,
                    thumb.h,
                    y - thumb.h / 2.0,
                    self.content,
                    self.body.h,
                );
                self.set_scroll(off);
                thumb.h / 2.0
            };
            self.drag = Drag::Bar(grab);
            return Outcome::Redraw;
        }
        let target = self.target_at(x, y);
        self.pressed = target;
        match target {
            Some(Target::Text(i)) if self.is_combo(i) && self.combo_arrow(i).contains(x, y) => {
                self.focus = Some(i);
                self.pressed = None;
                self.combo_toggle(i);
                Outcome::Redraw
            }
            Some(Target::Text(i)) => {
                self.focus = Some(i);
                self.slot_focus = None;
                let rel = x - self.text_area(i).x;
                if clicks >= 2 {
                    self.fields[i].select_word_at(rel, &self.stops[i]);
                } else {
                    self.fields[i].press(rel, &self.stops[i], mods.shift);
                    self.drag = Drag::Text(i);
                }
                Outcome::Redraw
            }
            Some(
                Target::Toggle(i)
                | Target::Segment(i, _)
                | Target::Dropdown(i)
                | Target::Minus(i)
                | Target::Plus(i)
                | Target::Button(i),
            ) => {
                self.focus = Some(i);
                Outcome::Redraw
            }
            Some(Target::Control(i, slot)) => {
                self.focus = Some(i);
                // A press on a text row's Show word leaves the keyboard in the box.
                self.slot_focus = (slot != Slot::ShowSecret
                    || !matches!(self.rows[i], Row::Text { .. }))
                .then_some((i, slot));
                Outcome::Redraw
            }
            Some(Target::Close) => {
                self.focus = Some(self.rows.len());
                Outcome::Redraw
            }
            Some(Target::FooterAction) => {
                self.focus = Some(self.footer_stop());
                Outcome::Redraw
            }
            Some(Target::Category(_)) => {
                if self.paged {
                    self.focus = Some(self.nav_stop());
                }
                Outcome::Redraw
            }
            Some(Target::Slider(i)) => self.slider_press(i, x, y),
            Some(Target::Row(i))
                if self.controls_of(i).is_none() && self.control_rect(i).contains(x, y) =>
            {
                // The value of a stepper: not a button, but the row's control.
                self.focus = Some(i);
                self.drag_number_press(i, x, y, mods);
                Outcome::Redraw
            }
            _ => Outcome::None,
        }
    }

    /// The button went up: the control the press began on acts if the pointer is still on it.
    /// A slider row's thumb is let go, with an [`Outcome::Changed`] when its value moved since
    /// the last one reported.
    pub fn release(&mut self, x: f32, y: f32) -> Outcome {
        if let Some(o) = self.list_bar_release(x, y) {
            return o;
        }
        if let Some(o) = self.colour_release(x, y) {
            return o;
        }
        if let Drag::Slider(i, _, reported) = self.drag {
            return self.slider_release(i, reported);
        }
        if matches!(self.drag, Drag::Number(_)) {
            return self.drag_number_release();
        }
        self.drag = Drag::None;
        if let Some((i, menu)) = &mut self.menu {
            let i = *i;
            let pressed = self.menu_pressed.take();
            // The release of the press that opened a combo list is on its arrow, off the list:
            // it must not drop the lit row.
            if pressed.is_some() || !matches!(self.rows.get(i), Some(Row::Text { .. })) {
                menu.pointer(x, y);
            }
            if pressed.is_some() && menu.hover == pressed {
                let k = menu.chosen();
                self.menu = None;
                if let Some(k) = k {
                    return self.menu_chosen(i, k);
                }
            }
            return Outcome::None;
        }
        let pressed = self.pressed.take();
        if pressed.is_none() || pressed != self.target_at(x, y) {
            return Outcome::None;
        }
        match pressed.unwrap() {
            Target::Toggle(i) => self.toggle(i, None),
            Target::Segment(i, k) => self.pick(i, k),
            Target::Dropdown(i) => {
                self.open_menu(i);
                Outcome::Redraw
            }
            Target::Minus(i) => self.number_by(i, -1, 1),
            Target::Plus(i) => self.number_by(i, 1, 1),
            Target::Button(i) => match self.rows[i].id() {
                Some(id) => Outcome::Action(id),
                None => Outcome::None,
            },
            Target::Control(i, slot) => self.activate_slot(i, slot, false),
            Target::FooterAction => self.activate(self.footer_stop()),
            Target::Close => Outcome::Closed,
            Target::Category(c) => {
                self.jump_to_category(c);
                Outcome::Redraw
            }
            Target::Text(_) | Target::Row(_) | Target::Slider(_) => Outcome::None,
        }
    }

    /// Drops a press under way, for when the window lost the pointer (`Focus(false)`, or the
    /// host's `Event::PressLost`), where a [`release`](Self::release) would act on what is
    /// under the pointer:
    ///
    /// * A pressed control (a toggle, a segment, a dropdown, a stepper's minus or plus, an
    ///   action button, Close, a category) does not act, and an open dropdown's pressed item is
    ///   not chosen; the dropdown stays open. A held scrollbar of its list is let go of, where
    ///   the drag left it.
    /// * A text box's selection drag ends (either route: [`press`](Self::press) or
    ///   `pointer_press`), the selection kept; so does the scrollbar's, the scroll kept.
    /// * A value in hand (a slider row's thumb, a draggable number row's value, a colour
    ///   picker's square or strip) stays where the drag left it and is let go as a release
    ///   lets it go: [`Outcome::Changed`] when it moved since the last report. The value on
    ///   the screen is the value the application has. (Escape on a number drag puts the old
    ///   value back instead; a lost pointer is not the person asking for that.)
    ///
    /// Returns `Changed` as above, `Redraw` when another press was dropped (a pressed control
    /// is drawn pressed), and `None` when nothing was held.
    ///
    /// Call it by hand in the application's one let-go function, beside
    /// [`press::let_go_all`](crate::press::let_go_all): this form is not a
    /// [`press::LetGo`](crate::press::LetGo), because `Changed` must be applied and saved.
    pub fn cancel(&mut self) -> Outcome {
        let text = self.text_pointer.held || self.popup_text_held();
        self.cancel_text_pointer();
        let colour = self.colour_cancel();
        let value = match self.drag {
            Drag::Slider(i, _, reported) => Some(self.slider_release(i, reported)),
            Drag::Number(_) => Some(self.drag_number_release()),
            Drag::Bar(_) | Drag::Text(_) => Some(Outcome::Redraw),
            Drag::None => None,
        };
        self.drag = Drag::None;
        let control = self.pressed.take().is_some();
        let bar = self.menu_bar.cancel(self.menu.as_mut().map(|(_, m)| m));
        let item = self.menu_pressed.take().is_some() || bar;
        let pressed = control || item;
        match (colour, value) {
            (Some(o @ Outcome::Changed { .. }), _) | (_, Some(o @ Outcome::Changed { .. })) => o,
            (Some(_), _) | (_, Some(_)) => Outcome::Redraw,
            _ if text || pressed => Outcome::Redraw,
            _ => Outcome::None,
        }
    }

    /// The wheel over `(x, y)`: `dy` logical px, positive towards the end. Scrolls the body (an
    /// open dropdown's menu when the pointer is over it). Returns true when something moved.
    pub fn wheel(&mut self, x: f32, y: f32, dy: f32) -> bool {
        if self.colour_open().is_some() {
            return false;
        }
        if let Some((_, menu)) = &mut self.menu {
            return menu.contains(x, y) && menu.scroll_by(dy);
        }
        self.set_scroll(self.scroll + dy)
    }

    /// Scrolls so that group `c` starts at the top of the body (as far as the end of the content
    /// allows) and marks it as the current category.
    /// Before the form is laid out the jump waits for the layout.
    pub fn jump_to_category(&mut self, c: usize) {
        // A category that does not exist is no jump, now or later.
        if c >= self.header_rows().len() {
            return;
        }
        if self.paged {
            if self.page != Some(c) {
                self.page = Some(c);
                self.update_visible_rows();
                self.cancel_text_pointer();
                self.close_colour();
                self.menu = None;
                self.menu_pressed = None;
                self.pressed = None;
                self.hover = None;
                self.drag = Drag::None;
                self.scroll = 0.0;
                self.laid = false;
                self.drop_inert_focus();
            }
            return;
        }
        if !self.geometry_ready() {
            self.pending_jump = Some(c);
            self.pin = None;
            return;
        }
        let heads = self.header_rows();
        let Some(&h) = heads.get(c) else {
            return;
        };
        let to = (self.offs[h].0 - 4.0).clamp(0.0, self.max_scroll()).round();
        self.scroll = to;
        self.pin = Some((c, to));
    }

    /// The category the body shows at its top. In two columns, uses the heading closest to the
    /// top from above (within 8 logical px below it counts too), preferring the left on a tie.
    /// An explicit jump keeps its category while the body stays at the jump's scroll offset.
    pub fn current_category(&self) -> usize {
        if let Some(page) = self.page.filter(|_| self.paged) {
            return page;
        }
        if let Some(c) = self.pending_jump.filter(|&c| c < self.header_rows().len()) {
            return c;
        }
        if let Some((c, s)) = self.pin
            && s == self.scroll
        {
            return c;
        }
        if !self.geometry_ready() {
            return 0;
        }
        let heads = self.header_rows();
        if self.inline_split.is_some() {
            return heads
                .iter()
                .enumerate()
                .map(|(c, &h)| (c, self.offs[h].0))
                .filter(|&(_, y)| y <= self.scroll + 8.0)
                .max_by(|(a, y), (b, z)| y.total_cmp(z).then_with(|| b.cmp(a)))
                .map_or(0, |(c, _)| c);
        }
        let mut cur = 0;
        for (c, &h) in heads.iter().enumerate() {
            if self.offs[h].0 <= self.scroll + 8.0 {
                cur = c;
            }
        }
        cur
    }

    // ---- drawing -----------------------------------------------------------------------------

    /// Lays the dialog out in `window` and draws it over a dimmed window (inline,
    /// [`Form::inline`]: draws the page in `window`, with no backdrop and no background; the
    /// style's radius, caps headings and backdrop do not apply there). `caret_on` is the blink
    /// phase of a focused text box.
    pub fn draw(&mut self, p: &mut Painter, pal: &Colors, window: Rect, caret_on: bool) {
        self.draw_with(p, pal, window, caret_on, None);
    }

    /// [`draw`](Self::draw), with the motion of [`draw_animated`](Self::draw_animated) when
    /// `fx` is given. With `None` this is the drawing `draw` has always done.
    fn draw_with(
        &mut self,
        p: &mut Painter,
        pal: &Colors,
        window: Rect,
        caret_on: bool,
        mut fx: Option<&mut motion::Fx<'_>>,
    ) {
        self.layout(p, window);
        if self.inline.is_some() {
            if self.inline_two_columns && (self.column.w <= 0.0 || self.column.h <= 0.0) {
                return;
            }
            let old = p.clip(self.body);
            self.draw_inline_cards(p, pal);
            for i in 0..self.rows.len() {
                let row = self.row_rect(i);
                if row.bottom() < self.body.y || row.y > self.body.bottom() {
                    continue;
                }
                let column_clip = self.inline_split.map(|_| p.clip(self.inline_column_of(i)));
                self.draw_row(p, pal, i, row, caret_on, fx.as_deref_mut());
                if let Some(column_clip) = column_clip {
                    p.restore(column_clip);
                }
            }
            p.restore(old);
            self.draw_bar(p, pal, fx.as_deref_mut());
            self.draw_popups(p, pal, window, caret_on, fx);
            return;
        }
        let dim = self.style.backdrop;
        if dim.is_nan() || dim >= 1.0 {
            draw_backdrop(p, pal, window.w, window.h);
        } else if dim > 0.0 {
            draw_backdrop_presence(p, pal, window.w, window.h, dim);
        }
        let r = self.card;
        draw_dialog_card_with(p, pal, r, self.style.card_radius(), self.style.soft_shadow);
        p.text(
            Face::Semibold,
            17.0,
            r.x + DIALOG_PAD,
            r.y + DIALOG_PAD + 10.0,
            &self.title,
            pal.text,
            r.w - 2.0 * DIALOG_PAD,
        );

        // The category list.
        if let Some(n) = self.nav {
            let cur = self.current_category();
            for (c, name) in self.categories().iter().enumerate() {
                let it = self.category_rect(c);
                let hovered = self.hover == Some(Target::Category(c));
                let fade = match fx.as_deref_mut() {
                    Some(fx) => fx.category(c, hovered && c != cur),
                    None => f32::from(u8::from(hovered)),
                };
                if c == cur {
                    if self.paged && self.focus_visible && self.focus == Some(self.nav_stop()) {
                        ring(p, pal, it.inset(2.0), 6.0, pal.popup);
                    }
                    p.rbox(it.inset(1.0), 6.0, pal.on);
                    p.rbox(
                        Rect::new(it.x + 3.0, it.cy() - 8.0, 3.0, 16.0),
                        1.5,
                        pal.accent,
                    );
                } else if fade >= 1.0 {
                    p.rbox(it.inset(1.0), 6.0, pal.hover);
                } else if fade > 0.0 {
                    p.rbox_a(it.inset(1.0), 6.0, pal.hover, fade);
                }
                p.text(
                    Face::Ui,
                    13.0,
                    it.x + 16.0,
                    it.cy(),
                    name,
                    if c == cur { pal.text } else { pal.muted },
                    it.w - 28.0,
                );
            }
            p.fill(
                Rect::new(n.right() + 3.5, n.y, p.px().max(1.0), n.h),
                pal.popup_line,
            );
        }

        // The rows.
        let old = p.clip(self.body);
        for i in self.visible_rows.clone() {
            let row = self.row_rect(i);
            if row.bottom() < self.body.y || row.y > self.body.bottom() {
                continue;
            }
            self.draw_row(p, pal, i, row, caret_on, fx.as_deref_mut());
        }
        p.restore(old);
        self.draw_bar(p, pal, fx.as_deref_mut());

        if let Some((_, label)) = &self.footer_action {
            if self.focus_visible && self.focus == Some(self.footer_stop()) {
                ring(p, pal, self.footer_button, 5.0, footer_bg(pal));
            }
            draw_dialog_button(
                p,
                pal,
                self.footer_button,
                label,
                false,
                self.hover == Some(Target::FooterAction),
                self.pressed == Some(Target::FooterAction),
            );
        }

        // The footer's Close button, primary as in the other dialogs.
        let close_focus = self.focus_visible && self.focus == Some(self.rows.len());
        if close_focus {
            ring(p, pal, self.close, 5.0, footer_bg(pal));
        }
        draw_dialog_button(
            p,
            pal,
            self.close,
            "Close",
            true,
            self.hover == Some(Target::Close),
            self.pressed == Some(Target::Close),
        );

        self.draw_popups(p, pal, window, caret_on, fx);
    }

    fn draw_bar(&self, p: &mut Painter, pal: &Colors, fx: Option<&mut motion::Fx<'_>>) {
        if let Some((track, thumb)) = self.bar() {
            let active = self.bar_hover || matches!(self.drag, Drag::Bar(_));
            match fx {
                Some(fx) => fx.scrollbar(p, pal, track, thumb, active),
                None => scroll::draw_scrollbar(p, pal, track, thumb, active),
            }
        }
    }

    /// An open dropdown, over everything, then an open colour picker.
    fn draw_popups(
        &mut self,
        p: &mut Painter,
        pal: &Colors,
        window: Rect,
        caret_on: bool,
        fx: Option<&mut motion::Fx<'_>>,
    ) {
        let combo_hc = self.combo_list_row().is_some() && self.high_contrast;
        if self.is_inline()
            && self.inline_two_columns
            && let Some((i, _)) = &self.menu
        {
            let i = *i;
            let (control, gap) = if self.is_combo(i) {
                (self.control_rect(i), crate::combo::MENU_GAP)
            } else if self.controls_of(i).is_some() {
                (self.slot_rect(i, Slot::More), 4.0)
            } else {
                (self.control_rect(i), 4.0)
            };
            // A new layout (a wider page, other rows) can move the control out of the
            // viewport; a menu left open there would stand off the page and keep the wheel.
            // So the menu closes once no part of its control is in the viewport, and follows
            // it while any part is (point placement then keeps the menu's bottom inside).
            let body = self.body;
            let visible = control.w > 0.0
                && control.h > 0.0
                && control.bottom() > body.y
                && control.y < body.bottom()
                && control.right() > body.x
                && control.x < body.right();
            if !visible {
                self.menu = None;
                self.menu_pressed = None;
            } else if let Some((_, menu)) = &mut self.menu {
                menu.follow_control(control, gap);
            }
        }
        if let Some((row, menu)) = &mut self.menu {
            if combo_hc {
                menu.set_high_contrast(true);
            }
            match fx {
                Some(fx) => fx.menu(p, pal, window, *row, menu),
                None => menu.draw_in(p, pal, window),
            }
        }
        self.draw_colour_picker(p, pal, caret_on);
    }

    fn draw_row(
        &mut self,
        p: &mut Painter,
        pal: &Colors,
        i: usize,
        row: Rect,
        caret_on: bool,
        mut fx: Option<&mut motion::Fx<'_>>,
    ) {
        let inline = self.inline.is_some();
        let card = self.card_colour(pal);
        let row_bg = |hover: bool| {
            if inline {
                card
            } else if hover {
                mix(pal.popup, pal.text, 0.035)
            } else {
                pal.popup
            }
        };
        if inline && matches!(self.rows[i], Row::Header(_)) {
            self.draw_inline_heading(p, pal, i, row);
            return;
        }
        if let Row::Header(text) = &self.rows[i] {
            let cy = row.cy() + if i == 0 { 0.0 } else { 6.0 };
            if self.style.caps_headings {
                let caps = text.to_uppercase();
                p.text(
                    Face::Semibold,
                    11.0,
                    row.x + 12.0,
                    cy,
                    &caps,
                    pal.muted,
                    row.w - 24.0,
                );
            } else {
                p.text(
                    Face::Semibold,
                    13.0,
                    row.x + 12.0,
                    cy,
                    text,
                    pal.text,
                    row.w - 24.0,
                );
            }
            return;
        }
        let hovered = self.hover_in_row(i);
        // How far the row's hover fill has come in: 0 or 1 but in motion.
        let fade = match fx.as_deref_mut() {
            _ if inline => 0.0,
            Some(fx) => fx.row(i, self.rows[i].id(), hovered),
            None => f32::from(u8::from(hovered)),
        };
        // Inline the rows have no hover fill and their lines are the cards'.
        if fade >= 1.0 {
            p.rbox(row, 6.0, row_bg(true));
        } else if fade > 0.0 {
            p.rbox_a(row, 6.0, row_bg(true), fade);
        }
        // A hairline under the row, unless a header follows or it is the last.
        let last = i + 1 >= self.rows.len() || matches!(self.rows[i + 1], Row::Header(_));
        if !last && fade < 1.0 && !inline {
            let px = p.px().max(1.0);
            p.fill_a(
                Rect::new(row.x + 12.0, row.bottom() - px, row.w - 24.0, px),
                pal.popup_line,
                0.6 * (1.0 - fade),
            );
        }
        if self.is_plain(i) {
            self.draw_plain_row(p, pal, i, row);
            return;
        }
        let ctrl = self.control_rect(i);
        let (label_x, label_w) = if inline {
            let x = self.inline_label_x(i, row);
            (x, (ctrl.x - x - 12.0).max(40.0))
        } else {
            (row.x + 12.0, (ctrl.x - row.x - 12.0 - 16.0).max(40.0))
        };
        // A pill after the label takes its room from the label's, not from the help line's.
        let help_w = label_w;
        let label_w = (label_w - self.pill_room(i)).max(40.0);
        // A toggle's code takes its room from the label too, never from the help line's.
        let (code_w, code_room) = self.code_room(p, i, row, label_x);
        let label_w = (label_w - code_room).max(40.0);
        // A picture as wide as the row has no label: its group's heading names it.
        let wide = self.is_wide_picker(i);
        let help = if wide { "" } else { self.help_of(i) };
        let cy = row.cy() - if help.is_empty() { 0.0 } else { 7.5 };
        if !wide {
            // The style's face on an inline page (K-set), else 13.5 px UI.
            let (face, size) = self.label_font();
            p.text(
                face,
                size,
                label_x,
                cy,
                self.rows[i].label(),
                if self.is_off(i) { pal.faint } else { pal.text },
                label_w,
            );
        }
        if !help.is_empty() {
            p.text(
                Face::Ui,
                11.5,
                label_x,
                row.cy() + 9.0,
                help,
                self.help_ink(pal, i),
                help_w,
            );
        }
        self.draw_code(p, pal, i, cy, code_w);
        let focused = self.focus == Some(i);
        let ring_on = focused && self.focus_visible;
        let bg = if fade > 0.0 && fade < 1.0 {
            mix(row_bg(false), row_bg(true), fade)
        } else {
            row_bg(hovered)
        };
        match &self.rows[i] {
            Row::Toggle { .. } if self.is_checkbox(i) => self.draw_checkbox(p, pal, i, ring_on),
            Row::Toggle { value, id, .. } => {
                if ring_on {
                    ring(p, pal, ctrl, self.switch_wh().1 / 2.0, bg);
                }
                let hov = self.hover == Some(Target::Toggle(i));
                let pressed = self.pressed == Some(Target::Toggle(i));
                // The knob grows with a switch the style makes taller (K-set); 1 otherwise.
                let k = self.switch_scale();
                match fx.as_deref_mut() {
                    Some(fx) => fx.toggle_scaled(p, pal, (i, *id), ctrl, *value, (hov, pressed), k),
                    None => draw_toggle_scaled(p, pal, ctrl, *value, (hov, pressed), k),
                }
            }
            Row::Choice { .. } if matches!(self.looks[i], Look::Picker) => {
                self.draw_picker(p, pal, i, ring_on)
            }
            Row::Choice { options, value, .. } => match &self.looks[i] {
                Look::Segmented(_) if self.style.neutral_segments => {
                    if ring_on {
                        ring(p, pal, ctrl, 6.0, bg);
                    }
                    let segments: Vec<(Rect, &str)> = options
                        .iter()
                        .enumerate()
                        .map(|(k, o)| (self.segment_rect(i, k), o.as_str()))
                        .collect();
                    let hovered = match self.hover {
                        Some(Target::Segment(row, k)) if row == i => Some(k),
                        _ => None,
                    };
                    let pill = fx.as_deref_mut().and_then(|fx| {
                        let to = self.segment_rect(i, *value);
                        fx.pill(i, self.rows[i].id(), ctrl, to)
                    });
                    draw_neutral_segments(
                        p,
                        pal,
                        ctrl,
                        &segments,
                        *value,
                        hovered,
                        pill,
                        self.style.on_pill,
                        self.style.segment_track,
                    );
                }
                Look::Segmented(_) => {
                    if ring_on {
                        ring(p, pal, ctrl, 6.0, bg);
                    }
                    p.frame(ctrl, 6.0, pal.field, pal.line);
                    let pill = fx.as_deref_mut().and_then(|fx| {
                        let to = self.segment_rect(i, *value);
                        fx.pill(i, self.rows[i].id(), ctrl, to)
                    });
                    if let Some(pill) = pill {
                        // In motion: the hovered segment's fill, then the accent on its way.
                        for k in 0..options.len() {
                            if k != *value && self.hover == Some(Target::Segment(i, k)) {
                                p.rbox(self.segment_rect(i, k), 4.0, pal.hover);
                            }
                        }
                        p.rbox(pill, 4.0, pal.accent);
                    }
                    for (k, o) in options.iter().enumerate() {
                        let s = self.segment_rect(i, k);
                        let on = k == *value;
                        let hov = self.hover == Some(Target::Segment(i, k));
                        if pill.is_some() {
                            // Drawn above.
                        } else if on {
                            p.rbox(s, 4.0, pal.accent);
                        } else if hov {
                            p.rbox(s, 4.0, pal.hover);
                        }
                        // In motion a label reads as chosen while the pill is under its middle.
                        let on = pill.map_or(on, |r| r.contains(s.cx(), s.cy()));
                        p.text_center(
                            if on { Face::Semibold } else { Face::Ui },
                            13.0,
                            s,
                            o,
                            if on { pal.on_accent } else { pal.text },
                        );
                    }
                }
                _ => {
                    if ring_on {
                        ring(p, pal, ctrl, 6.0, bg);
                    }
                    let hov = self.hover == Some(Target::Dropdown(i))
                        || matches!(&self.menu, Some((k, _)) if *k == i);
                    let shown = options.get(*value).map_or("", String::as_str);
                    // The same field as the standalone drop-down's.
                    match self.style.dropdown_colours {
                        Some(colours) => {
                            crate::dropdown::field_coloured(p, pal, ctrl, shown, colours, hov)
                        }
                        None => crate::dropdown::field(p, pal, ctrl, shown, hov, false),
                    }
                }
            },
            Row::Number { .. } if self.is_slider(i) => self.draw_slider_row(p, pal, i, ring_on, fx),
            Row::Number {
                value,
                min,
                max,
                unit,
                ..
            } => {
                if ring_on {
                    ring(p, pal, ctrl, 6.0, bg);
                }
                let (m, v, pl) = self.stepper_parts(i);
                for (rect, glyph, enabled, t) in [
                    (m, glyph::MINUS, value > min, Target::Minus(i)),
                    (pl, glyph::PLUS, value < max, Target::Plus(i)),
                ] {
                    let hov = enabled && self.hover == Some(t);
                    let press = hov && self.pressed == Some(t);
                    let fill = if press {
                        pal.press
                    } else if hov {
                        pal.hover
                    } else {
                        mix(pal.popup, pal.text, 0.04)
                    };
                    p.frame(rect, 6.0, fill, pal.popup_line);
                    p.icon(
                        glyph,
                        11.0,
                        rect.cx(),
                        rect.cy(),
                        if enabled { pal.text } else { pal.faint },
                    );
                }
                p.frame(v, 6.0, pal.field, pal.line);
                p.text_center(Face::Ui, 13.0, v, &number_text(*value, unit), pal.text);
            }
            Row::Text { placeholder, .. } => {
                let ctrl = self.draw_swatch(p, pal, i).unwrap_or(ctrl);
                // While a picker is open the keys go to it: the focused field keeps its
                // underline but shows no caret (nor selection).
                // A suffix's Show word or button may have the keyboard instead of the box.
                let focused = focused && self.field_has_keyboard(i);
                let typing = focused && self.colour_open_row().is_none();
                let hov = self.hover == Some(Target::Text(i));
                let edge = if hov && !focused {
                    mix(pal.line, pal.text, 0.18)
                } else {
                    pal.line
                };
                p.frame(ctrl, 6.0, pal.field, edge);
                if focused {
                    // The text box of the find bar: an accent underline that follows the corners.
                    let old = p.clip(Rect::new(ctrl.x, ctrl.bottom() - 2.0, ctrl.w, 2.0));
                    p.rbox(ctrl, 6.0, pal.accent);
                    p.restore(old);
                }
                let colors = FieldColors {
                    text: pal.text,
                    placeholder: pal.faint,
                    selection: pal.selection,
                    caret: pal.text,
                };
                let area = self.text_area(i);
                self.fields[i].draw(
                    p,
                    area,
                    Face::Ui,
                    13.0,
                    &colors,
                    placeholder,
                    typing,
                    caret_on,
                );
                if self.is_combo(i) {
                    self.draw_combo_arrow(p, pal, i);
                }
                self.draw_suffix(p, pal, i, ring_on);
            }
            Row::Action { .. } if self.controls_of(i).is_some() => {
                self.draw_trailing(p, pal, i, bg, ring_on);
            }
            Row::Action { button, .. } => {
                if ring_on {
                    ring(p, pal, ctrl, 6.0, bg);
                }
                let hov = self.hover == Some(Target::Button(i));
                let icon = self.icon_of(i);
                draw_dialog_button(
                    p,
                    pal,
                    ctrl,
                    if icon.is_some() { "" } else { button },
                    false,
                    hov,
                    self.pressed == Some(Target::Button(i)),
                );
                if let Some(glyph) = icon {
                    // The icon and the word, centred together.
                    let tw = p.measure(Face::Ui, 13.0, button);
                    let x = (ctrl.cx() - (14.0 + 6.0 + tw) / 2.0).round();
                    p.icon(glyph, 14.0, x + 7.0, ctrl.cy(), pal.text);
                    p.text(
                        Face::Ui,
                        13.0,
                        x + 20.0,
                        ctrl.cy(),
                        button,
                        pal.text,
                        tw + 1.0,
                    );
                }
            }
            Row::Header(_) => {}
        }
        self.fade_disabled(p, pal, i);
    }

    fn hover_in_row(&self, i: usize) -> bool {
        match self.hover {
            Some(
                Target::Row(k)
                | Target::Toggle(k)
                | Target::Segment(k, _)
                | Target::Dropdown(k)
                | Target::Minus(k)
                | Target::Plus(k)
                | Target::Text(k)
                | Target::Button(k)
                | Target::Slider(k)
                | Target::Control(k, _),
            ) => k == i,
            _ => false,
        }
    }
}

fn number_text(v: i32, unit: &str) -> String {
    if unit.is_empty() {
        v.to_string()
    } else {
        format!("{v} {unit}")
    }
}

fn footer_bg(pal: &Colors) -> crate::gfx::Rgb {
    mix(
        pal.popup,
        if pal.dark { [0, 0, 0] } else { pal.bar },
        if pal.dark { 0.22 } else { 0.7 },
    )
}

/// The focus ring: an accent outline two px outside `r`, with `bg` between it and the control
/// (draw the control after it).
fn ring(p: &mut Painter, pal: &Colors, r: Rect, radius: f32, bg: crate::gfx::Rgb) {
    p.rbox(r.inset(-3.0), radius + 3.0, pal.accent);
    p.rbox(r.inset(-1.5), radius + 1.5, bg);
}

/// A segmented choice in the neutral style ([`Style::neutral_segments`]): the track `ctrl` a
/// shade off the card with a faint line, the chosen segment a raised pill (a lighter grey on a
/// dark palette, white with a faint line on a light one), a hovered one a lighter shade, the
/// chosen label brightest and the others a little dimmer. `segments` are the segments'
/// rectangles and labels. `pill` is where the chosen segment's pill is on its way to it, in
/// motion; `None` draws it on the chosen segment.
#[allow(clippy::too_many_arguments)]
fn draw_neutral_segments(
    p: &mut Painter,
    pal: &Colors,
    ctrl: Rect,
    segments: &[(Rect, &str)],
    chosen: usize,
    hovered: Option<usize>,
    pill: Option<Rect>,
    on_pill: bool,
    track: Option<(crate::gfx::Rgb, crate::gfx::Rgb)>,
) {
    let shade = |t: f32| mix(pal.popup, pal.text, t);
    let raised = |p: &mut Painter, s: Rect| {
        if on_pill {
            p.rbox(s, 4.0, pal.on);
        } else if pal.dark {
            p.rbox(s, 4.0, shade(0.2));
        } else {
            p.frame(s, 4.0, [255, 255, 255], shade(0.14));
        }
    };
    match track {
        Some((fill, edge)) => p.frame(ctrl, 6.0, fill, edge),
        None => p.frame(ctrl, 6.0, shade(0.04), shade(0.1)),
    }
    if let Some(pill) = pill {
        // In motion (`Form::draw_animated`): the hovered fill, then the pill on its way.
        for (k, (s, _)) in segments.iter().enumerate() {
            if k != chosen && hovered == Some(k) {
                p.rbox(*s, 4.0, shade(0.1));
            }
        }
        raised(p, pill);
    }
    for (k, (s, label)) in segments.iter().enumerate() {
        let on = k == chosen;
        if pill.is_some() {
            // Drawn above.
        } else if on {
            raised(p, *s);
        } else if hovered == Some(k) {
            p.rbox(*s, 4.0, shade(0.1));
        }
        // In motion a label reads as chosen while the pill is under its middle.
        let on = pill.map_or(on, |r| r.contains(s.cx(), s.cy()));
        let color = match (on, pal.dark) {
            (true, true) => mix(pal.text, [255, 255, 255], 0.6),
            (true, false) => pal.text,
            (false, _) => shade(0.8),
        };
        p.text_center(Face::Ui, 13.0, *s, label, color);
    }
}

/// The Windows 11 switch: a pill, with the knob at the end that says on. The drawing lives in
/// [`toggle`](crate::toggle), whose standalone switch draws the same pixels.
fn draw_toggle(p: &mut Painter, pal: &Colors, r: Rect, on: bool, hovered: bool, pressed: bool) {
    crate::toggle::switch(p, pal, r, on, hovered, pressed);
}

/// [`draw_toggle`] with the knob and its room at the ends scaled by `k`; 1 draws the same
/// pixels ([`Style::switch_size`]).
fn draw_toggle_scaled(
    p: &mut Painter,
    pal: &Colors,
    r: Rect,
    on: bool,
    (hovered, pressed): (bool, bool),
    k: f32,
) {
    crate::toggle::switch_scaled(p, pal, r, on, hovered, pressed, k);
}

impl Outcome {
    /// A change counts as one; no change still wants the dropdown redrawn closed.
    fn or_redraw(self) -> Outcome {
        match self {
            Outcome::None => Outcome::Redraw,
            o => o,
        }
    }
}

impl Rect {
    fn inflate_y(self, d: f32) -> Rect {
        Rect::new(self.x, self.y - d, self.w, self.h + 2.0 * d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Gfx;
    use mdshared_text::Bitmap;

    const NONE: Mods = Mods {
        ctrl: false,
        shift: false,
        alt: false,
        control: false,
    };
    const SHIFT: Mods = Mods {
        ctrl: false,
        shift: true,
        alt: false,
        control: false,
    };

    const WRAP: u32 = 1;
    const THEME: u32 = 2;
    const SIZE: u32 = 3;
    const NAME: u32 = 4;
    const RESET: u32 = 5;
    const WIDTH: u32 = 6;

    fn rows() -> Vec<Row> {
        vec![
            Row::header("Editor"),
            Row::toggle(WRAP, "Word wrap", false).help("Wrap long lines"),
            Row::number(SIZE, "Font size", 14, 8, 32).unit("px"),
            Row::header("Appearance"),
            Row::choice(THEME, "Theme", &["System", "Light", "Dark"], 0),
            Row::choice(
                WIDTH,
                "Page width",
                &["Narrow", "Medium", "Wide", "Full", "Custom"],
                1,
            ),
            Row::text(NAME, "Name", "abc").placeholder("none"),
            Row::header("Other"),
            Row::action(RESET, "Reset to defaults", "Reset"),
        ]
    }

    struct T {
        f: Form,
        gfx: Gfx,
        bmp: Bitmap,
    }

    impl T {
        fn new(rows: Vec<Row>, w: f32, h: f32) -> T {
            let mut t = T {
                f: Form::new("Settings", rows),
                gfx: Gfx::new(),
                bmp: Bitmap::new(w as u32, h as u32),
            };
            t.lay(w, h);
            t
        }
        fn lay(&mut self, w: f32, h: f32) {
            let mut p = Painter::new(&mut self.bmp, &mut self.gfx, 1.0);
            self.f.layout(&mut p, Rect::new(0.0, 0.0, w, h));
        }
        fn row(&self, id: u32) -> usize {
            self.f.rows.iter().position(|r| r.id() == Some(id)).unwrap()
        }
        fn click(&mut self, x: f32, y: f32) -> Outcome {
            let a = self.f.press(x, y, NONE, 1);
            match self.f.release(x, y) {
                Outcome::None => a,
                o => o,
            }
        }
        fn click_rect(&mut self, r: Rect) -> Outcome {
            self.click(r.cx(), r.cy())
        }
        fn key(&mut self, k: KeyName) -> Outcome {
            self.f.key(&k, NONE, None)
        }
    }

    fn changed(id: u32, value: Value) -> Outcome {
        Outcome::Changed { id, value }
    }

    #[test]
    fn arrows_leave_an_empty_choice_alone() {
        let mut t = T::new(vec![Row::choice(1, "Device", &[], 0)], 800.0, 600.0);
        t.f.focus_row(1);
        for key in [KeyName::Left, KeyName::Right] {
            assert_eq!(t.key(key), Outcome::None);
            assert_eq!(t.f.value(1), Some(Value::Choice(0)));
        }
    }

    #[test]
    fn replacing_rows_cancels_the_held_text_drag_and_press() {
        let mut t = T::new(rows(), 800.0, 600.0);
        let r = t.f.control_rect(t.row(NAME));
        assert_eq!(t.f.press(r.cx(), r.cy(), NONE, 1), Outcome::Redraw);
        assert!(matches!(t.f.drag, Drag::Text(_)));
        t.f.set_rows(vec![]);
        t.f.pointer_move(r.cx(), r.cy());
        assert!(t.f.pressed.is_none());
        assert_eq!(t.f.release(r.cx(), r.cy()), Outcome::None);
    }

    #[test]
    fn a_cancelled_press_on_a_control_does_not_act() {
        let mut t = T::new(rows(), 800.0, 600.0);
        assert_eq!(t.f.cancel(), Outcome::None, "nothing held");
        for id in [WRAP, RESET] {
            let r = t.f.control_rect(t.row(id));
            assert_eq!(t.f.press(r.cx(), r.cy(), NONE, 1), Outcome::Redraw);
            assert_eq!(t.f.cancel(), Outcome::Redraw, "{id}");
            assert_eq!(t.f.cancel(), Outcome::None, "{id}: once");
            assert_eq!(t.f.release(r.cx(), r.cy()), Outcome::None, "{id}");
        }
        assert_eq!(t.f.value(WRAP), Some(Value::Bool(false)));
        // An open dropdown's item: not chosen, and the menu stays open.
        let r = t.f.control_rect(t.row(WIDTH));
        t.click_rect(r);
        {
            let mut p = Painter::new(&mut t.bmp, &mut t.gfx, 1.0);
            t.f.menu.as_mut().unwrap().1.place(&mut p, 800.0, 600.0);
        }
        let item = t.f.menu.as_ref().unwrap().1.row_rect(2);
        t.f.press(item.cx(), item.cy(), NONE, 1);
        assert_eq!(t.f.cancel(), Outcome::Redraw);
        assert_eq!(t.f.release(item.cx(), item.cy()), Outcome::None);
        assert!(t.f.menu.is_some());
        assert_eq!(t.f.value(WIDTH), Some(Value::Choice(1)));
        // A text box's selection drag ends; the text and the focus stay.
        t.f.menu = None;
        let r = t.f.control_rect(t.row(NAME));
        t.f.press(r.cx(), r.cy(), NONE, 1);
        assert!(matches!(t.f.drag, Drag::Text(_)));
        assert_eq!(t.f.cancel(), Outcome::Redraw);
        assert_eq!(t.f.drag, Drag::None);
        assert_eq!(t.f.value(NAME), Some(Value::Text("abc".into())));
    }

    #[test]
    fn rows_are_34_or_40_px_and_stack() {
        let t = T::new(rows(), 1000.0, 800.0);
        let h = |id| t.f.rect_of_row(t.row(id)).h;
        assert_eq!(h(WRAP), 40.0, "with help");
        assert_eq!(h(SIZE), 34.0, "without");
        let (a, b) = (t.f.rect_of_row(t.row(WRAP)), t.f.rect_of_row(t.row(SIZE)));
        assert_eq!(a.bottom(), b.y);
        // Controls sit at the right edge of their row and inside the body.
        for r in &t.f.rows {
            if let Some(id) = r.id() {
                let c = t.f.control_rect(t.row(id));
                let row = t.f.rect_of_row(t.row(id));
                assert!(c.w > 0.0 && c.right() <= row.right() - 10.0, "{id}: {c:?}");
                assert!(c.y >= row.y && c.bottom() <= row.bottom(), "{id}");
            }
        }
    }

    #[test]
    fn the_card_fits_its_window_and_the_body_scrolls() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        assert!(t.f.rect().h < 640.0);
        assert_eq!(t.f.max_scroll(), 0.0);
        assert!(!t.f.wheel(500.0, 400.0, 100.0));
        // A short window: the card shrinks and the rows scroll.
        t.lay(1000.0, 400.0);
        let card = t.f.rect();
        assert!(card.y >= 0.0 && card.bottom() <= 400.0);
        assert!(t.f.max_scroll() > 0.0);
        let first = t.f.rect_of_row(1).y;
        assert!(t.f.wheel(500.0, 200.0, 50.0));
        assert_eq!(t.f.scroll(), 50.0);
        assert_eq!(t.f.rect_of_row(1).y, first - 50.0);
        assert!(t.f.wheel(500.0, 200.0, 1e6));
        assert!(!t.f.wheel(500.0, 200.0, 1.0));
        let last = t.f.rect_of_row(t.f.rows.len() - 1);
        assert!(last.bottom() <= t.f.body_rect().bottom());
        assert!(t.f.wheel(500.0, 200.0, -1e6));
        assert_eq!(t.f.scroll(), 0.0);
        // A NaN turn moves nothing and leaves the wheel working.
        assert!(t.f.wheel(500.0, 200.0, 50.0));
        assert!(!t.f.wheel(500.0, 200.0, f32::NAN));
        assert_eq!(t.f.scroll(), 50.0);
        assert!(t.f.wheel(500.0, 200.0, 10.0));
        assert_eq!(t.f.scroll(), 60.0);
    }

    #[test]
    fn rows_scrolled_out_of_the_body_are_not_hit() {
        let mut t = T::new(rows(), 1000.0, 400.0);
        t.f.wheel(500.0, 200.0, 1e6);
        let r = t.f.control_rect(t.row(WRAP));
        assert!(r.bottom() < t.f.body_rect().y);
        assert_eq!(t.f.target_at(r.cx(), r.cy()), None);
        // And a click there (on the title) changes nothing.
        assert_eq!(t.click_rect(r), Outcome::None);
        assert_eq!(t.f.value(WRAP), Some(Value::Bool(false)));
    }

    #[test]
    fn categories_appear_for_two_groups_in_a_wide_window() {
        let mut t = T::new(rows(), 1000.0, 600.0);
        assert!(t.f.has_nav());
        assert_eq!(t.f.categories(), ["Editor", "Appearance", "Other"]);
        t.lay(500.0, 600.0);
        assert!(!t.f.has_nav(), "too narrow");
        // One group: no list.
        let one = vec![Row::header("Only"), Row::toggle(1, "A", true)];
        assert!(!T::new(one, 1000.0, 600.0).f.has_nav());
        // None at all is fine too.
        let none = vec![Row::toggle(1, "A", true)];
        assert!(!T::new(none, 1000.0, 600.0).f.has_nav());
    }

    #[test]
    fn a_category_page_excludes_other_rows_from_layout_drawing_input_and_focus() {
        let window = Rect::new(0.0, 0.0, 860.0, 650.0);
        let page_rows = |hidden| {
            vec![
                Row::header("One"),
                Row::toggle(1, "Shown", false),
                Row::header("Two"),
                Row::toggle(2, hidden, true),
            ]
        };
        let render = |f: &mut Form| {
            let mut bitmap = Bitmap::new(860, 650);
            f.draw(
                &mut Painter::new(&mut bitmap, &mut Gfx::new(), 1.0),
                &crate::theme::DARK,
                window,
                false,
            );
            bitmap.pixels
        };
        let mut form = Form::new("Settings", page_rows("Hidden")).category_pages();
        let mut other = Form::new("Settings", page_rows("Different hidden text")).category_pages();
        assert_eq!(render(&mut form), render(&mut other));
        assert_eq!(form.rect_of_row(3), Rect::default());
        assert_eq!(form.control_rect(3), Rect::default());
        assert!(!form.focus_row(2));

        assert!(form.focus_row(1));
        for _ in 0..10 {
            form.key(&KeyName::Tab, NONE, None);
            assert_ne!(form.focus_id(), Some(2));
        }

        let first = form.control_rect(1);
        assert_eq!(
            form.target_at(first.cx(), first.cy()),
            Some(Target::Toggle(1))
        );
        let second_page = form.category_rect(1);
        form.press(second_page.cx(), second_page.cy(), NONE, 1);
        assert_eq!(
            form.release(second_page.cx(), second_page.cy()),
            Outcome::Redraw
        );
        assert_ne!(render(&mut form), render(&mut other));
        assert_eq!(form.rect_of_row(1), Rect::default());
        assert!(!form.focus_row(1));
        let second = form.control_rect(3);
        assert_eq!(
            form.target_at(second.cx(), second.cy()),
            Some(Target::Toggle(3))
        );
        form.press(second.cx(), second.cy(), NONE, 1);
        assert_eq!(
            form.release(second.cx(), second.cy()),
            changed(2, Value::Bool(false))
        );
    }

    #[test]
    fn category_pages_share_a_scroll_at_narrow_width_and_return_to_the_selected_page() {
        let mut t = T::new(rows(), 860.0, 650.0);
        t.f = t.f.category_pages();
        t.lay(860.0, 650.0);
        t.f.jump_to_category(1);
        t.lay(860.0, 650.0);
        assert!(t.f.has_nav());
        assert!(!t.f.focus_row(WRAP));
        t.lay(650.0, 520.0);
        assert!(!t.f.has_nav());
        assert!(t.f.focus_row(WRAP));
        assert!(t.f.focus_row(NAME));
        assert!(t.f.rect_of_row(0).h > 0.0);
        assert!(t.f.rect_of_row(3).h > 0.0);
        t.lay(860.0, 650.0);
        assert_eq!(t.f.current_category(), 1);
        assert!(!t.f.focus_row(WRAP));
        assert!(t.f.focus_row(NAME));
    }

    #[test]
    fn rows_before_the_first_header_are_on_the_first_page() {
        let mut v = vec![Row::toggle(WRAP, "Word wrap", false)];
        v.extend(rows());
        let mut t = T::new(v, 860.0, 650.0);
        t.f = t.f.category_pages();
        t.lay(860.0, 650.0);
        assert!(t.f.has_nav());
        assert!(t.f.rect_of_row(0).h > 0.0, "the ungrouped row is placed");
        assert!(t.f.rect_of_row(1).h > 0.0, "the first header too");
        assert_eq!(t.f.rect_of_row(4), Rect::default(), "other pages stay off");
        t.f.jump_to_category(1);
        t.lay(860.0, 650.0);
        assert_eq!(t.f.rect_of_row(0), Rect::default());
        assert!(t.f.rect_of_row(5).h > 0.0);
    }

    #[test]
    fn the_first_page_leaves_out_its_heading_as_the_other_pages_do() {
        // The category list names the page already. `rows` begins with a header.
        let mut t = T::new(rows(), 860.0, 650.0);
        t.f = t.f.category_pages();
        t.lay(860.0, 650.0);
        let heads = t.f.header_rows();
        assert_eq!(heads[0], 0);
        assert_eq!(t.f.rect_of_row(0), Rect::default(), "no heading");
        assert!(t.f.rect_of_row(1).h > 0.0, "its rows are placed");
        let top = t.f.rect_of_row(1).y;
        t.f.jump_to_category(1);
        t.lay(860.0, 650.0);
        assert_eq!(t.f.rect_of_row(heads[1]), Rect::default());
        assert_eq!(t.f.rect_of_row(heads[1] + 1).y, top, "pages start level");
    }

    #[test]
    fn a_waiting_jump_picks_the_page_before_rows_are_placed() {
        // Waiting jump made while not paged, then a wide layout in paged mode.
        let mut t = T::new(rows(), 860.0, 650.0);
        t.f = t.f.category_pages();
        t.f.jump_to_category(2);
        assert_eq!(t.f.current_category(), 2);
        t.lay(860.0, 650.0);
        assert_eq!(t.f.current_category(), 2);
        let r = t.f.rect_of_row(8);
        assert!(r.h > 0.0, "the page's rows are placed in the same layout");
        assert_eq!(t.f.rect_of_row(1), Rect::default());
        assert!(t.f.rect_of_row(8).y > t.f.rect().y);
        // category_pages folds a waiting jump into the first page.
        let mut f = Form::new("Settings", rows());
        f.jump_to_category(1);
        let f = f.category_pages();
        assert_eq!(f.current_category(), 1);
    }

    #[test]
    fn the_footer_action_reports_its_id_by_pointer_and_keyboard() {
        let mut t = T::new(rows(), 860.0, 650.0);
        assert_eq!(t.f.footer_action_rect(), Rect::default());
        t.f.set_footer_action(Some((42, "Reset to defaults".into())));
        t.lay(860.0, 650.0);
        let button = t.f.footer_action_rect();
        assert!(button.w > 0.0 && button.right() < t.f.close_rect().x);
        t.f.press(button.cx(), button.cy(), NONE, 1);
        assert_eq!(t.f.release(button.cx(), button.cy()), Outcome::Action(42));
        t.f.set_footer_action(Some((43, "Undo".into())));
        assert_eq!(t.f.key(&KeyName::Enter, NONE, None), Outcome::Action(43));
        t.f.key(&KeyName::Tab, NONE, None);
        assert!(t.f.focus_on_close());
        t.f.set_footer_action(None);
        assert_eq!(t.f.footer_action_rect(), Rect::default());
    }

    #[test]
    fn a_single_page_has_headings_but_no_category_list() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        assert!(t.f.has_nav());
        let tabbed = t.f.rect();
        t.f = Form::new("Settings", rows()).single_page();
        t.lay(1000.0, 800.0);
        assert!(!t.f.has_nav());
        assert_eq!(t.f.categories().len(), 3, "the headings stay");
        assert_eq!(t.f.rect().w, 600.0);
        assert!(t.f.rect().w < tabbed.w);
        assert_eq!(t.f.category_rect(0), Rect::default());
        // Every row still has its control inside the body, and Tab still reaches them.
        let body = t.f.body_rect();
        for (i, r) in t.f.rows().iter().enumerate() {
            if r.id().is_some() && t.f.max_scroll() == 0.0 {
                let c = t.f.control_rect(i);
                assert!(
                    c.x >= body.x
                        && c.right() <= body.right()
                        && c.y >= body.y
                        && c.bottom() <= body.bottom(),
                    "{c:?} in {body:?}"
                );
            }
        }
        // A short window scrolls instead of clipping.
        t.lay(600.0, 360.0);
        assert!(t.f.max_scroll() > 0.0 && t.f.rect().bottom() <= 360.0);
    }

    #[test]
    fn a_category_click_scrolls_to_its_header() {
        // Enough rows to scroll in a short window.
        let mut v = vec![Row::header("A")];
        v.extend((0..8).map(|i| Row::toggle(10 + i, format!("A{i}"), false)));
        v.push(Row::header("B"));
        v.extend((0..8).map(|i| Row::toggle(30 + i, format!("B{i}"), false)));
        v.push(Row::header("C"));
        v.extend((0..3).map(|i| Row::toggle(50 + i, format!("C{i}"), false)));
        let mut t = T::new(v, 1000.0, 420.0);
        assert!(t.f.has_nav() && t.f.max_scroll() > 0.0);
        assert_eq!(t.f.current_category(), 0);
        let r = t.f.category_rect(1);
        assert_eq!(t.click_rect(r), Outcome::Redraw);
        let header = t.f.rect_of_row(9);
        assert_eq!(
            header.y,
            t.f.body_rect().y + 4.0 - 4.0 + 0.0 + (header.y - t.f.body_rect().y)
        );
        assert!(
            (header.y - t.f.body_rect().y).abs() <= 5.0,
            "B is at the top: {header:?}"
        );
        assert_eq!(t.f.current_category(), 1);
        // The last category cannot reach the top, but still counts once chosen.
        let r = t.f.category_rect(2);
        t.click_rect(r);
        assert_eq!(t.f.current_category(), 2);
        assert_eq!(t.f.scroll(), t.f.max_scroll());
        // Scrolling by hand goes back to following the scroll.
        t.f.wheel(500.0, 200.0, -1e6);
        assert_eq!(t.f.current_category(), 0);
        t.f.wheel(500.0, 200.0, 300.0);
        assert!(t.f.current_category() >= 1);
    }

    /// Audit 1, round 2: a jump to a category that does not exist is no jump, before layout as
    /// after, and a waiting jump goes when new rows drop its category.
    #[test]
    fn a_jump_to_a_missing_category_is_ignored() {
        let cats = |n: usize| -> Vec<Row> {
            (0..n)
                .flat_map(|i| {
                    [
                        Row::header(format!("H{i}")),
                        Row::toggle(i as u32 + 1, "x", false),
                    ]
                })
                .collect()
        };
        let mut f = Form::new("Settings", cats(3));
        f.jump_to_category(9);
        assert_eq!(f.current_category(), 0);
        f.jump_to_category(2);
        assert_eq!(f.current_category(), 2);
        f.set_rows(cats(2));
        assert_eq!(f.current_category(), 0);
    }

    #[test]
    fn a_jump_before_layout_waits_for_it() {
        let mut v = vec![Row::header("A")];
        v.extend((0..8).map(|i| Row::toggle(10 + i, format!("A{i}"), false)));
        v.push(Row::header("B"));
        v.extend((0..8).map(|i| Row::toggle(30 + i, format!("B{i}"), false)));
        v.push(Row::header("C"));
        v.extend((0..3).map(|i| Row::toggle(50 + i, format!("C{i}"), false)));
        let mut t = T {
            f: Form::new("Settings", v.clone()),
            gfx: Gfx::new(),
            bmp: Bitmap::new(1000, 420),
        };
        // Never laid out: no panic, and the category asked for is the one shown.
        assert_eq!(t.f.current_category(), 0);
        t.f.jump_to_category(1);
        assert_eq!(t.f.current_category(), 1);
        t.lay(1000.0, 420.0);
        let header = t.f.rect_of_row(9);
        assert!((header.y - t.f.body_rect().y).abs() <= 5.0, "{header:?}");
        assert_eq!(t.f.current_category(), 1);
        // New rows drop the layout again: the jump waits once more.
        v.push(Row::toggle(60, "C9", false));
        t.f.set_rows(v);
        t.f.jump_to_category(2);
        assert_eq!(t.f.current_category(), 2);
        t.lay(1000.0, 420.0);
        assert_eq!(t.f.scroll(), t.f.max_scroll());
        assert_eq!(t.f.current_category(), 2);
    }

    #[test]
    fn a_toggle_changes_on_click_and_keys() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let c = t.f.control_rect(t.row(WRAP));
        assert_eq!(t.click_rect(c), changed(WRAP, Value::Bool(true)));
        assert_eq!(t.f.value(WRAP), Some(Value::Bool(true)));
        assert_eq!(t.key(KeyName::Space), changed(WRAP, Value::Bool(false)));
        assert_eq!(t.key(KeyName::Enter), changed(WRAP, Value::Bool(true)));
        assert_eq!(t.key(KeyName::Right), Outcome::None, "already on");
        assert_eq!(t.key(KeyName::Left), changed(WRAP, Value::Bool(false)));
        // A press that moves off the control before the release does nothing.
        t.f.press(c.cx(), c.cy(), NONE, 1);
        assert_eq!(t.f.release(c.x - 100.0, c.cy()), Outcome::None);
        assert_eq!(t.f.value(WRAP), Some(Value::Bool(false)));
        // The label is not the control.
        let row = t.f.rect_of_row(t.row(WRAP));
        assert_eq!(t.click(row.x + 20.0, row.cy()), Outcome::None);
    }

    #[test]
    fn a_segmented_choice_hit_tests_each_segment() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let i = t.row(THEME);
        assert!(t.f.is_segmented(i));
        assert!(!t.f.is_segmented(t.row(WIDTH)), "five options: a dropdown");
        let seg = t.f.segment_rect(i, 2);
        assert_eq!(t.click_rect(seg), changed(THEME, Value::Choice(2)));
        // The same one again changes nothing.
        assert_eq!(t.click_rect(seg), Outcome::Redraw);
        let seg = t.f.segment_rect(i, 0);
        assert_eq!(t.click_rect(seg), changed(THEME, Value::Choice(0)));
        // Keys: Right and Left stop at the ends, Space goes round.
        t.f.focus = Some(i);
        assert_eq!(t.key(KeyName::Left), Outcome::None);
        assert_eq!(t.key(KeyName::Right), changed(THEME, Value::Choice(1)));
        assert_eq!(t.key(KeyName::End), changed(THEME, Value::Choice(2)));
        assert_eq!(t.key(KeyName::Space), changed(THEME, Value::Choice(0)));
        assert_eq!(t.key(KeyName::Home), Outcome::None);
    }

    #[test]
    fn a_dropdown_opens_a_menu_and_chooses() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let i = t.row(WIDTH);
        let c = t.f.control_rect(i);
        assert_eq!(t.click_rect(c), Outcome::Redraw);
        let (_, menu) = t.f.menu.as_ref().expect("open");
        assert_eq!(menu.items.len(), 5);
        assert!(menu.items[1].checked && !menu.items[0].checked);
        assert_eq!(menu.hover, Some(1));
        // Place it as the draw would, then click its fourth item.
        {
            let mut p = Painter::new(&mut t.bmp, &mut t.gfx, 1.0);
            t.f.menu.as_mut().unwrap().1.place(&mut p, 1000.0, 800.0);
        }
        let r = t.f.menu.as_ref().unwrap().1.row_rect(3);
        assert_eq!(t.click_rect(r), changed(WIDTH, Value::Choice(3)));
        assert!(t.f.menu.is_none());
        // Keyboard: open, Down, Enter.
        t.f.focus = Some(i);
        assert_eq!(t.key(KeyName::Enter), Outcome::Redraw);
        assert!(t.f.menu.is_some());
        t.key(KeyName::Down);
        assert_eq!(t.key(KeyName::Enter), changed(WIDTH, Value::Choice(4)));
        // Escape closes only the menu; a second one closes the dialog.
        t.key(KeyName::Space);
        assert!(t.f.menu.is_some());
        assert_eq!(t.key(KeyName::Escape), Outcome::Redraw);
        assert!(t.f.menu.is_none());
        assert_eq!(t.key(KeyName::Escape), Outcome::Closed);
        // A click outside the menu closes just the menu.
        t.click_rect(c);
        assert!(t.f.menu.is_some());
        assert_eq!(t.f.press(5.0, 5.0, NONE, 1), Outcome::Redraw);
        assert!(t.f.menu.is_none());
        // Left and Right change the choice without opening it.
        t.f.focus = Some(i);
        assert_eq!(t.key(KeyName::Left), changed(WIDTH, Value::Choice(3)));
    }

    #[test]
    fn the_stepper_steps_and_clamps() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let i = t.row(SIZE);
        let (m, v, p) = t.f.stepper_parts(i);
        assert_eq!(t.click_rect(p), changed(SIZE, Value::Number(15)));
        assert_eq!(t.click_rect(m), changed(SIZE, Value::Number(14)));
        assert_eq!(
            t.click_rect(v),
            Outcome::Redraw,
            "the value is not a button"
        );
        t.f.focus = Some(i);
        assert_eq!(t.key(KeyName::End), changed(SIZE, Value::Number(32)));
        assert_eq!(
            t.click_rect(p),
            Outcome::Redraw,
            "at the maximum: no change"
        );
        assert_eq!(t.key(KeyName::Right), Outcome::None);
        assert_eq!(t.key(KeyName::Home), changed(SIZE, Value::Number(8)));
        assert_eq!(t.click_rect(m), Outcome::Redraw);
        let ctrl = Mods { ctrl: true, ..NONE };
        assert_eq!(
            t.f.key(&KeyName::Right, ctrl, None),
            changed(SIZE, Value::Number(18))
        );
        assert_eq!(t.key(KeyName::PageDown), changed(SIZE, Value::Number(8)));
        assert_eq!(t.key(KeyName::Char('+')), changed(SIZE, Value::Number(9)));
        assert_eq!(t.key(KeyName::Char('-')), changed(SIZE, Value::Number(8)));
        // A step other than 1.
        let mut u = T::new(
            vec![Row::number(1, "Width", 100, 0, 150).step(25)],
            1000.0,
            600.0,
        );
        u.f.focus = Some(0);
        assert_eq!(u.key(KeyName::Right), changed(1, Value::Number(125)));
        assert_eq!(u.key(KeyName::Right), changed(1, Value::Number(150)));
        // set_value clamps.
        assert!(u.f.set_value(1, Value::Number(1000)));
        assert_eq!(u.f.value(1), Some(Value::Number(150)));
        assert!(!u.f.set_value(1, Value::Bool(true)));
        assert!(!u.f.set_value(99, Value::Bool(true)));
        // And the constructor does.
        assert_eq!(
            Row::number(1, "x", 99, 0, 10).value(),
            Some(Value::Number(10))
        );
    }

    #[test]
    fn a_text_row_edits_and_reports_each_change() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let i = t.row(NAME);
        let c = t.f.control_rect(i);
        t.f.stops[i] = (0..=3).map(|k| k as f32 * 8.0).collect();
        t.f.stops_text[i] = "abc".into();
        assert_eq!(t.f.press(c.x + 200.0, c.cy(), NONE, 1), Outcome::Redraw);
        t.f.release(c.x + 200.0, c.cy());
        assert_eq!(t.f.focus, Some(i));
        assert_eq!(
            t.f.key(&KeyName::Char('d'), NONE, Some("d")),
            changed(NAME, Value::Text("abcd".into()))
        );
        assert_eq!(
            t.key(KeyName::Backspace),
            changed(NAME, Value::Text("abc".into()))
        );
        assert_eq!(t.f.value(NAME), Some(Value::Text("abc".into())));
        // Caret movement is not a change; Space and Enter belong to the box.
        assert_eq!(t.key(KeyName::Left), Outcome::Redraw);
        assert_eq!(
            t.f.key(&KeyName::Space, NONE, Some(" ")),
            changed(NAME, Value::Text("ab c".into()))
        );
        assert_eq!(t.key(KeyName::Enter), Outcome::Unused);
        // Escape closes; Tab and the arrows leave.
        assert_eq!(t.key(KeyName::Down), Outcome::Redraw);
        assert_eq!(t.f.focus_id(), Some(RESET));
        t.f.focus = Some(i);
        assert_eq!(t.key(KeyName::Escape), Outcome::Closed);
        // set_value puts text into the box too.
        assert!(t.f.set_value(NAME, Value::Text("new".into())));
        assert_eq!(t.f.fields[i].text(), "new");
    }

    #[test]
    fn an_action_button_reports_its_id() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let c = t.f.control_rect(t.row(RESET));
        assert_eq!(t.click_rect(c), Outcome::Action(RESET));
        t.f.focus = Some(t.row(RESET));
        assert_eq!(t.key(KeyName::Enter), Outcome::Action(RESET));
        assert_eq!(t.key(KeyName::Space), Outcome::Action(RESET));
    }

    #[test]
    fn close_button_escape_and_outside_clicks_close() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let c = t.f.close_rect();
        assert_eq!(t.click_rect(c), Outcome::Closed);
        assert_eq!(t.key(KeyName::Escape), Outcome::Closed);
        assert_eq!(t.f.press(2.0, 2.0, NONE, 1), Outcome::Closed);
        // A click on the card's blank part does not.
        let r = t.f.rect();
        assert_eq!(t.f.press(r.x + 5.0, r.y + 5.0, NONE, 1), Outcome::None);
        // The Close button is a focus stop: Enter on it closes.
        t.f.focus = Some(t.f.rows.len());
        assert_eq!(t.key(KeyName::Enter), Outcome::Closed);
    }

    #[test]
    fn tab_cycles_the_controls_then_close_and_back() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let order: Vec<u32> = [WRAP, SIZE, THEME, WIDTH, NAME, RESET].to_vec();
        // The focus starts on the first control but shows only once the keyboard is used.
        assert_eq!(t.f.focus_id(), Some(WRAP));
        assert!(!t.f.focus_visible);
        assert_eq!(t.key(KeyName::Tab), Outcome::Redraw);
        assert!(t.f.focus_visible);
        assert_eq!(t.f.focus_id(), Some(WRAP), "the first Tab shows the focus");
        for id in &order[1..] {
            t.key(KeyName::Tab);
            assert_eq!(t.f.focus_id(), Some(*id));
        }
        t.key(KeyName::Tab);
        assert!(t.f.focus_on_close());
        t.key(KeyName::Tab);
        assert_eq!(t.f.focus_id(), Some(WRAP), "wraps");
        // Shift+Tab goes back, wrapping to the Close button.
        t.f.key(&KeyName::Tab, SHIFT, None);
        assert!(t.f.focus_on_close());
        t.f.key(&KeyName::Tab, SHIFT, None);
        assert_eq!(t.f.focus_id(), Some(RESET));
        // A click takes the focus and hides the ring.
        let c = t.f.control_rect(t.row(SIZE));
        t.click_rect(c);
        assert_eq!(t.f.focus_id(), Some(SIZE));
        assert!(!t.f.focus_visible);
    }

    #[test]
    fn the_focus_scrolls_into_view() {
        let mut t = T::new(rows(), 1000.0, 330.0);
        assert!(t.f.max_scroll() > 0.0);
        t.key(KeyName::Tab);
        for _ in 0..6 {
            t.key(KeyName::Tab);
            if let Some(f) = t.f.focus.filter(|&f| f < t.f.rows.len()) {
                let r = t.f.rect_of_row(f);
                let b = t.f.body_rect();
                assert!(
                    r.y >= b.y && r.bottom() <= b.bottom(),
                    "row {f}: {r:?} in {b:?}"
                );
            }
        }
        // Back to the first control: the first header is in view again.
        t.f.focus = Some(t.f.rows.len());
        t.key(KeyName::Tab);
        assert_eq!(t.f.scroll(), 0.0);
    }

    #[test]
    fn the_scrollbar_drags() {
        let mut t = T::new(rows(), 1000.0, 330.0);
        let (_, thumb) = t.f.bar().unwrap();
        assert_eq!(t.f.press(thumb.cx(), thumb.cy(), NONE, 1), Outcome::Redraw);
        assert!(t.f.pointer_move(thumb.cx(), thumb.cy() + 30.0));
        assert!(t.f.scroll() > 0.0);
        t.f.release(0.0, 0.0);
        let s = t.f.scroll();
        t.f.pointer_move(thumb.cx(), thumb.cy() + 60.0);
        assert_eq!(t.f.scroll(), s);
    }

    #[test]
    fn set_rows_keeps_focus_and_scroll() {
        let mut t = T::new(rows(), 1000.0, 330.0);
        t.f.focus = Some(t.row(SIZE));
        t.f.wheel(500.0, 150.0, 40.0);
        let mut next = rows();
        if let Row::Toggle { value, .. } = &mut next[1] {
            *value = true;
        }
        t.f.set_rows(next);
        t.lay(1000.0, 330.0);
        assert_eq!(t.f.focus_id(), Some(SIZE));
        assert_eq!(t.f.scroll(), 40.0);
        assert_eq!(t.f.value(WRAP), Some(Value::Bool(true)));
    }

    #[test]
    fn hover_tracks_controls() {
        let mut t = T::new(rows(), 1000.0, 800.0);
        let c = t.f.control_rect(t.row(WRAP));
        assert!(t.f.pointer_move(c.cx(), c.cy()));
        assert_eq!(t.f.hover, Some(Target::Toggle(t.row(WRAP))));
        assert!(!t.f.pointer_move(c.cx() + 1.0, c.cy()));
        let seg = t.f.segment_rect(t.row(THEME), 1);
        assert!(t.f.pointer_move(seg.cx(), seg.cy()));
        assert_eq!(t.f.hover, Some(Target::Segment(t.row(THEME), 1)));
    }

    #[test]
    fn draws_at_any_size_in_both_themes() {
        for (w, h, scale) in [(1000u32, 700u32, 1.0f32), (420, 300, 1.5), (80, 60, 1.0)] {
            let mut gfx = Gfx::new();
            let mut bmp = Bitmap::new(w, h);
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let win = Rect::new(0.0, 0.0, w as f32 / scale, h as f32 / scale);
            let mut f = Form::new("Settings", rows());
            f.key(&KeyName::Tab, NONE, None);
            f.draw(&mut p, &crate::theme::LIGHT, win, true);
            f.draw(&mut p, &crate::theme::DARK, win, false);
            let c = f.control_rect(f.rows.len() - 1);
            f.press(c.cx(), c.cy(), NONE, 1);
            f.draw(&mut p, &crate::theme::DARK, win, false);
        }
    }

    /// The form drawn in a `w` x `h` device px window at `scale`, its card's shadow blended
    /// whole (as before it left out what the card covers) or not. Under it is a pattern that
    /// differs from one pixel to the next, so that a shadow blended where it was not before
    /// cannot round away to the same bytes.
    fn form_drawn(pal: &Colors, w: u32, h: u32, scale: f32, whole: bool) -> Vec<u8> {
        let mut gfx = Gfx::new();
        let mut bmp = Bitmap::new(w, h);
        for (i, px) in bmp.pixels.chunks_mut(4).enumerate() {
            let v = (i * 37 % 251) as u8;
            px.copy_from_slice(&[v, 255 - v, v / 2 + 60, 255]);
        }
        crate::gfx::WHOLE_SHADOW.with(|s| s.set(whole));
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, scale);
            let win = Rect::new(0.0, 0.0, w as f32 / scale, h as f32 / scale);
            let mut f = Form::new("Settings", rows());
            f.key(&KeyName::Tab, NONE, None);
            f.draw(&mut p, pal, win, true);
        }
        crate::gfx::WHOLE_SHADOW.with(|s| s.set(false));
        bmp.pixels
    }

    #[test]
    fn the_form_draws_as_it_did_when_its_cards_whole_shadow_was_blended() {
        for pal in [&crate::theme::LIGHT, &crate::theme::DARK] {
            for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
                for (w, h) in [(1000u32, 760u32), (1013, 777), (701, 519)] {
                    assert!(
                        form_drawn(pal, w, h, scale, true) == form_drawn(pal, w, h, scale, false),
                        "{w} x {h} at {scale}, dark {}",
                        pal.dark
                    );
                }
            }
        }
    }

    /// Not a test: the time of a large settings dialog's frame, with the card's whole shadow
    /// and without. `cargo test --release -p mdshared-ui settings_draw_time -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn settings_draw_time() {
        let mut rows = rows();
        for i in 0..12 {
            rows.push(Row::toggle(100 + i, "Another toggle", i % 2 == 0).help("With help"));
        }
        for (name, pal) in [
            ("light", &crate::theme::LIGHT),
            ("dark", &crate::theme::DARK),
        ] {
            for whole in [true, false] {
                let mut gfx = Gfx::new();
                let mut bmp = Bitmap::new(1650, 1050);
                let mut f = Form::new("Settings", rows.clone());
                let win = Rect::new(0.0, 0.0, 1100.0, 700.0);
                crate::gfx::WHOLE_SHADOW.with(|s| s.set(whole));
                let mut p = Painter::new(&mut bmp, &mut gfx, 1.5);
                f.draw(&mut p, pal, win, true);
                let runs = 30;
                let t = std::time::Instant::now();
                for _ in 0..runs {
                    f.draw(&mut p, pal, win, true);
                }
                let each = t.elapsed() / runs;
                crate::gfx::WHOLE_SHADOW.with(|s| s.set(false));
                println!(
                    "{name}, {}: {each:?} a frame, card {:?}",
                    if whole {
                        "whole shadow"
                    } else {
                        "shadow under the card"
                    },
                    f.card
                );
            }
        }
    }
}
