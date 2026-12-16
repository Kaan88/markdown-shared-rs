//! The icons of the chrome, for `Painter::icon`: our own drawings, the same on every system.
//!
//! Each icon is SVG path data on a 16 by 16 grid, drawn as strokes [`STROKE`] wide with round
//! ends and corners; nothing is filled. A dot is a circle small enough that its stroke closes
//! over the middle. Lines sit on half units, so at 16 px they land on whole pixels.
//!
//! One drawing lives here as well, because it is a glyph and nothing more: a tree row's
//! disclosure, the chevron that turns from [`RIGHT`] to [`DOWN`] as a folder opens
//! ([`draw_disclosure`], [`draw_disclosure_animated`]). The tree itself (`tree`) draws no rows;
//! the applications draw them and call this for the chevron.

use crate::anim::{Animator, AsId, Id, Motion, fluent};
use crate::gfx::{Painter, Rgb};

/// The side of the grid the icons are drawn on.
pub const GRID: f32 = 16.0;
/// The stroke width on that grid.
pub const STROKE: f32 = 1.25;

pub const DOC: &str =
    "M4 1.5h5L12.5 5v9a.5 .5 0 0 1-.5 .5H4a.5 .5 0 0 1-.5-.5V2a.5 .5 0 0 1 .5-.5zM9 1.5V5h3.5";
pub const FOLDER: &str =
    "M1.5 4a1 1 0 0 1 1-1h3.2l1.5 1.5h6.3a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1z";
