//! The switch between the toolkit's own glyph rasteriser and the system's (roadmap TS6), and the
//! blending the system's masks need. On Windows the system's rasteriser is DirectWrite
//! ([`super::directwrite`]); elsewhere there is none, the switch is always off and nothing here
//! changes a pixel.
//!
//! Only the coverage of each glyph comes from the system. Shaping, line breaking, glyph
//! positions, line heights and everything a caller measures stay the toolkit's (parley's), so a
//! layout is the same with the switch on or off, to the glyph.
//!
//! Who decides: an engine starts with the process's default ([`directwrite_default`]), which is
//! on on Windows. The environment variable `MDSHARED_DIRECTWRITE` (`0` or `1`) changes where
//! that default starts, for comparing the two by eye without rebuilding. Code wins over it: once
//! an application (or a test) has called [`set_directwrite_default`], the default is what it
//! said, whatever the environment holds. An application that wants every engine the same calls it
//! at start, before it makes its painters. One engine is switched with
//! [`TextEngine::set_directwrite`](super::TextEngine::set_directwrite).
//!
//! The blend reproduces DirectWrite's own (what Direct2D does with a ClearType or greyscale
//! mask): the mask is first given the "enhanced contrast" of the system's rendering parameters,
//! less of it the lighter the text, then an alpha correction for the system's gamma that
//! depends on the ink colour, and the result mixes ink into the background linearly in the
//! pixels' own (sRGB) values. Both steps depend only on the ink and the coverage, never on the
//! background, so they fit the engine's per-channel tables: one table of 256 values per channel
//! of an ink colour, made the first time that colour is drawn.
//!
//! Deliberately not here: colour glyphs (emoji keep the toolkit's rasteriser), the rendering
//! parameters of a particular monitor (the primary monitor's are used), and anything about
//! layout.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

/// The environment variable that sets where the default starts: `0`, `off`, `false` or `no` for
/// the toolkit's rasteriser, `1`, `on`, `true` or `yes` for the system's (case ignored, spaces
/// trimmed). Anything else, or unset, starts with the system's. A call of
/// [`set_directwrite_default`] wins over it.
pub const DIRECTWRITE_ENV: &str = "MDSHARED_DIRECTWRITE";

/// What code has said about the default for new engines.
static DEFAULT: Switch = Switch::new();

/// A default that code may set: until it does, the environment's value counts, and without one
/// the default is on. The environment is passed in, so tests need not set the process's.
pub(super) struct Switch(AtomicU8);

impl Switch {
    const UNSET: u8 = 0;
    const OFF: u8 = 1;
    const ON: u8 = 2;

    pub const fn new() -> Switch {
        Switch(AtomicU8::new(Switch::UNSET))
    }

    /// Says what the default is from now on.
    pub fn set(&self, on: bool) {
        let value = if on { Switch::ON } else { Switch::OFF };
        self.0.store(value, Ordering::Relaxed);
    }

    /// The default: what [`set`](Self::set) said last, else what `env` says, else on. `env` is
    /// only asked while nothing has been set.
    pub fn get(&self, env: impl FnOnce() -> Option<bool>) -> bool {
        match self.0.load(Ordering::Relaxed) {
            Switch::OFF => false,
            Switch::ON => true,
            _ => env().unwrap_or(true),
        }
    }
}

/// Sets whether text engines made from now on rasterise glyphs with DirectWrite (`true`, the
/// default) or with the toolkit's own rasteriser (`false`). Engines that exist keep their mode;
/// switch them with [`TextEngine::set_directwrite`](super::TextEngine::set_directwrite). From
/// the first call on, the environment variable [`DIRECTWRITE_ENV`] no longer counts. Off Windows
/// the toolkit's rasteriser is the only one and this changes nothing.
pub fn set_directwrite_default(on: bool) {
    DEFAULT.set(on);
}

/// Whether a new text engine rasterises glyphs with DirectWrite: what the last call of
/// [`set_directwrite_default`] said; before any call, the environment variable
/// [`DIRECTWRITE_ENV`] when it is set to a value it understands, and otherwise on. Always
/// `false` off Windows.
pub fn directwrite_default() -> bool {
    cfg!(windows) && DEFAULT.get(env_switch)
}

/// The environment variable's value, read once per process.
fn env_switch() -> Option<bool> {
    static ENV: OnceLock<Option<bool>> = OnceLock::new();
    *ENV.get_or_init(|| parse_switch(std::env::var(DIRECTWRITE_ENV).ok().as_deref()))
}

