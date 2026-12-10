//! Holding a frame's composition change until the layer's content has caught up: the calls of
//! [`Cx`] that keep the window's own frame and content that draws on its own time (a web
//! view, which paints in another process) in the same composed picture while a slot changes
//! size.
//!
//! **Why.** A web view given a new size (`put_Bounds`) paints at that size one or more
//! composed pictures later, whenever its own process gets there, and nothing the host commits
//! can make it sooner. Measured with the example `layers webresize` (a page painted magenta in
//! a slot that follows the window's edges, the window resized in steps of 9 x 5 px): whether
//! the size is given in the draw, before the host's commit, or in
//! [`App::presented`](crate::host::App::presented), after it, the page lags its growing slot by
//! a step in about a quarter of the pictures taken at steps 16 ms apart, and the slot's ground
//! shows in the gap; while the slot shrinks the slot's clip hides the lag. So the host holds
//! the frame instead: the application gives the content its larger size in the draw and holds
//! the frame ([`hold_layers`](Cx::hold_layers)); the host presents the window's own pixels as
//! always but keeps the frame's composition change (the slot's new clip, the front surface)
//! uncommitted; when the content says it has painted at that size the application releases it
//! ([`release_layers`](Cx::release_layers)), and the page and the frame reach the screen in the
//! same composed picture. While a frame is held the host draws no other: the damage waits, and
//! the frame after the release is laid out at the window's size of its own time, so a fast
//! resize shows as many steps as the content can paint, each in step. A held frame carries the
//! front surface whole when it drew the whole window, as a frame at a new size always does, so
//! the window's own pixels of the held frame, which reach the screen at once, stay covered by
//! the last committed front surface while the change waits (true from the second held frame of
//! a live resize or a drag on; the first frame after one with the front cut to the slots shows
//! its own pixels at once).
//!
//! Deliberately not here: knowing when the content has painted (the application hears it from
//! its content: for a web page, a message the page posts from `requestAnimationFrame` after its
//! `resize` event; see `docs/features/j1-layers-core.md`); holding the window's own pixels (the
//! present is not touched); a hold on a system without layers.

use std::time::Instant;

use super::LayerError;
use crate::host::Cx;

impl<M: 'static> Cx<'_, M> {
    /// During [`App::draw`](crate::host::App::draw): keeps this frame's composition change
    /// (every layer's move, clip and show, and the front surface) set but uncommitted until
    /// [`release_layers`](Self::release_layers), [`commit_layers`](Self::commit_layers) or
    /// `until`, whichever is first, and draws no other frame meanwhile (what is asked to be
    /// drawn waits, and goes into the first frame after the release). The window's own pixels
    /// of the held frame are presented as always, and
    /// [`App::presented`](crate::host::App::presented) comes as always, before the commit
    /// ([`layers_held`](Self::layers_held) says so there). Use it when a slot grows and its
    /// content paints its new size on its own time (a web view): give the content its new
    /// size in the same draw, and release when the content says it has painted at that size;
    /// the host commits by itself at `until` when no word comes. Called twice for one frame
    /// (a frame drawn in pieces), the earlier instant counts. A frame that changes nothing a
    /// layer shows has nothing to hold. `until` is held to at most [`MAX_HOLD`](super::MAX_HOLD) (500 ms) from
    /// the draw's instant ([`now`](Self::now)): the content is another process, and the
    /// window's own frame waits with it. The host keeps the limit with a system timer, so it
    /// holds inside the system's own loops too (a person dragging the window's border and
    /// holding the pointer still).
    ///
    /// [`commit_layers`](Self::commit_layers) and [`remove_layer`](Self::remove_layer) commit
    /// what is held: call neither while waiting for the content unless that is meant.
    ///
    /// The window's own pixels are not held: a frame held while the front surface carries only
    /// the slots shows them at once beside the slot's old place. The host therefore gives
    /// every held frame that draws the whole window the whole front surface, which covers the
    /// window's own pixels from the next held frame on; a frame at a new size draws the whole
    /// window already, and a dragged splitter can ask for it
    /// ([`request_redraw_all`](Self::request_redraw_all)).
    ///
    /// [`LayerError::NotDrawing`] outside a draw; [`LayerError::Disabled`] without
    /// [`Config::layers`](crate::host::Config::layers); [`LayerError::Unsupported`] off
    /// Windows. Nothing is held then.
    pub fn hold_layers(&mut self, until: Instant) -> Result<(), LayerError> {
        #[cfg(windows)]
        {
            if self.drawing.is_none() {
                return Err(LayerError::NotDrawing);
            }
            let until = super::hold_limit(until, self.now);
            self.st
                .layers
                .as_mut()
                .ok_or(LayerError::Disabled)?
                .hold(until);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = until;
            Err(LayerError::Unsupported)
        }
    }

    /// Commits a frame held by [`hold_layers`](Self::hold_layers) now: true when one was held.
    /// Call it when the content has painted at the size the held frame gave it. When the
    /// commit fails the host lets go of every system object, as after any failure, the whole
    /// window is drawn again and the application gets
    /// [`Event::LayersRebuilt`](crate::host::Event::LayersRebuilt) at the end of the turn; the
    /// answer is then the error.
    pub fn release_layers(&mut self) -> Result<bool, LayerError> {
        #[cfg(windows)]
        {
            let window = self.layer_window().ok();
            let layers = self.st.layers.as_mut().ok_or(LayerError::Disabled)?;
            let released = layers.release(window);
            if released.is_err() {
                self.st.layers_reset = true;
                self.st.damage.all();
                self.st.touched = true;
            }
            released
        }
        #[cfg(not(windows))]
        Err(LayerError::Unsupported)
    }

    /// Whether a frame's composition change is held now ([`hold_layers`](Self::hold_layers)).
    pub fn layers_held(&self) -> bool {
        #[cfg(windows)]
        {
            self.st
                .layers
                .as_ref()
                .is_some_and(|l| l.held_until().is_some())
        }
        #[cfg(not(windows))]
        false
    }
}