pub const FOLDER_OPEN: &str = "M1.5 11.5V4a1 1 0 0 1 1-1h3.2l1.5 1.5h5.3a1 1 0 0 1 1 1V7M3.6 7h11.2l-1.9 5.4a.9 .9 0 0 1-.85 .6H2.4a.9 .9 0 0 1-.85-1.2z";
pub const OPEN: &str = "M8 14.5H4a.5 .5 0 0 1-.5-.5V2a.5 .5 0 0 1 .5-.5h5L12.5 5v2.5M9 1.5V5h3.5M10 14.5l4.5-4.5M11.3 10h3.2v3.2";
pub const RELOAD: &str = "M11.9 4.1A5.5 5.5 0 1 0 13.5 8M12.5 1.5v3h-3";
pub const RECENT: &str = "M4.1 4.1A5.5 5.5 0 1 1 2.5 8M3.5 1.5v3h3M8 5v3.3l2.2 1.3";
pub const OUTLINE: &str = "M5.5 4h8M5.5 8h8M5.5 12h8M2.275 4a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0zM2.275 8a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0zM2.275 12a.325 .325 0 1 0 .65 0a.325 .325 0 1 0-.65 0z";
pub const MINUS: &str = "M3 8h10";
pub const PLUS: &str = "M3 8h10M8 3v10";
pub const UP: &str = "M3.5 10.2L8 5.7l4.5 4.5";
pub const DOWN: &str = "M3.5 5.8L8 10.3l4.5-4.5";
pub const RIGHT: &str = "M5.8 3.5L10.3 8l-4.5 4.5";
pub const SEARCH: &str = "M2.5 7a4.5 4.5 0 1 0 9 0a4.5 4.5 0 1 0-9 0zM10.3 10.3L14 14";
pub const CLOSE: &str = "M3.5 3.5l9 9M12.5 3.5l-9 9";
pub const MORE: &str = "M3.075 8a.425 .425 0 1 0 .85 0a.425 .425 0 1 0-.85 0zM7.575 8a.425 .425 0 1 0 .85 0a.425 .425 0 1 0-.85 0zM12.075 8a.425 .425 0 1 0 .85 0a.425 .425 0 1 0-.85 0z";
pub const SUN: &str = "M5.25 8a2.75 2.75 0 1 0 5.5 0a2.75 2.75 0 1 0-5.5 0zM8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.15 1.15M11.45 11.45l1.15 1.15M3.4 12.6l1.15-1.15M11.45 4.55l1.15-1.15";
pub const MOON: &str = "M13.6 9.6A6 6 0 1 1 6.4 2.4a4.7 4.7 0 0 0 7.2 7.2z";
pub const SYSTEM: &str = "M2 2.5h12a.5 .5 0 0 1 .5 .5v7.5a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM5.5 14h5M8 11v3";
pub const WARN: &str = "M8 2.2l6.2 10.9a.6 .6 0 0 1-.5 .9H2.3a.6 .6 0 0 1-.5-.9zM8 6.4v3.4M7.825 11.7a.175 .175 0 1 0 .35 0a.175 .175 0 1 0-.35 0z";
pub const IMAGE: &str = "M2.5 2.5h11a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1zM1.8 11.6l3.4-3.4 2.9 2.9 2-2 4.1 4.1M9.5 5.7a1.1 1.1 0 1 0 2.2 0a1.1 1.1 0 1 0-2.2 0z";
pub const COPY: &str = "M6 5.5h7.5a.5 .5 0 0 1 .5 .5v8a.5 .5 0 0 1-.5 .5H6a.5 .5 0 0 1-.5-.5V6a.5 .5 0 0 1 .5-.5zM3.5 10.5H2.5a.5 .5 0 0 1-.5-.5V2a.5 .5 0 0 1 .5-.5H10a.5 .5 0 0 1 .5 .5v1.5";
pub const CUT: &str = "M2.5 12a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0zM9.7 12a1.9 1.9 0 1 0 3.8 0a1.9 1.9 0 1 0-3.8 0zM5.5 10.4L12 1.8M10.5 10.4L4 1.8";
pub const PASTE: &str = "M5.5 3H4a.5 .5 0 0 0-.5 .5V14a.5 .5 0 0 0 .5 .5h8a.5 .5 0 0 0 .5-.5V3.5A.5 .5 0 0 0 12 3h-1.5M6 1.5h4a.5 .5 0 0 1 .5 .5v2.5h-5V2a.5 .5 0 0 1 .5-.5zM6 8.2h4M6 11h4";
pub const LINK: &str = "M8.6 4.3l.9-.9a2.5 2.5 0 0 1 3.5 3.5l-1.9 1.9a2.5 2.5 0 0 1-3.5 0M7.4 11.7l-.9 .9a2.5 2.5 0 0 1-3.5-3.5l1.9-1.9a2.5 2.5 0 0 1 3.5 0";
pub const SELECT_ALL: &str = "M2 4.2V3a1 1 0 0 1 1-1h1.2M6.9 2h2.2M11.8 2H13a1 1 0 0 1 1 1v1.2M14 6.9v2.2M14 11.8V13a1 1 0 0 1-1 1h-1.2M9.1 14H6.9M4.2 14H3a1 1 0 0 1-1-1v-1.2M2 9.1V6.9M5.5 5.5h5v5h-5z";
pub const FULLSCREEN: &str = "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10";
pub const BACK_TO_WINDOW: &str = "M6 2.5V6H2.5M13.5 6H10V2.5M10 13.5V10h3.5M2.5 10H6v3.5";
pub const KEYBOARD: &str = "M2.5 4h11a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1zM4.2 6.8h1M7.5 6.8h1M10.8 6.8h1M5 9.6h6";
pub const INFO: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM8 7.3v3.9M7.825 4.9a.175 .175 0 1 0 .35 0a.175 .175 0 1 0-.35 0z";
pub const POWER: &str = "M8 1.5v6M4.6 3.7a5.5 5.5 0 1 0 6.8 0";
pub const ZOOM: &str = "M2.5 7a4.5 4.5 0 1 0 9 0a4.5 4.5 0 1 0-9 0zM10.3 10.3L14 14M5 7h4M7 5v4";
pub const DELETE: &str = "M2.5 4h11M6 4V2.5a.5 .5 0 0 1 .5-.5h3a.5 .5 0 0 1 .5 .5V4M4 4l.6 9.4a.6 .6 0 0 0 .6 .6h5.6a.6 .6 0 0 0 .6-.6L12 4M6.7 6.6v4.8M9.3 6.6v4.8";
pub const OPEN_WITH: &str = "M7 3H3.5a.5 .5 0 0 0-.5 .5v9a.5 .5 0 0 0 .5 .5h9a.5 .5 0 0 0 .5-.5V9M9.6 2.5h3.9v3.9M13.5 2.5l-6 6";
pub const WIN_MIN: &str = "M3 8.5h10";
pub const WIN_MAX: &str = "M4 3h8a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z";
pub const WIN_RESTORE: &str = "M3.5 5.5h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-6a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1zM5.5 3.5v-.5a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1h-.5";
pub const WIN_CLOSE: &str = "M3 3l10 10M13 3L3 13";
pub const DOWNLOAD: &str = "M8 2v8.5M4.5 7L8 10.5 11.5 7M2.5 13.5h11";

pub const CHECK: &str = "M3 8.5l3.2 3.2L13 5";
pub const NEW_FILE: &str =
    "M8 14.5H4a.5 .5 0 0 1-.5-.5V2a.5 .5 0 0 1 .5-.5h5L12.5 5v3M9 1.5V5h3.5M12 10.5v4M10 12.5h4";