/// What a value of [`DIRECTWRITE_ENV`] says: on, off, or nothing understood.
pub(super) fn parse_switch(value: Option<&str>) -> Option<bool> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// The blending numbers of the system's rendering parameters: the gamma, the enhanced contrast
/// of ClearType masks, the enhanced contrast of greyscale masks, and the ClearType level (1 the
/// full subpixel mask, 0 grey).
#[cfg_attr(not(windows), allow(dead_code))] // only the Windows rasteriser makes these
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Blend {
    pub gamma: f32,
    pub contrast: f32,
    pub grey_contrast: f32,
    pub level: f32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Blend {
    /// DirectWrite's defaults, for a system that does not say: gamma 1.8, enhanced contrast
    /// 0.5 for ClearType and 1.0 for greyscale, full ClearType.
    pub const DEFAULT: Blend = Blend {
        gamma: 1.8,
        contrast: 0.5,
        grey_contrast: 1.0,
        level: 1.0,
    };

    /// These numbers made safe: a gamma outside 1..=2.2 is clamped into it (DirectWrite's
    /// range), a contrast outside 0..=10 or a level outside 0..=1 is clamped, and NaN takes the
    /// default's value.
    pub fn sane(self) -> Blend {
        let pick = |v: f32, lo: f32, hi: f32, d: f32| if v.is_nan() { d } else { v.clamp(lo, hi) };
        let d = Blend::DEFAULT;
        Blend {
            gamma: pick(self.gamma, 1.0, 2.2, d.gamma),
            contrast: pick(self.contrast, 0.0, 10.0, d.contrast),
            grey_contrast: pick(self.grey_contrast, 0.0, 10.0, d.grey_contrast),
            level: pick(self.level, 0.0, 1.0, d.level),
        }
    }

    /// The alpha tables for ink `rgb`: for each of red, green and blue, the alpha of that
    /// channel's ink for each mask value. `grey` is for greyscale masks, whose three channels
    /// are one coverage: they take the greyscale contrast and one alpha correction for all
    /// three, from the ink's intensity.
    pub fn tables(self, rgb: [u8; 3], grey: bool) -> Box<[[u8; 256]; 3]> {
        let b = self.sane();
        let ink = rgb.map(|c| f32::from(c) / 255.0);
        let lightness = 0.30 * ink[0] + 0.59 * ink[1] + 0.11 * ink[2];
        // Light text gets less contrast, none from three quarters lightness up.
        let fade = (4.0 * (0.75 - lightness)).clamp(0.0, 1.0);
        let k = if grey { b.grey_contrast } else { b.contrast } * fade;
        let g = gamma_ratios(b.gamma);
        let intensity = 0.25 * ink[0] + 0.5 * ink[1] + 0.25 * ink[2];
        let mut out = Box::new([[0u8; 256]; 3]);
        for (channel, table) in out.iter_mut().enumerate() {
            let f = if grey { intensity } else { ink[channel] };
            for (i, v) in table.iter_mut().enumerate() {
                let a = i as f32 / 255.0;
                let a = a * (k + 1.0) / (a * k + 1.0);
                let a = a + a * (1.0 - a) * ((g[0] * f + g[1]) * a + (g[2] * f + g[3]));
                *v = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        out
    }
}

/// DirectWrite's alpha-correction coefficients for `gamma` (1 to 2.2 in steps of 0.1, the
/// nearest step taken), as Direct2D applies them, normalised for coverage and colour in 0..=1.
/// The figures are the ones Windows Terminal's renderer publishes for matching DirectWrite.
fn gamma_ratios(gamma: f32) -> [f32; 4] {
    const RATIOS: [[f32; 4]; 13] = [
        [0.0000, 0.0000, 0.0000, 0.0000],
        [0.0166, -0.0807, 0.2227, -0.0751],
        [0.0350, -0.1760, 0.4325, -0.1370],
        [0.0543, -0.2821, 0.6302, -0.1876],
        [0.0739, -0.3963, 0.8167, -0.2287],
        [0.0933, -0.5161, 0.9926, -0.2616],
        [0.1121, -0.6395, 1.1588, -0.2877],
        [0.1300, -0.7649, 1.3159, -0.3080],
        [0.1469, -0.8911, 1.4644, -0.3234],
        [0.1627, -1.0170, 1.6051, -0.3347],
        [0.1773, -1.1420, 1.7385, -0.3426],
        [0.1908, -1.2652, 1.8650, -0.3476],
        [0.2031, -1.3864, 1.9851, -0.3501],
    ];
    let gamma = if gamma.is_nan() {
        1.8
    } else {
        gamma.clamp(1.0, 2.2)
    };
    let r = RATIOS[(((gamma - 1.0) / 0.1).round() as usize).min(12)];
    // The table is for 8-bit coverage and colour; these turn it to 0..=1 for both.
    let norm13 = (65536.0 / (255.0 * 255.0)) as f32;
    let norm24 = (256.0 / 255.0) as f32;
    [norm13 * r[0], norm24 * r[1], norm13 * r[2], norm24 * r[3]]
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
