//! Bitmap, text shaping and rasterisation for applications that draw their own UI. No window system.

pub mod bitmap;
mod fixed;
mod fonts;
pub mod image;
pub mod text;

pub use bitmap::{Bitmap, decode_png_rgba};
pub use fixed::{FixedFonts, FixedFontsError, MAX_FONT_FILE, fixed_fonts};
pub use fonts::{
    EMOJI_FAMILIES, MAX_EMOJI_RUNS, add_fallbacks, emoji_presentation_runs, push_emoji_runs,
    push_emoji_runs_up_to, shared_fonts,
};
pub use text::{CacheStats, Subpixel, TextEngine};