pub const SAVE: &str = "M3 2.5h8.3l2.2 2.2V13a.5 .5 0 0 1-.5 .5H3a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM5 2.5V6h5V2.5M5 13.5v-4h6v4";
pub const SAVE_AS: &str = "M7.5 13.5H3a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5h8.3l2.2 2.2V7M5 2.5V6h5V2.5M10 14.5l.4-1.9 3.2-3.2 1.5 1.5-3.2 3.2z";
pub const CLOSE_ALL: &str = "M2 5.5l5 5M7 5.5l-5 5M9 5.5l5 5M14 5.5l-5 5";
/// A push pin, point down: a pinned tab.
pub const PIN: &str = "M5.5 2.5h5M6.5 2.5v3.5L4.5 9.5h7L9.5 6V2.5M8 9.5v4";
pub const CLOSE_OTHERS: &str = "M2.5 4l4 4M6.5 4l-4 4M9.5 3.5h4a.5 .5 0 0 1 .5 .5v8a.5 .5 0 0 1-.5 .5h-8a.5 .5 0 0 1-.5-.5v-1.5";
pub const REPLACE: &str = "M2.5 5.5h10M10 3l2.5 2.5L10 8M13.5 10.5h-10M6 8l-2.5 2.5L6 13";
pub const GO_TO_LINE: &str = "M2.5 3.5h11M2.5 12.5h11M2.5 8h7.5M7.5 5.5L10 8l-2.5 2.5";
pub const VIEW: &str = "M1.5 8C3.3 5 5.5 3.5 8 3.5S12.7 5 14.5 8c-1.8 3-4 4.5-6.5 4.5S3.3 11 1.5 8zM6 8a2 2 0 1 0 4 0a2 2 0 1 0-4 0z";
pub const MACRO: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM6.7 5.6l3.8 2.4-3.8 2.4z";
pub const RECORD: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM6.425 8a1.575 1.575 0 1 0 3.15 0a1.575 1.575 0 1 0-3.15 0z";
pub const STOP: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM6 6h4v4H6z";
pub const PLAY: &str = "M4.5 3l8.5 5-8.5 5z";
pub const PLAY_END: &str = "M3 3.5l7 4.5-7 4.5zM13 3.5v9";
/// A music note: two heads on stems joined by a beam.
pub const MUSIC: &str =
    "M6 12V3.5l7-1.5V10.5M6 12a2 2 0 1 1-4 0a2 2 0 1 1 4 0zM13 10.5a2 2 0 1 1-4 0a2 2 0 1 1 4 0z";
pub const UNDO: &str = "M3 6.5h6.5a3.5 3.5 0 0 1 0 7H6M5.5 4L3 6.5 5.5 9";
pub const REDO: &str = "M13 6.5H6.5a3.5 3.5 0 0 0 0 7H10M10.5 4L13 6.5 10.5 9";
pub const DUPLICATE_LINE: &str = "M2.5 4.5h9M2.5 8h5M11.5 8.5v5M9 11h5";
pub const DELETE_LINE: &str = "M2.5 4.5h11M2.5 8h5M9.5 9l4 4M13.5 9l-4 4";
pub const COMMENT: &str = "M7 3L4 13M12 3L9 13";
pub const UPPERCASE: &str = "M1.5 12.5l3-9 3 9M2.6 9.5h3.8M12 12.5v-9M9.8 5.7L12 3.5l2.2 2.2";
pub const LOWERCASE: &str = "M6.8 12.5V8.2c0-1.2-.8-2-2.2-2-1 0-1.8.4-2.4 1.1M6.8 9.6H4.6c-1.2 0-2 .6-2 1.5s.7 1.5 1.8 1.5c1 0 1.9-.5 2.4-1.400M12 3.5v9M9.8 10.300L12 12.5l2.2-2.2";
pub const TRIM: &str = "M2.5 4.5h6M2.5 8h3.5M2.5 11.5h6M14 8H9.5M11.5 6l-2 2 2 2";
pub const TABS: &str = "M2.5 8h8M8 5.5L10.5 8 8 10.5M13.5 4.5v7";
pub const BOOKMARK: &str = "M4.5 2.5h7a.5 .5 0 0 1 .5 .5v10.5l-4-3-4 3V3a.5 .5 0 0 1 .5-.5z";
pub const WRAP: &str = "M2.5 4h11M2.5 8H11a2 2 0 0 1 0 4H8.5M10 10.5L8.5 12l1.5 1.5M2.5 12h3";
pub const WHITESPACE: &str = "M11.5 2.5H7a3 3 0 0 0 0 6h1.5M8.5 2.5v11M11.5 2.5v11";
pub const MINIMAP: &str = "M2 2.5h12a.5 .5 0 0 1 .5 .5v10a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM10.5 2.5v11M12 5h1M12 7h1M12 9h1";
pub const SPLIT: &str = "M2 2.5h12a.5 .5 0 0 1 .5 .5v10a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM8 2.5v11";
pub const OTHER_PANE: &str = "M2 2.5h12a.5 .5 0 0 1 .5 .5v10a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM8 2.5v11M10 8h3M11.8 6.800L13 8l-1.2 1.2";
pub const SIDEBAR: &str = "M2 2.5h12a.5 .5 0 0 1 .5 .5v10a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM5.5 2.5v11";
pub const FOLD: &str = "M4 3.5l4 3 4-3M4 12.5l4-3 4 3";
pub const FOLD_ALL: &str = "M4.5 2.5l3.5 2.7 3.5-2.700M4.5 13.5l3.5-2.7 3.5 2.700M2.5 8h11";
pub const UNFOLD: &str = "M4 6.5l4-3 4 3M4 9.5l4 3 4-3";
pub const FUNCTIONS: &str = "M5.5 2.5c-1.2 0-1.8 .600-1.8 1.800v1.900c0 .900-.5 1.5-1.4 1.8 .900 .300 1.4 .900 1.4 1.800v1.900c0 1.2 .600 1.8 1.8 1.800M10.5 2.5c1.2 0 1.8 .600 1.8 1.800v1.900c0 .900 .5 1.5 1.4 1.8-.900 .300-1.4 .900-1.4 1.800v1.900c0 1.2-.600 1.8-1.8 1.8";
pub const ZOOM_OUT: &str = "M2.5 7a4.5 4.5 0 1 0 9 0a4.5 4.5 0 1 0-9 0zM10.3 10.3L14 14M5 7h4";
pub const ZOOM_RESET: &str =
    "M2.5 7a4.5 4.5 0 1 0 9 0a4.5 4.5 0 1 0-9 0zM10.3 10.3L14 14M5.3 6h3.400M5.3 8h3.4";
