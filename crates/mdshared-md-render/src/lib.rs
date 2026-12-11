//! Headless document renderer: layout and CPU raster for both shells. The painter is independent of
//! any window system, so it runs in tests and in `mdv-bench` without a display.

mod anim;
mod engine;
mod export;
mod image;
mod layout;
mod theme;

use mdshared_highlight as highlight;
use mdshared_text::{bitmap, text};

pub use bitmap::Bitmap;
pub use engine::{allow_engine_env, set_engine_memory_limit, set_engine_path};
pub use export::{ExportOptions, LocalImages, export_html, export_html_with_images};
pub use image::{DecodedImage, decode_image};
pub use layout::{
    AnimationTick, BlockBox, Code, DocumentRenderer, Frame, Gap, Hit, ImageHit, ImageStats, Jump,
    Options, PageLayout, Rect, RemoteState, Rendered, Slice, Source, SourceKind, layout, render,
    render_slice,
};
pub use mdshared_text::shared_fonts;
pub use text::{CacheStats, Subpixel, TextEngine};
pub use theme::{Color, DARK, LIGHT, Theme};
