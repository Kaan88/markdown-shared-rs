//! What an application may ask of the host about its composition layers: the layer calls of
//! [`Cx`]. On a system without layers every one answers [`LayerError::Unsupported`]; in a
//! window made without [`Config::layers`](crate::host::Config::layers),
//! [`LayerError::Disabled`].

use super::{LayerError, LayerFrame, LayerId, LayerTarget};
use crate::gfx::{Painter, Rect, Rgb};
use crate::host::Cx;

/// What a layer call answers when the window has no layers.
#[cfg(any(windows, target_os = "macos"))]
const NONE: LayerError = LayerError::Disabled;
#[cfg(not(any(windows, target_os = "macos")))]
const NONE: LayerError = LayerError::Unsupported;

impl<M: 'static> Cx<'_, M> {
    /// The window's size in device px and its handle, for the layers' devices: the `HWND` on
    /// Windows, winit's `NSView*` on macOS.
    #[cfg(any(windows, target_os = "macos"))]
    fn layer_window(&self) -> Result<(isize, (u32, u32)), LayerError> {
        let hwnd = crate::host::run::layer_handle(self.window)
            .ok_or_else(|| LayerError::Failed(String::from("no window handle")))?;
        let size = self.window.inner_size();
        Ok((hwnd, (size.width, size.height)))
    }