pub const PAGE_NARROW: &str = "M5.5 2.5h5v11h-5zM7.3 6h1.400M7.3 8.5h1.4";
pub const PAGE_WIDE: &str = "M3.5 2.5h9v11h-9zM5.5 6h5M5.5 8.5h5";
pub const PAGE_FULL: &str = "M1.5 2.5h13v11h-13zM4 6h8M4 8.5h8";
pub const GLOBE: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM2 8h12M8 2C6 3.6 5 5.6 5 8s1 4.4 3 6c2-1.6 3-3.6 3-6s-1-4.4-3-6z";
pub const TASK: &str = "M3 2.5h10a.5 .5 0 0 1 .5 .5v10a.5 .5 0 0 1-.5 .5H3a.5 .5 0 0 1-.5-.5V3a.5 .5 0 0 1 .5-.5zM5 8.200l2.2 2.200L11 6";
pub const ANIMATION: &str = "M2.5 3.5h11a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1zM6.7 5.900l3.6 2.1-3.6 2.100z";
pub const SLIDERS: &str = "M2.5 4.5h2M8 4.5h5.5M2.5 11.5h5.5M11.5 11.5h2M4.75 4.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0zM8.25 11.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z";
pub const FIND_TABS: &str =
    "M2 4h5M2 8h3M2 12h5M7.75 8.5a2.75 2.75 0 1 0 5.5 0a2.75 2.75 0 1 0-5.5 0zM12.5 10.5l2 2";
pub const CASE: &str = "M1.5 12l2.7-8 2.7 8M2.5 9.400h3.400M13.5 12V8.5c0-1-.700-1.7-1.9-1.7-.900 0-1.5 .300-2 .900M13.5 9.800h-1.900c-1 0-1.7 .5-1.7 1.200s.600 1.2 1.5 1.2 1.7-.400 2.1-1.1";
pub const WORD: &str =
    "M3.5 5.5v-2M12.5 5.5v-2M3.5 3.5h9M2.5 8.5h2M6 8.5h4M11.5 8.5h2M3.5 11v2M12.5 11v2M3.5 13h9";
pub const REGEX: &str = "M10.5 2.5v6M7.9 4l5.2 3M13.1 4L7.9 7M3.525 12a0.475 0.475 0 1 0 0.95 0a0.475 0.475 0 1 0-0.95 0z";
pub const EOL: &str = "M12.5 3v5a1.5 1.5 0 0 1-1.5 1.5H4M6.5 7L4 9.5 6.5 12";
pub const ENCODING: &str = "M4.5 3.5L2 8l2.5 4.5M11.5 3.5L14 8l-2.5 4.5M6.5 10.5l1.5-5 1.5 5M7 9h2";
pub const BACK: &str = "M13 8H3M7 4L3 8l4 4";
pub const FORWARD: &str = "M3 8h10M9 4l4 4-4 4";
pub const EDIT: &str = "M2.5 13.5l.700-3 7.5-7.5a1.3 1.3 0 0 1 1.8 0l.5 .5a1.3 1.3 0 0 1 0 1.800L5.5 12.800zM9.7 4l2.3 2.3";

pub const SORT: &str = "M4 3v10M2 11l2 2 2-2M8.5 4h3M8.5 8h4.5M8.5 12h6";
pub const SORT_DESC: &str = "M4 13V3M2 5l2-2 2 2M8.5 4h6M8.5 8h4.5M8.5 12h3";
pub const SORT_CASE: &str = "M4 3v10M2 11l2 2 2-2M8.5 12.5l2.7-8.5 2.7 8.5M9.5 9.5h3.4";
pub const REVERSE: &str = "M5 13V3M3 5l2-2 2 2M11 3v10M9 11l2 2 2-2";
pub const DEDUPE: &str = "M2.5 4h9M2.5 7.5h9M2.5 11.5h5M10.5 10l3 3M13.5 10l-3 3";
pub const JOIN: &str = "M2.5 4.5h5.5M2.5 11.5h5.5M12 4.5v2.5a1 1 0 0 1-1 1H7M9 6L7 8l2 2";

