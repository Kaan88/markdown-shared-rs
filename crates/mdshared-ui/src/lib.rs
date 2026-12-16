//! Shared UI pieces for the Markdown viewer and editor, and the toolkit of the applications
//! after them: a software painter, palettes, menu, text field, file tree, key parsing and a
//! command table, OS glue, the generic drawing of the shell (title row and tabs, panes,
//! scrollbar, tooltips, toasts, dialog frames), info bars, sliders, knobs and faders, drop-down
//! lists and toggle switches ([`dropdown`], [`toggle`]), a colour picker ([`colour_picker`]),
//! everyday controls ([`controls`]: push, icon, menu and split buttons, framed text fields,
//! check boxes, radio groups, removable chips, badges, cards, dividers and avatars),
//! expanders, anchored flyouts, a menu bar inside the window ([`menu_strip`]), a breadcrumb
//! path bar ([`breadcrumb`]), a date picker
//! ([`datepicker`]), a label and value grid
//! ([`propgrid`]), a navigation rail that collapses to icons ([`rail`]), table
//! columns and splitters, scrolling lines ([`live_chart`]), link buttons, the cursors the widgets ask for, the models
//! of lists, grids and selections, a scroll area ([`scrollarea`]), the keyboard focus over the
//! widgets a frame declares
//! ([`focus`]), animation ([`anim`]), the look as a user setting ([`appearance`]), pictures kept
//! at their drawn size ([`picture`]) and pictures whose pixels change every frame
//! ([`live_picture`]), and with the
//! feature `a11y` an accessibility tree built from the same models (`a11y`). No window loop; the
//! application owns that, or hands it for one window to `host` (feature `host`), with opt-in
//! placement of native children (`child_window`).
//! `docs/CATALOGUE.md` lists every module with its
//! entry points.

#[cfg(feature = "a11y")]
pub mod a11y;
pub mod anim;
pub mod appearance;
pub mod blur;
pub mod breadcrumb;
pub mod cf_html;
pub mod check;
#[cfg(feature = "host")]
pub use host::child_window;
/// The picture type the tray, the taskbar overlay, `picture` and the controls take, so an
/// application need not depend on `mdshared-text` to name it.
pub use mdshared_text::image::Image;
pub mod chrome;
pub mod clicks;
pub mod colour_picker;
pub mod combo;
pub mod commands;
pub mod controls;
pub mod corners;
pub mod cover;
pub mod cursor;
pub mod datepicker;
pub mod desktop_entry;
pub mod dnd;
pub mod dropdown;
pub mod expander;
pub mod feed;
pub mod flyout;
pub mod focus;
pub mod frost;
pub mod gfx;
pub mod glyph;
pub mod grid;
pub mod handover;
#[cfg(feature = "host")]
pub mod host;
pub mod infobar;
pub mod keys;
pub mod knob;
pub mod layout;
pub mod link;
pub mod live_chart;
pub mod live_picture;
pub mod media_session;
pub mod menu;
pub mod menu_bar;
pub mod menu_strip;
pub mod meter;
pub mod notice;
pub mod notify;
pub mod open_documents;
pub mod outline;
pub mod overlay;
pub mod palette;
pub mod pane;
pub mod picture;
pub mod pins;
pub mod place;
pub mod plan;
pub mod platform;
pub mod popup;
pub mod press;
pub mod propgrid;
pub mod rail;
pub mod rename;
pub mod richtext;
pub mod rows;
pub mod scroll;
pub mod scrollarea;
pub mod search;
pub mod sections;
pub mod seek;
pub mod segments;
pub mod select;
pub mod seltext;
pub mod settings;
pub mod shadow;
pub mod slider;
pub mod snap;
pub mod spectrum;
pub mod splitter;
pub mod stale;
pub mod stepper;
pub mod submenu;
pub mod table;
pub mod taskbar;
#[cfg(feature = "term")]
pub mod termview;
pub mod textarea;
pub mod textfield;
pub mod theme;
pub mod thumbs;
pub mod timeline;
pub mod toggle;
pub mod tokenfield;
pub mod tokens;
pub mod tooltip;
pub mod tray;
pub mod tree;
pub mod treemap;
pub mod viewport;
pub mod waveform;
pub mod window;
pub mod window_state;

#[cfg(test)]
mod hc_check_tests;
#[cfg(test)]
mod hc_selection_tests;
#[cfg(all(test, not(target_os = "macos")))]
mod kfiles_pin_tests;
#[cfg(test)]
mod kfiles_tests;
#[cfg(test)]
mod kmail_pin_tests;
#[cfg(test)]
mod specimen;
#[cfg(all(test, target_os = "linux"))]
mod testbus;
