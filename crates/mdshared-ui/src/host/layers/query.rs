//! Which layer's content is open under a point, as the last frame's pixels say
//! ([`Cx::layer_open_at`]): the pixel-exact form of [`Cx::layer_at`], for an application that
//! routes the pointer to a layer's content without keeping its own list of what it drew over
//! the slot.
//!
//! Deliberately not here: the slot-only answer ([`Cx::layer_at`], `layers/cx.rs`), and any
//! routing (the application forwards what it chooses to its content).

use super::LayerId;
use crate::host::Cx;

impl<M: 'static> Cx<'_, M> {
    /// The layer whose content is under `(x, y)` (logical px of the window) with nothing of the
    /// toolkit's drawn over it in the frames presented so far (the slot's open ground, where
    /// the front surface is clear), and the point measured from the slot's top-left corner in
    /// logical px: the place where a pointer event is the content's, to forward (a web view's
    /// `SendMouseInput`). The frame's alpha decides, to the device pixel, as the host's own
    /// press routing does: anything drawn there, a menu's shadow, a dialog's scrim or a
    /// tooltip's antialiased edge included, answers `None`. Also `None` outside every shown
    /// slot, over a slot that moved and has not been drawn at its new place yet, for a point
    /// not made of numbers, in a window without layers, and on a system without layers. Of
    /// slots that overlap, the one made later answers. On Linux the frame's alpha is noted
    /// where each frame's present laid the content under it, the same record of one bit a
    /// pixel as the Windows and macOS routes keep for the blocks they key for the front (on
    /// macOS the same pixels decide where AppKit sends a press: the slot's hit test reads the
    /// front's alpha). The answer is for the last frame drawn: during a held frame
    /// ([`hold_layers`](Self::hold_layers), Windows) that is the held one, not yet on screen.
    ///
    /// [`layer_at`](Self::layer_at) answers by the slot alone, leaving what lies over it to the
    /// application's own hit tests.
    pub fn layer_open_at(&self, x: f32, y: f32) -> Option<(LayerId, f32, f32)> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            if !x.is_finite() || !y.is_finite() {
                return None;
            }
            let s = self.st.scale;
            let (dx, dy) = ((x * s).floor() as i64, (y * s).floor() as i64);
            let (id, slot) = self.st.layers.as_ref()?.open_layer_at(dx, dy)?;
            Some((id, x - slot.0 as f32 / s, y - slot.1 as f32 / s))
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (x, y);
            None
        }
    }
}