pub const BOLD: &str = "M4.5 3h4.2a2.4 2.4 0 0 1 0 4.8H4.5zM4.5 7.8h4.9a2.6 2.6 0 0 1 0 5.2H4.5z";
pub const ITALIC: &str = "M6.5 3h5M4.5 13h5M9.5 3L6.5 13";
pub const CODE: &str = "M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5";
pub const STRIKE: &str = "M2.5 8h11M11 5.2C10.6 3.9 9.5 3 8 3 6.3 3 5 4 5 5.4c0 1 .6 1.7 1.8 2.1M5 10.8C5.4 12.1 6.5 13 8 13c1.7 0 3-1 3-2.4 0-.4-.1-.8-.3-1.1";
pub const HEADING: &str = "M2.5 3.5v9M8.5 3.5v9M2.5 8h6M11.5 7.5l2-1.5v7";
pub const TABLE: &str = "M2 3h12a.5 .5 0 0 1 .5 .5v9a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5v-9A.5 .5 0 0 1 2 3zM1.5 6.5h13M6 3v10";
/// A paper plane, pointing up and right: Send.
pub const SEND: &str = "M14 2L7 9M14 2l-4.5 12L7 9 2 6.5z";
/// An envelope: a mail address, or a message. The frame is the one of `ANIMATION` (13 by 9 on
/// half units, corners of radius 1), and the flap is a single bend from near the top corners to
/// the middle, so it reads at 16 px without a second line to blur.
pub const MAIL: &str = "M2.5 3.5h11a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1zM2.2 5L8 9.2 13.8 5";
/// A four-pointed star with concave sides: the assistant, or something new.
pub const SPARK: &str = "M8 1.8l1.4 4.8 4.8 1.4-4.8 1.4L8 14.2l-1.4-4.8L1.8 8l4.8-1.4z";
/// Two upright bars: pause.
pub const PAUSE: &str = "M5.5 3.5v9M10.5 3.5v9";
/// A plain clock face with two hands: a time or a duration. `RECENT` is the clock with a return arrow, for History.
pub const CLOCK: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM8 4.6V8l2.3 1.4";
/// A square cut into three areas of different sizes: a treemap, the view of what takes the room.
pub const TREEMAP: &str = "M2.5 2.5h11v11h-11zM8.5 2.5v11M8.5 8.5h5M2.5 9.5h6";
/// A drive seen from the front: a flat body with a light at its right.
pub const DRIVE: &str = "M2.5 9.5h11v3.5h-11zM2.5 9.5l1.8-6h7.4l1.8 6M11 11.3h.6";
/// A key lying at a slant, the bow at the top right: a registry key, or a secret.
pub const KEY: &str =
    "M10.5 2.5a3 3 0 1 0 0 6a3 3 0 1 0 0-6zM8.3 7.7l-5.8 5.8M4.5 11.5l1.6 1.6M6.5 9.5l1.4 1.4";
/// An application window: a frame with a title bar. Drawn on half units, so its edges are whole pixels at 16 px.
pub const WINDOW: &str = "M2.5 3.5h11v9h-11zM2.5 6.5h11";
/// A circle with a hatched right half: partly done, partly put back.
pub const HALF: &str = "M2 8a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM8 2v12M8 5h5.2M8 8h6M8 11h5.2";
/// A diamond: a band or a level, such as the Likely band.
pub const DIAMOND: &str = "M8 2.2l5.8 5.8L8 13.8 2.2 8z";
/// A shield: protection, or what is kept safe.
pub const SHIELD: &str = "M8 1.8l5.2 1.9v4c0 3.2-2.2 5.5-5.2 6.6-3-1.1-5.2-3.4-5.2-6.6v-4z";
/// A closed padlock: locked, or protected.
pub const LOCK: &str = "M4 7h8a.5 .5 0 0 1 .5 .5v6a.5 .5 0 0 1-.5 .5H4a.5 .5 0 0 1-.5-.5v-6A.5 .5 0 0 1 4 7zM5.5 7V5a2.5 2.5 0 0 1 5 0v2";
/// A funnel: filter.
pub const FILTER: &str = "M2.5 3h11L9.5 8v5l-3-1.5V8z";
/// An open box with a lid: a package, or a stored set of things.
pub const BOX: &str = "M2 3h12v3H2zM3 6v7h10V6M6.500 8.500h3";
/// Six joined teeth around a circular bore, on the toolkit's 16 px stroke grid: settings.
pub const GEAR: &str = "M6.37 3.27L6.71 1.37L9.29 1.37L9.63 3.27L11.28 4.23L13.09 3.57L14.38 5.8L12.91 7.05L12.91 8.95L14.38 10.2L13.09 12.43L11.28 11.77L9.63 12.73L9.29 14.63L6.71 14.63L6.37 12.73L4.72 11.77L2.91 12.43L1.62 10.2L3.09 8.95L3.09 7.05L1.62 5.8L2.91 3.57L4.72 4.23zM10.25 8a2.25 2.25 0 1 0-4.5 0a2.25 2.25 0 1 0 4.5 0z";
/// A loudspeaker with two sound waves: play a recording, or the sound is on. The box and cone
/// sit on half units on the left; the waves are arcs about the cone's mouth, of radius 3.5 and
/// 6.5. Sözlük's speaker for a word's pronunciation, moved here.
pub const SPEAKER: &str =
    "M2.5 6h2.5L8.5 3v10L5 10H2.5zM10.5 5.5a3.5 3.5 0 0 1 0 5M12.5 3.5a6.5 6.5 0 0 1 0 9";