    /// Makes a layer: a place in the window where the system's compositor shows content of the
    /// application's, above the frame and under the toolkit's own menus and dialogs
    /// ([`layers`](crate::host::layers)). It is above the layers made before it and shows
    /// nothing until it has content ([`layer_target`](Self::layer_target)) and a slot
    /// ([`place_layer`](Self::place_layer)). The first layer of a window makes the graphics
    /// devices (and loads the two system libraries, when no window of the process made its
    /// devices before), which takes some milliseconds; call it from
    /// [`App::start`](crate::host::App::start) or an event, not from a draw.
    ///
    /// [`LayerError::Disabled`] without [`Config::layers`](crate::host::Config::layers),
    /// [`LayerError::Unsupported`] off Windows and macOS, [`LayerError::TooManyLayers`] past
    /// [`MAX_LAYERS`](super::MAX_LAYERS), [`LayerError::Failed`] when the system has no device.
    pub fn create_layer(&mut self) -> Result<LayerId, LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let (hwnd, size) = self.layer_window()?;
            let id = self.st.layers.as_mut().ok_or(NONE)?.create(hwnd, size)?;
            // macOS: from the first layer on, presses on the content are heard and moves over
            // the toolkit's pixels kept from it.
            #[cfg(target_os = "macos")]
            if self.st.layer_input.is_none() {
                let proxy = self.proxy.0.clone();
                self.st.layer_input = crate::platform::layers::SlotInput::new(hwnd, move |press| {
                    let _ = proxy.send_event(crate::host::Wake::LayerPress(press));
                });
            }
            Ok(id)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        Err(NONE)
    }

    /// Takes a layer out of the window, at once: its content is no longer shown and its target
    /// is dead, so let go of what was attached to it first (for a web view,
    /// `SetRootVisualTarget(None)`). False for an id that names no layer. The slot's area is
    /// the application's to draw again.
    ///
    /// When a system call of the removal fails the layer is forgotten all the same and the
    /// answer is true, but what the screen shows is no longer known: the host lets go of every
    /// system object as after any failure, the whole window is drawn again, and the
    /// application gets [`Event::LayersRebuilt`](crate::host::Event::LayersRebuilt) at the end
    /// of the turn.
    pub fn remove_layer(&mut self, layer: LayerId) -> bool {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let window = self.layer_window().ok();
            let Some(reset) = self
                .st
                .layers
                .as_mut()
                .and_then(|l| l.remove(layer, window))
            else {
                return false;
            };
            if reset {
                // A call of the removal failed and the system's side was let go of: the
                // application is told at the end of the turn, as after a lost device.
                self.st.layers_reset = true;
                self.st.damage.all();
                self.st.touched = true;
            }
            true
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = layer;
            false
        }
    }

    /// During [`App::draw`](crate::host::App::draw): the layer's slot for this frame, `slot`
    /// in logical px, over the flat colour `ground`. The call fills the slot with `ground`
    /// (inside the painter's clip) and from then on everything drawn over the slot in this
    /// draw is shown above the layer's content: so call it where the slot's background would be
    /// drawn, before any menu, tooltip, shadow or scrim that may lie across it, and in every
    /// draw that paints the slot's area. A draw that paints there without calling it covers
    /// the content with what it painted.
    ///
    /// `ground` is what shows while the content has nothing to show (see the
    /// [module](crate::host::layers)): give the content's own background colour, and give the
    /// new one whenever it changes. Draw what lies over the slot with `p` itself: it is this
    /// painter that keeps the alpha of what it draws there. A change of
    /// slot or ground in a frame that does not draw the whole slot has the host ask for the
    /// slot's redraw itself. The layer's content is cut to the slot and its top-left corner is
    /// the slot's; sizing the content (a web view's bounds, a swap chain's buffers) is the
    /// application's. After the frame's present the host moves the layer and commits.
    ///
    /// A slot with no area, or one that is not made of numbers, hides the layer and draws
    /// nothing. A layer left out of a draw keeps its last slot.
    /// [`LayerError::NotDrawing`] outside a draw, where nothing is drawn or placed.
    /// [`LayerError::Backdrop`] while a backdrop key is in force
    /// ([`Cx::frosted`](crate::host::Cx::frosted)): layers and a window backdrop do not go
    /// together, so nothing is drawn and the layer is hidden until a frame without the key
    /// places it again.
    pub fn place_layer(
        &mut self,
        p: &mut Painter,
        layer: LayerId,
        slot: Rect,
        ground: Rgb,
    ) -> Result<(), LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let Some((frame, keyed)) = self.drawing else {
                return Err(LayerError::NotDrawing);
            };
            let layers = self.st.layers.as_mut().ok_or(NONE)?;
            if !layers.known(layer) {
                // Before anything is drawn: an unknown layer leaves the frame alone.
                return Err(LayerError::UnknownLayer);
            }
            if keyed {
                // A backdrop key is in force: the slot is not painted, and the layer is
                // hidden so its last slot does not stay composed under the frame.
                layers.hide(layer)?;
                return Err(LayerError::Backdrop);
            }
            match super::paint_slot(p, frame, slot, ground) {
                Some(d) => layers.place(layer, d, ground)?,
                None => layers.hide(layer)?,
            }
            Ok(())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = (p, layer, slot, ground);
            Err(NONE)
        }
    }

    /// Hides a layer until it is placed again. It goes with the next frame: outside a draw the
    /// host asks for the redraw of the slot it leaves, which the application paints as it
    /// likes. [`LayerError::UnknownLayer`] for an id that names no layer.
    pub fn hide_layer(&mut self, layer: LayerId) -> Result<(), LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let layers = self.st.layers.as_mut().ok_or(NONE)?;
            let was = layers.wanted(layer);
            layers.hide(layer)?;
            if let (Some(was), None) = (was, self.drawing) {
                self.st.damage.add(super::logical(was.rect, self.st.scale));
                self.st.touched = true;
            }
            Ok(())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = layer;
            Err(NONE)
        }
    }

    /// What the application attaches the layer's content to ([`LayerTarget`]): borrowed raw
    /// pointers, good until the layer is removed or
    /// [`Event::LayersRebuilt`](crate::host::Event::LayersRebuilt). After attaching or
    /// changing content say [`commit_layers`](Self::commit_layers).
    pub fn layer_target(&self, layer: LayerId) -> Result<LayerTarget, LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.st.layers.as_ref().ok_or(NONE)?.target(layer)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = layer;
            Err(NONE)
        }
    }

    /// Commits what the application set on its layers' targets (content attached, replaced or
    /// taken away) to the system's compositor: such a change shows only after a commit, and
    /// the host's own commits come only with frames that change something a layer shows. Not
    /// needed for what the content does by itself (a swap chain's presents, a web view's
    /// painting).
    pub fn commit_layers(&mut self) -> Result<(), LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.st.layers.as_ref().ok_or(NONE)?.commit()
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        Err(NONE)
    }

    /// Drops the layers' devices, visuals and front surface and makes them again, as the host
    /// does by itself when it finds the graphics device lost: for an application that learns
    /// of the loss first (its swap chain's present says the device was removed), and to try
    /// again after a rebuild failed. Asked before any layer was made, it makes the devices
    /// (and loads the two system libraries). The layers keep their ids and slots; every target is new;
    /// the application gets [`Event::LayersRebuilt`](crate::host::Event::LayersRebuilt) at the
    /// end of the turn and the whole window is drawn again. Let go of attached content first.
    pub fn rebuild_layers(&mut self) -> Result<(), LayerError> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            let (hwnd, size) = self.layer_window()?;
            let layers = self.st.layers.as_mut().ok_or(NONE)?;
            self.st.layers_reset = true;
            self.st.damage.all();
            self.st.touched = true;
            layers.rebuild(hwnd, size)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        Err(NONE)
    }

    /// What the host did for the layers after the last frame's present, and how long it took
    /// on the loop's thread ([`LayerFrame`]): `None` before the first frame with a layer, and
    /// in a window without layers.
    pub fn last_layer_frame(&self) -> Option<LayerFrame> {
        #[cfg(any(windows, target_os = "macos"))]
        {
            self.st.layers.as_ref().and_then(|l| l.last())
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        None
    }
}
