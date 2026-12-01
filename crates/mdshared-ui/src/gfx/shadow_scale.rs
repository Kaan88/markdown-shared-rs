//! One scale for every shadow the toolkit draws.
//!
//! [`set_shadow_scale`] sets a number from 0 to 1 that multiplies the darkness of every shadow:
//! a menu's and a dropdown's, a dialog card's, the palette's card, a toast's, a tip's, a
//! flyout's and a popup's (all of them come down to [`Painter::shadow_with`] or
//! [`Painter::soft_shadow`], which read it), and the shadow of a client-drawn window
//! ([`crate::shadow`], when its tiles are next rendered). 1, the default, is the toolkit's own
//! shadows pixel for pixel; 0 draws none; 0.5 is half as dark. How far a shadow reaches does not
//! change, so a popup's bounds do not depend on the scale.
//!
//! Why a process-wide setting, and not a field on the palette or a parameter: a [`Palette`]
//! (`crate::theme::Palette`) is built by literal by every application, so it cannot gain a field,
//! and the shadow drawing functions take no palette that carries settings (`Painter::shadow`
//! takes a `dark` flag). Threading a value through them would change signatures. The scale is a
//! user's taste for the whole window, like the theme, so one setting that the shadows read at
//! draw time reaches all of them, including those of widgets an application did not draw
//! itself. It is stored in an atomic, so any thread may set it and any thread's drawing sees it
//! on its next frame. It multiplies the strength a [`crate::menu::Look`] or an
//! [`crate::appearance::Appearance`] already sets; it does not replace it.
//!
//! Deliberately not here: the shadow Windows draws round an undecorated window (the system's, it
//! cannot be scaled from here), a different scale per widget, and a redraw: the application
//! redraws after changing the scale, as after changing the theme.

use super::Painter;

/// The scale as the bits of an `f32`; 1.0 until set.
#[cfg(not(test))]
static SCALE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

#[cfg(test)]
thread_local! {
    // Tests run on threads of their own and one test's scale must not reach another's pixels,
    // so a test build keeps the scale per thread.
    static SCALE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Holds a scale to 0..=1; a number that is not finite is 1 (the toolkit's own).
fn held(k: f32) -> f32 {
    if k.is_finite() {
        k.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Sets the scale of every shadow: 0 (none) to 1 (the toolkit's own, the default). A value
/// outside that range is held to it, and one that is not a number is taken as 1. The
/// application redraws afterwards; a window shadow drawn by the client takes it when it is next
/// rendered ([`crate::shadow::Shadow::restyle`]).
pub fn set_shadow_scale(k: f32) {
    let k = held(k);
    #[cfg(not(test))]
    SCALE.store(k.to_bits(), std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    SCALE.with(|s| s.set(k));
}

/// The scale [`set_shadow_scale`] set, 1 when it was not.
pub fn shadow_scale() -> f32 {
    #[cfg(not(test))]
    return f32::from_bits(SCALE.load(std::sync::atomic::Ordering::Relaxed));
    #[cfg(test)]
    SCALE.with(|s| s.get())
}

impl Painter<'_> {
    /// [`shadow_scale`], for the shadow functions beside it.
    pub(super) fn shadow_k() -> f32 {
        shadow_scale()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{Gfx, Rect};
    use mdshared_text::Bitmap;

    fn drawn(f: impl Fn(&mut Painter)) -> Vec<u8> {
        let mut bmp = Bitmap::new(160, 160);
        bmp.clear([200; 3]);
        let mut gfx = Gfx::new();
        {
            let mut p = Painter::new(&mut bmp, &mut gfx, 1.0);
            f(&mut p);
        }
        bmp.pixels.clone()
    }

    const BOX: Rect = Rect::new(50.0, 50.0, 60.0, 60.0);

    #[test]
    fn the_scale_is_one_until_it_is_set_and_is_held_to_zero_and_one() {
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(0.25);
        assert_eq!(shadow_scale(), 0.25);
        set_shadow_scale(7.0);
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(-3.0);
        assert_eq!(shadow_scale(), 0.0);
        set_shadow_scale(f32::NAN);
        assert_eq!(shadow_scale(), 1.0);
        set_shadow_scale(f32::NEG_INFINITY);
        assert_eq!(shadow_scale(), 1.0);
    }

    #[test]
    fn a_scale_of_one_draws_every_shadow_as_it_was_and_zero_draws_none() {
        let plain = drawn(|p| {
            p.shadow(BOX, 8.0, false);
            p.shadow_with(BOX, 8.0, true, 2.0);
            p.shadow_under_frame(BOX, 8.0, false, 1.0);
            p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
        });
        assert_ne!(plain, drawn(|_| {}), "the shadows show");
        set_shadow_scale(1.0);
        assert_eq!(
            plain,
            drawn(|p| {
                p.shadow(BOX, 8.0, false);
                p.shadow_with(BOX, 8.0, true, 2.0);
                p.shadow_under_frame(BOX, 8.0, false, 1.0);
                p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
            })
        );
        set_shadow_scale(0.0);
        assert_eq!(
            drawn(|p| {
                p.shadow(BOX, 8.0, false);
                p.shadow_with(BOX, 8.0, true, 2.0);
                p.shadow_under_frame(BOX, 8.0, false, 1.0);
                p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0);
            }),
            drawn(|_| {}),
            "no shadow at 0"
        );
    }

    #[test]
    fn a_shadow_at_the_scale_a_half_is_as_dark_as_the_shadow_at_strength_a_half() {
        set_shadow_scale(0.5);
        let scaled = drawn(|p| p.shadow(BOX, 8.0, false));
        set_shadow_scale(1.0);
        let by_k = drawn(|p| p.shadow_with(BOX, 8.0, false, 0.5));
        assert_eq!(scaled, by_k);
        let soft_by_k = drawn(|p| p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 0.5));
        set_shadow_scale(0.5);
        let soft = drawn(|p| p.soft_shadow(BOX, 8.0, &crate::gfx::Shade::POPUP, 1.0));
        assert_eq!(soft, soft_by_k);
    }

    #[test]
    fn a_lower_scale_never_draws_a_darker_pixel_and_never_reaches_further() {
        let at = |k: f32| {
            set_shadow_scale(k);
            drawn(|p| p.shadow(BOX, 8.0, true))
        };
        let (full, mid, low) = (at(1.0), at(0.5), at(0.2));
        let touched = |v: &[u8]| v.chunks(4).filter(|c| c[0] != 200).count();
        assert!(touched(&mid) <= touched(&full) && touched(&low) <= touched(&mid));
        assert!(
            full.iter().zip(&mid).all(|(a, b)| b >= a) && mid.iter().zip(&low).all(|(a, b)| b >= a),
            "a pixel is lighter or equal as the scale falls"
        );
        set_shadow_scale(1.0);
    }
}