/// [`SPEAKER`] silenced: the same box and cone, path for path, with a cross where the waves
/// were, so the two swap in one place as a sound goes off and on. From mdmix.
pub const MUTED: &str = "M2.5 6h2.5L8.5 3v10L5 10H2.5zM10.5 6l3.5 4M14 6l-3.5 4";
/// A microphone on its stand: a capsule, the cradle round it and the foot. A recording input,
/// or the microphone is on. From mdmix.
pub const MIC: &str = "M6 3.5a2 2 0 0 1 4 0v4a2 2 0 0 1-4 0zM3.5 7.5a4.5 4.5 0 0 0 9 0M8 12v2.5";
/// Three upright faders, each with its knob at another height: a mixer, or levels. `SLIDERS`
/// is two lying sliders, for settings. From mdmix.
pub const MIXER: &str = "M4 2.5v11M8 2.5v11M12 2.5v11M2.5 5h3M6.5 10h3M10.5 6.5h3";
/// A chip: a square with two pins on each side. A device, its hardware, or a processor. From
/// mdmix.
pub const CHIP: &str = "M4.5 4.5h7v7h-7zM6.5 2v2.5M9.5 2v2.5M6.5 11.5V14M9.5 11.5V14M2 6.5h2.5M2 9.5h2.5M11.5 6.5H14M11.5 9.5H14";
/// A waveform: a line that swings up and down and settles. A sound, an effect on it, or a
/// signal. From mdmix.
pub const WAVE: &str = "M1.5 9c1.5 0 2-5 3.5-5s2 8 3.5 8 2-6 3.5-6 1.5 2 2.5 2";
/// A light bulb: a globe on a socket with a line under it. A light, a lighting setting, or a
/// tip. From mdmix.
pub const BULB: &str = "M5.5 10.5a4 4 0 1 1 5 0v1.5h-5zM6.5 14.5h3";
/// Three boxes in a row joined by short lines: stages one after the other, a chain of
/// effects or a pipeline. From mdmix.
pub const CHAIN: &str = "M1.5 6h3.5v4H1.5zM6.25 6h3.5v4h-3.5zM11 6h3.5v4H11zM5 8h1.25M9.75 8H11";
/// A five-pointed star: a favourite or bookmark toggle (e.g. `breadcrumb::PathBar`).
pub const STAR: &str = "M8 2l1.5 4.1 4.4.2-3.4 2.7 1.1 4.2L8 10.8l-3.6 2.4 1.1-4.2-3.4-2.7 4.4-.2z";
/// An arrow pointing up: go to the parent folder (the vertical twin of [`BACK`]).
pub const ARROW_UP: &str = "M8 13V3M4 7l4-4 4 4";
/// A house for the Home location.
pub const HOME: &str = "M2.5 7.5L8 2.5l5.5 5v6H10v-4H6v4H2.5z";
/// A folder with a plus sign in its lower right corner.
pub const NEW_FOLDER: &str = "M1.5 4a1 1 0 0 1 1-1h3.2l1.5 1.5h6.3a1 1 0 0 1 1 1V8M8 13H2.500a1 1 0 0 1-1-1V4M12 10.500v4M10 12.500h4";
/// A USB stick with its plug at the top.
pub const USB: &str = "M5.5 6h5v8h-5zM6.5 6V2.5h3V6";
/// Four tiles for the grid view, beside [`OUTLINE`] for a list and [`TREE_VIEW`] for a tree.
pub const GRID_VIEW: &str =
    "M2.5 2.5h4.5v4.5H2.5zM9 2.5h4.5v4.5H9zM2.5 9h4.5v4.5H2.5zM9 9h4.5v4.5H9z";
/// A parent and two indented rows for the tree view.
pub const TREE_VIEW: &str = "M2.5 3.5h6M5.5 8h8M5.5 12.5h8M3.5 3.5v9h2M3.5 8h2";
/// A terminal window with a prompt and cursor.
pub const TERMINAL: &str = "M2 3h12a.5 .5 0 0 1 .5 .5v9a.5 .5 0 0 1-.5 .5H2a.5 .5 0 0 1-.5-.5v-9A.5 .5 0 0 1 2 3zM4.500 6.500L6.500 8.500 4.500 10.500M8 10.500h3.500";

