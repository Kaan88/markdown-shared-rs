//! The taskbar button's overlay: a small picture over the corner of an application's taskbar
//! button, such as a count of unread items. On Windows this is `ITaskbarList3::SetOverlayIcon`;
//! elsewhere [`Overlay::new`] answers `Unsupported`, and [`count_badge`] still draws the picture.
//!
//! Windows does not keep an overlay when Explorer restarts: the application sets it again when
//! its window gets the registered `TaskbarButtonCreated` message, or at its next change.
//!
//! Deliberately not here: the taskbar's progress bar, thumbnail buttons and jump lists.
//!
//! ```no_run
//! # #[cfg(windows)] fn f(hwnd: windows_sys::Win32::Foundation::HWND) -> std::io::Result<()> {
//! use mdshared_ui::{taskbar, theme::LIGHT};
//! let mut overlay = taskbar::Overlay::new()?;
//! let badge = taskbar::count_badge(3, &LIGHT, 32);
//! overlay.set(hwnd, badge.as_ref(), "3 unread")?;
//! overlay.set(hwnd, None, "")?; // takes it away
//! # Ok(()) }
//! ```

use std::io;

use mdshared_text::image::Image;

use crate::controls::display::{Badge, BadgeSize, draw_badge_sized};
use crate::gfx::{Gfx, Painter, Rect};
use crate::theme::Palette;

#[cfg(windows)]
mod win;

/// A round badge holding `count` (`9+` above 9, since a small icon has room for one digit), `px` pixels square, in the palette's accent
/// with its on-accent ink, on a transparent ground: the picture [`Overlay::set`] takes. `None`
/// for a count of zero (no badge) or a `px` below 8 or above 256.
pub fn count_badge(count: u32, pal: &Palette, px: u32) -> Option<Image> {
    if count == 0 || !(8..=256).contains(&px) {
        return None;
    }
    // The badge is drawn twice, on black and on white: where the two differ the ground showed
    // through, which gives each pixel's alpha, and the black copy then gives its colour.
    let text = if count > 9 {
        "9+".to_owned()
    } else {
        count.to_string()
    };
    let text = text.as_str();
    let size = BadgeSize::Small;
    let scale = px as f32 / size.height();
    let r = Rect::new(0.0, 0.0, size.height(), size.height());
    let mut gfx = Gfx::new();
    let mut drawn = |ground: [u8; 3]| {
        let mut bmp = mdshared_text::Bitmap::new(px, px);
        bmp.clear(ground);
        draw_badge_sized(
            &mut Painter::new(&mut bmp, &mut gfx, scale),
            pal,
            r,
            Badge::Label(text),
            true,
            size,
        );
        bmp.pixels
    };
    let black = drawn([0, 0, 0]);
    let white = drawn([255, 255, 255]);
    let mut rgba = Vec::with_capacity(black.len());
    for (b, w) in black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(white.as_chunks::<4>().0)
    {
        let through = (0..3)
            .map(|i| u32::from(w[i].saturating_sub(b[i])))
            .max()
            .unwrap_or(0);
        let a = 255 - through.min(255);
        let straight = |c: u8| {
            (u32::from(c) * 255 + a / 2)
                .checked_div(a)
                .map_or(0, |v| v.min(255) as u8)
        };
        // Bitmap is BGRA; Image is RGBA.
        rgba.extend_from_slice(&[straight(b[2]), straight(b[1]), straight(b[0]), a as u8]);
    }
    Image::new(px, px, rgba)
}

/// The taskbar's list of buttons, for setting a window's overlay. Made and used on one thread
/// (the window's, normally), and not sent to another.
pub struct Overlay {
    #[cfg(windows)]
    inner: win::TaskbarList,
    _not_send: std::marker::PhantomData<*const ()>,
}

impl Overlay {
    /// Connects to the taskbar (COM, initialized on this thread if it is not yet). Answers
    /// `Unsupported` off Windows, and an error when the shell refuses, such as when there is no
    /// taskbar.
    pub fn new() -> io::Result<Overlay> {
        #[cfg(windows)]
        {
            Ok(Overlay {
                inner: win::TaskbarList::new()?,
                _not_send: std::marker::PhantomData,
            })
        }
        #[cfg(not(windows))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a taskbar overlay is Windows only",
            ))
        }
    }

    /// Puts `icon` over the corner of `hwnd`'s taskbar button, with `label` for screen readers,
    /// or takes the overlay away when `icon` is `None`. The picture is scaled to a small icon.
    /// Windows shows nothing until it has made the window's button (its `TaskbarButtonCreated`
    /// message), yet answers success, so set the overlay again on that message or at the next
    /// change. An error only when the shell refuses outright. With small taskbar buttons
    /// (Windows 10) the shell takes the call and shows nothing.
    #[cfg(windows)]
    pub fn set(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        icon: Option<&Image>,
        label: &str,
    ) -> io::Result<()> {
        self.inner.set_overlay(hwnd, icon, label)
    }

    /// [`Overlay::set`] with [`count_badge`] at the size of a small icon, and no overlay for
    /// zero. `label` is what a screen reader says, such as "3 unread".
    #[cfg(windows)]
    pub fn set_count(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        count: u32,
        pal: &Palette,
        label: &str,
    ) -> io::Result<()> {
        let badge = count_badge(count, pal, win::small_icon_px());
        self.set(hwnd, badge.as_ref(), label)
    }
}

#[cfg(test)]
#[path = "taskbar_tests.rs"]
mod tests;