/// Every icon with its name, for the tests and the specimen sheet.
pub const ALL: &[(&str, &str)] = &[
    ("DOC", DOC),
    ("FOLDER", FOLDER),
    ("FOLDER_OPEN", FOLDER_OPEN),
    ("OPEN", OPEN),
    ("RELOAD", RELOAD),
    ("RECENT", RECENT),
    ("OUTLINE", OUTLINE),
    ("MINUS", MINUS),
    ("PLUS", PLUS),
    ("UP", UP),
    ("DOWN", DOWN),
    ("RIGHT", RIGHT),
    ("SEARCH", SEARCH),
    ("CLOSE", CLOSE),
    ("MORE", MORE),
    ("SUN", SUN),
    ("MOON", MOON),
    ("SYSTEM", SYSTEM),
    ("WARN", WARN),
    ("IMAGE", IMAGE),
    ("COPY", COPY),
    ("CUT", CUT),
    ("PASTE", PASTE),
    ("LINK", LINK),
    ("SELECT_ALL", SELECT_ALL),
    ("FULLSCREEN", FULLSCREEN),
    ("BACK_TO_WINDOW", BACK_TO_WINDOW),
    ("KEYBOARD", KEYBOARD),
    ("INFO", INFO),
    ("POWER", POWER),
    ("ZOOM", ZOOM),
    ("DELETE", DELETE),
    ("OPEN_WITH", OPEN_WITH),
    ("WIN_MIN", WIN_MIN),
    ("WIN_MAX", WIN_MAX),
    ("WIN_RESTORE", WIN_RESTORE),
    ("WIN_CLOSE", WIN_CLOSE),
    ("DOWNLOAD", DOWNLOAD),
    ("CHECK", CHECK),
    ("NEW_FILE", NEW_FILE),
    ("SAVE", SAVE),
    ("SAVE_AS", SAVE_AS),
    ("CLOSE_ALL", CLOSE_ALL),
    ("CLOSE_OTHERS", CLOSE_OTHERS),
    ("PIN", PIN),
    ("REPLACE", REPLACE),
    ("GO_TO_LINE", GO_TO_LINE),
    ("VIEW", VIEW),
    ("MACRO", MACRO),
    ("RECORD", RECORD),
    ("STOP", STOP),
    ("PLAY", PLAY),
    ("PLAY_END", PLAY_END),
    ("MUSIC", MUSIC),
    ("UNDO", UNDO),
    ("REDO", REDO),
    ("DUPLICATE_LINE", DUPLICATE_LINE),
    ("DELETE_LINE", DELETE_LINE),
    ("COMMENT", COMMENT),
    ("UPPERCASE", UPPERCASE),
    ("LOWERCASE", LOWERCASE),
    ("TRIM", TRIM),
    ("TABS", TABS),
    ("BOOKMARK", BOOKMARK),
    ("WRAP", WRAP),
    ("WHITESPACE", WHITESPACE),
    ("MINIMAP", MINIMAP),
    ("SPLIT", SPLIT),
    ("OTHER_PANE", OTHER_PANE),
    ("SIDEBAR", SIDEBAR),
    ("FOLD", FOLD),
    ("FOLD_ALL", FOLD_ALL),
    ("UNFOLD", UNFOLD),
    ("FUNCTIONS", FUNCTIONS),
    ("ZOOM_OUT", ZOOM_OUT),
    ("ZOOM_RESET", ZOOM_RESET),
    ("PAGE_NARROW", PAGE_NARROW),
    ("PAGE_WIDE", PAGE_WIDE),
    ("PAGE_FULL", PAGE_FULL),
    ("GLOBE", GLOBE),
    ("TASK", TASK),
    ("ANIMATION", ANIMATION),
    ("SLIDERS", SLIDERS),
    ("FIND_TABS", FIND_TABS),
    ("CASE", CASE),
    ("WORD", WORD),
    ("REGEX", REGEX),
    ("EOL", EOL),
    ("ENCODING", ENCODING),
    ("BACK", BACK),
    ("FORWARD", FORWARD),
    ("EDIT", EDIT),
    ("SORT", SORT),
    ("SORT_DESC", SORT_DESC),
    ("SORT_CASE", SORT_CASE),
    ("REVERSE", REVERSE),
    ("DEDUPE", DEDUPE),
    ("JOIN", JOIN),
    ("BOLD", BOLD),
    ("ITALIC", ITALIC),
    ("CODE", CODE),
    ("STRIKE", STRIKE),
    ("HEADING", HEADING),
    ("TABLE", TABLE),
    ("SEND", SEND),
    ("MAIL", MAIL),
    ("SPARK", SPARK),
    ("PAUSE", PAUSE),
    ("CLOCK", CLOCK),
    ("TREEMAP", TREEMAP),
    ("DRIVE", DRIVE),
    ("KEY", KEY),
    ("WINDOW", WINDOW),
    ("HALF", HALF),
    ("DIAMOND", DIAMOND),
    ("SHIELD", SHIELD),
    ("LOCK", LOCK),
    ("FILTER", FILTER),
    ("BOX", BOX),
    ("GEAR", GEAR),
    ("SPEAKER", SPEAKER),
    ("MUTED", MUTED),
    ("MIC", MIC),
    ("MIXER", MIXER),
    ("CHIP", CHIP),
    ("WAVE", WAVE),
    ("BULB", BULB),
    ("CHAIN", CHAIN),
    ("STAR", STAR),
    ("ARROW_UP", ARROW_UP),
    ("HOME", HOME),
    ("NEW_FOLDER", NEW_FOLDER),
    ("USB", USB),
    ("GRID_VIEW", GRID_VIEW),
    ("TREE_VIEW", TREE_VIEW),
    ("TERMINAL", TERMINAL),
];

// ---- the tree's disclosure ---------------------------------------------------------------------

/// How long the disclosure takes to turn, and how: [`fluent::MOVE`], 167 ms on the point to
/// point curve, the same both ways. The chevron stays on screen and moves from one place to
/// another, which is what `MOVE` is for; `ENTER` and `EXIT` are for things that appear and go
/// away, and `anim::document` has no motion for a part of a control. 167 ms is also the
/// expander's body (`ENTER` and `EXIT` are 167 ms), so a chevron beside a body that opens ends
/// its turn as the body ends.
pub const DISCLOSURE_MOTION: Motion = fluent::MOVE;

/// Draws a tree row's disclosure: the [`RIGHT`] chevron turned clockwise by `open` times 90
/// degrees, `size` logical px across, centred on `cx, cy`, in colour `c`. `open` is 0 for a
/// closed folder and 1 for an open one, and anything between is part of the way through a turn.
///
/// At rest it is what the applications draw today, pixel for pixel: at 0 (or less) it is
/// `p.icon(RIGHT, size, cx, cy, c)` and at 1 (or more) it is `p.icon(DOWN, size, cx, cy, c)`.
/// In between, the right chevron's path is turned and stroked
/// ([`Painter::icon_rotated`]), so it stays crisp. An `open` that is not a number is drawn
/// closed. The caller owns the row, its hits and whether it is expanded; this draws the chevron
/// and nothing else.
pub fn draw_disclosure(p: &mut Painter, cx: f32, cy: f32, size: f32, open: f32, c: Rgb) {
    if open.is_nan() || open <= 0.0 {
        p.icon(RIGHT, size, cx, cy, c);
    } else if open >= 1.0 {
        p.icon(DOWN, size, cx, cy, c);
    } else {
        p.icon_rotated(RIGHT, size, cx, cy, open * 90.0, c);
    }
}

/// How far the disclosure named `id` is through its turn now: 0 closed, 1 open, moving by
/// [`DISCLOSURE_MOTION`] when `expanded` changes. The value lives under a part of `id`
/// (`Id::new(id).with("disclosure")`), so the row's own id can carry its other values. A
/// disclosure first seen is at rest where it is (an open folder is drawn open, with no turn).
/// Under reduced motion, or with [`Policy::Never`](crate::anim::Policy::Never), it is 0 or 1 at
/// once, as the animator makes every value its target. A motion starts on the frame that asks
/// for the new state and moves from the next one, as every value of the animator does.
pub fn disclosure_turn(anim: &mut Animator, id: impl AsId, expanded: bool) -> f32 {
    disclosure_turn_with(anim, id, expanded, DISCLOSURE_MOTION)
}

/// [`disclosure_turn`] by `motion` instead of [`DISCLOSURE_MOTION`], for an application that
/// keeps its timings in one place. The same name as `disclosure_turn`: one disclosure is asked
/// with one motion.
pub fn disclosure_turn_with(
    anim: &mut Animator,
    id: impl AsId,
    expanded: bool,
    motion: Motion,
) -> f32 {
    let t = anim.toggle(Id::new(id).with("disclosure"), expanded, motion);
    if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else if expanded {
        1.0
    } else {
        0.0
    }
}

/// [`draw_disclosure`] at [`disclosure_turn`]: the chevron of the row named `id` turns as the
/// row opens or closes, and is the plain right or down chevron at rest. The animator asks for
/// frames until the turn ends; the caller runs its frame as it does for every `_animated` draw
/// (`begin_frame`, draw, `end_frame`).
#[allow(clippy::too_many_arguments)] // drawing call: a point, a size, the state and a colour
pub fn draw_disclosure_animated(
    p: &mut Painter,
    anim: &mut Animator,
    id: impl AsId,
    cx: f32,
    cy: f32,
    size: f32,
    expanded: bool,
    c: Rgb,
) {
    let open = disclosure_turn(anim, id, expanded);
    draw_disclosure(p, cx, cy, size, open, c);
}

/// [`draw_disclosure_animated`] turning by `motion` instead of [`DISCLOSURE_MOTION`]
/// ([`disclosure_turn_with`]). At rest it is the plain right or down chevron, as every motion
/// ends where it rests.
#[allow(clippy::too_many_arguments)] // drawing call: a point, a size, the state, a colour, a motion
pub fn draw_disclosure_animated_with(
    p: &mut Painter,
    anim: &mut Animator,
    id: impl AsId,
    cx: f32,
    cy: f32,
    size: f32,
    expanded: bool,
    c: Rgb,
    motion: Motion,
) {
    let open = disclosure_turn_with(anim, id, expanded, motion);
    draw_disclosure(p, cx, cy, size, open, c);
}

#[cfg(test)]
#[path = "glyph_tests.rs"]
mod tests;
