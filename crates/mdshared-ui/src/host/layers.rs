//! Composition layers: content the system's compositor shows inside the host's window, beside
//! the frame the host presents itself (feature `layers`, Windows, macOS and Linux, opt-in for
//! each window with [`Config::layers`](super::Config::layers)).
//!
//! **Two routes behind one interface.** On Windows and macOS the system's compositor
//! (DirectComposition; Core Animation through AppKit views) shows the content, as described
//! below. On Linux the host is the compositor (the pixel route, `layers/pixels.rs`): the
//! application hands the content over as pixels ([`LayerTarget::pixels`], [`LayerPixels`]) and
//! the host lays the frame's pixels over a slot on them at every present, by the same alpha.
//! The calls, the slot, the ground, the order of things on screen and the events are the same
//! on all three; what the target is, and so what an application attaches, differs.
//! [`Cx::layer_capabilities`](super::Cx::layer_capabilities) says which route a window has.
//! `docs/features/j1-layers-linux.md` says why Linux takes this route and not Wayland
//! subsurfaces or XComposite.
//!
//! A layer is a rectangle of the window (its slot) in which the application shows something the
//! toolkit's painter cannot draw: a WebView2 in composition mode, a Direct3D swap chain. The
//! application makes a layer ([`Cx::create_layer`](super::Cx::create_layer)), attaches its
//! content to the layer's target ([`Cx::layer_target`](super::Cx::layer_target)) and, in every
//! [`App::draw`](super::App::draw), says where the slot is and which flat colour lies under it
//! ([`Cx::place_layer`](super::Cx::place_layer)). The host's own present, softbuffer's copy of
//! the frame into the window, is not touched. With the feature off none of this is compiled.
//! With it on and `Config::layers` unset the window has no layer state: the host looks for it
//! in three places (after a present, at a press, at the end of a turn), finds none, and goes
//! on; every layer call answers [`LayerError::Disabled`] and nothing is made.
//!
//! **What is on screen.** From the back: the window's own pixels (the frame, with the slot
//! filled with its ground colour); the layers' content, each cut to its slot, a later layer
//! above an earlier one; and the front surface, which holds the toolkit's pixels that lie
//! over a slot (a menu, a tooltip, a shadow, a dialog's scrim). So the application draws its
//! menus and dialogs across a slot as across any other part of the window, and they show above
//! the content.
//!
//! **The ground colour and the alpha.** `place_layer` fills the slot with the ground colour
//! and gives its pixels alpha 0: nothing of the toolkit's there yet. What the application
//! draws over the slot afterwards is the overlay. The painter the slot was placed with keeps,
//! in each pixel's fourth byte, the alpha of what it has drawn there
//! ([`Painter::layered`](crate::gfx::Painter::layered)): an opaque fill makes it 255, and a
//! blended draw (a shadow, a scrim, a translucent fill, an antialiased edge, a picture's
//! translucent pixel) raises it by what it covers. The colour bytes stay what the drawing looks
//! like over the ground, so the window's own pixels are the frame as always. For the front
//! surface the host takes the ground's share, `(1 - alpha) * ground`, out again ([`lifted`]):
//! what is left is the toolkit's own light with its true alpha, and over the layer's content
//! it shows what the same drawing made straight over that content would, to within two levels
//! of 255 for one overlay drawn over the slot and two and a half for draws stacked on one
//! another, whatever the content's colour (tested for bright content under a dark ground and
//! the other way round, and stacks against straight alpha compositing). Text and icons are
//! drawn differently over a slot's open ground than beside it, because the front surface has
//! one alpha for a pixel: one coverage for the three channels (grey edges, no subpixel fringe;
//! the same weight, asserted). And in a window with layers every painter the host makes is
//! layered, slot or no slot in its frame or piece ([`layer_painter`]): its flat blends round
//! colour and alpha to the nearest level and its ten-box shadow is one blend of the boxes'
//! joint cover on every pixel, so nothing steps at a slot's edge or between frames; that
//! shadow is not the shadow of a window without layers (about a sixth heavier on a light
//! page, a sixth to a quarter lighter on the dark palette's panes). The ground is still given
//! with every `place_layer` call and should follow the content's own background: it is what
//! shows while the content has nothing to show. A change of the ground has the slot drawn
//! again (the host asks for that redraw itself when the frame did not cover the slot).
//!
//! **In step with the frame.** After a frame's present the host moves the layers' visuals,
//! writes the front surface's changed pixels (the frame's damage inside each slot, nothing
//! where a slot is clear and stays clear) and commits, all in one composition change. A frame
//! that changes nothing a layer shows makes no system call for the layers. The
//! window's own pixels and the composition change are two paths to the screen: measured, they
//! land in the same composed picture in all but about one frame in eight hundred while a slot
//! scrolls (see `docs/features/j1-layers-core.md`). A frame drawn at a new size (a live resize)
//! is different: there the two paths fall apart more often, so for such a frame the front
//! surface carries the whole frame, slots keyed out, and the window's own pixels are covered
//! until the first frame at an unchanged size goes back to the slots alone. That whole-frame
//! path is left out while a backdrop key is in force ([`Cx::frosted`](super::Cx::frosted)).
//! Content that paints on its own time (a web view given a new size) lags its slot by a
//! composed picture or more; an application holds the frame of a growing slot until the
//! content has painted ([`Cx::hold_layers`](super::Cx::hold_layers),
//! [`Cx::release_layers`](super::Cx::release_layers)), and the two move together.
//!
//! **Also.** What the layers can do ([`Cx::layer_capabilities`](super::Cx::layer_capabilities)),
//! which layer's slot holds a point ([`Cx::layer_at`](super::Cx::layer_at)) and where its
//! content is open in the last frame ([`Cx::layer_open_at`](super::Cx::layer_open_at)), a
//! slot with rounded corners ([`Cx::place_layer_rounded`](super::Cx::place_layer_rounded)).
//!
//! **Who owns what.** The application owns its content and every call on it (bounds of a web
//! view, a swap chain's presents, input forwarded to a web view), the layer ids, and the rule
//! that every draw that paints a slot's area calls `place_layer` first. The host owns the
//! devices (one Direct3D 11 device, hardware or the software rasterizer WARP, and one
//! DirectComposition device), the visuals, the front surface and when anything is committed.
//!
//! **When the system refuses.** A frame that has layer work asks after the device first. A
//! lost device is made again in that frame (three frames running at most: a device lost again
//! as soon as it is made is then left down). A call that fails in a frame's layer work or in
//! [`Cx::remove_layer`](super::Cx::remove_layer) drops every system object: made again at once
//! when it was the device that was lost, else down until
//! [`Cx::rebuild_layers`](super::Cx::rebuild_layers). Each time the application gets
//! [`Event::LayersRebuilt`](super::Event::LayersRebuilt) at the end of the turn: every target
//! is new (or, while the layers are down, refused), and it attaches its content again. Two
//! calls only hand their error back and drop nothing: `create_layer` and
//! [`Cx::commit_layers`](super::Cx::commit_layers).
//!
//! The model here ([`Slots`], [`Plan`], [`keyed`], [`open_at`]) is pure and tested without a
//! window (`layers_tests.rs`); the system calls are in `platform/layers.rs` (Windows) and
//! `platform/layers_appkit.rs` (macOS), driven by `layers/run.rs`.
//!
//! **macOS.** The same calls, the same model and the same runner, over AppKit and Core
//! Animation instead of DirectComposition. A layer is two views added inside winit's view
//! (above the layer softbuffer presents into): the host's outer view, which gives the slot its
//! place, its size and its clip, and an inner view, which [`LayerTarget::visual`] points at and
//! the application puts its content in (a `WKWebView` with an autoresizing mask that fills it
//! follows every resize of the slot by itself). The front is one Core Animation layer above
//! them, whose picture is the toolkit's pixels over the slots, taken out of the frame by the
//! same rule as on Windows. Every frame of a window with layers is one Core Animation
//! transaction: the application's draw, softbuffer's present (whose own transaction nests in
//! it) and the layers' moves, sizes and front, so a slot moves and resizes with the window's
//! pixels, and a frame at a new size needs no whole frame on the front (the host gives it
//! none on macOS). A press goes where it lands, as AppKit sends it: the outer view answers
//! AppKit's hit test with nothing where the front holds a pixel of the toolkit's, so a press on
//! a menu drawn over the page reaches winit's view and one on the open page reaches the page.
//! The host hears of the second as [`Event::LayerPress`](super::Event::LayerPress) (a local
//! event monitor sees it before AppKit sends it on), so a menu or dropdown beside the slot can
//! close on it as on any press outside it. Mouse moves over the toolkit's pixels on a slot go
//! to winit's view and not to the content, so the page under a menu neither hovers nor sets
//! the cursor there. There is no graphics device ([`LayerTarget::device`] is null, `software` false,
//! [`Config::layers_software`](super::Config::layers_software) means nothing), nothing is
//! ever lost, and [`Cx::commit_layers`](super::Cx::commit_layers) only shows a front that
//! changed (one whose commit failed stays changed, so the next commit tries it again).
//! [`Cx::register_focus_child`](super::Cx::register_focus_child) takes a layer's
//! target view there.
//!
//! Deliberately not here: a WebView2 or any other engine (the crate depends on none; the
//! example `layers` brings WebView2 and the example `layers_appkit` WebKit as development
//! dependencies); a corner radius for a slot (the toolkit draws rounded corners over the
//! slot's corners, and they show above the content like any other overlay); Sprawl's map or
//! any other content of an application's; input for the content (on Windows and Linux the host
//! hands the application the pointer and key events as always, and the application forwards
//! what the content should get; on macOS AppKit sends the content its own input, and the host
//! hands the application the rest, and [`Event::LayerPress`](super::Event::LayerPress) for a
//! press the content took); layers that overlap each other
//! (allowed, but the front surface holds one overlay, so keep slots apart); a layer above the
//! toolkit's pixels; several windows; the whole-frame path under a backdrop; hearing of a lost
//! device while no frame has layer work (it is found by the next frame that changes something
//! a layer shows, or by [`Cx::rebuild_layers`](super::Cx::rebuild_layers)); drawing over a
//! slot by anything but the painter the slot was placed with (a second `Painter` made on the
//! same bitmap, a direct write to `Painter::bmp`, `mdshared_text::Bitmap`'s own drawing calls,
//! a document renderer, the terminal view): those do not raise the alpha, so a blended pixel
//! of theirs over open ground is lost on the front surface; a backdrop key together with
//! layers (refused: `place_layer` hides the layer and answers [`LayerError::Backdrop`]);
//! `slide_fade` and `push` of `anim::region` (and page switches) across a slot's edge or after
//! a ground change, which move whole pixels with an alpha that belongs to another place or
//! another ground (a fade in place over one ground is right).
//! Tested: the model by the unit tests (`layers_tests.rs`); the runner, with every system call
//! recorded and made to fail, by `layers/run_tests.rs`; every drawing call of the painter
//! over a slot by `gfx/layered_tests.rs`; the overlay against a reference
//! drawing by pixel tests and a sheet (`layers_sheet`); the system side by the example
//! `layers`, run in the background on Windows 11 (its own window captured with
//! Windows.Graphics.Capture), and on macOS by the example `layers_appkit` (its own window read
//! back from the window server). Which commit each was run on is in
//! `docs/features/j1-layers-core.md`. The pixel route: its arithmetic and books by
//! `layers/pixels_tests.rs` on every system, and the Linux host by CI's jobs
//! (`docs/features/j1-layers-linux.md`). Not seen by a person.

// Off Windows and macOS the front-surface half of the model (keying, uploads) is not used (on
// Linux the pixel route takes its place), and elsewhere nothing but the tests uses the model.
#![cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use mdshared_text::Bitmap;

// The tests read the chrome mark.
#[cfg(test)]
use crate::frost;
use crate::gfx::Rgb;

#[path = "layers/cx.rs"]
mod cx;
#[path = "layers/hold.rs"]
mod hold;
#[path = "layers/query.rs"]
mod query;
#[cfg(any(windows, target_os = "macos"))]
#[path = "layers/run.rs"]
mod run;
#[cfg(any(windows, target_os = "macos"))]
pub(super) use run::Layers;
#[path = "layers/pixels.rs"]
mod pixels;
pub use pixels::LayerPixels;
#[cfg(target_os = "linux")]
pub(super) use pixels::Soft as Layers;

/// The host's layers on a system without them: never made, so [`Cx`](super::Cx)'s calls answer
/// [`LayerError::Unsupported`].
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
pub(super) struct Layers;

/// A device rectangle of the client area: x0, y0, x1, y1, the far edges not included.
pub(super) type DevRect = (u32, u32, u32, u32);
/// A device rectangle that may reach outside the client area.
pub(super) type WideRect = (i32, i32, i32, i32);

/// The most layers one window keeps. A window is expected to have about eight.
pub const MAX_LAYERS: usize = 64;

/// The longest a frame is held ([`Cx::hold_layers`](super::Cx::hold_layers)), from the draw
/// that holds it: an `until` further away is brought in to this. The content waited for is
/// another process's (a web page's), and the window's own frame waits with it.
pub const MAX_HOLD: std::time::Duration = std::time::Duration::from_millis(500);

/// The instant a hold asked until `until` during a draw at `now` lasts until: `until`, at most
/// [`MAX_HOLD`] after `now`.
#[cfg_attr(not(windows), allow(dead_code))] // the hold is Windows' (macOS shares the runner, never holds)
pub(super) fn hold_limit(until: std::time::Instant, now: std::time::Instant) -> std::time::Instant {
    until.min(now + MAX_HOLD)
}

/// The last id handed out by any host of the process: an id is never used twice.
static LAST_ID: AtomicU64 = AtomicU64::new(0);

/// A layer made with [`Cx::create_layer`](super::Cx::create_layer). Not a system handle, and
/// never used again in the process, so an id that outlived its layer names nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayerId(u64);

/// Why a layer call did nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayerError {
    /// This system has no layers (Windows, macOS and Linux have them, each its own route:
    /// [`Cx::layer_capabilities`](super::Cx::layer_capabilities) says which).
    Unsupported,
    /// The window was not made with [`Config::layers`](super::Config::layers).
    Disabled,
    /// No layer has this id: it was removed, or the id is another window's.
    UnknownLayer,
    /// A slot may only be given during the host's draw.
    NotDrawing,
    /// The window already has [`MAX_LAYERS`] layers.
    TooManyLayers,
    /// A backdrop key is in force in this frame ([`Cx::frosted`](super::Cx::frosted)):
    /// layers and a window backdrop do not go together, so the layer is hidden and nothing
    /// is drawn. The frame's slot pixels would reach the window with an alpha below 255,
    /// which a backdrop shows as light added to it.
    Backdrop,
    /// The system refused: no Direct3D device (not even the software one), no composition
    /// device, or a call on them failed. The text is the system's own message. Layers stay
    /// made in the host's books; [`Cx::rebuild_layers`](super::Cx::rebuild_layers) tries again.
    Failed(String),
}

impl std::fmt::Display for LayerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LayerError::Unsupported => f.write_str("composition layers are not supported here"),
            LayerError::Disabled => f.write_str("the window was not made with Config::layers"),
            LayerError::UnknownLayer => f.write_str("no layer has this id"),
            LayerError::NotDrawing => f.write_str("a layer is placed only during a draw"),
            LayerError::TooManyLayers => f.write_str("the window has its most layers already"),
            LayerError::Backdrop => f.write_str("a layer cannot be placed under a window backdrop"),
            LayerError::Failed(why) => write!(f, "the system refused: {why}"),
        }
    }
}

impl std::error::Error for LayerError {}

/// What an application attaches its content to: raw COM pointers, borrowed. Neither is counted
/// for the caller (no `AddRef` was made): wrap each without taking ownership and clone it to
/// keep it (with the `windows` crate, `IDCompositionVisual::from_raw_borrowed(&ptr)` and
/// `.cloned()`).
///
/// The pointers are good until the layer is removed, the host ends, or
/// [`Event::LayersRebuilt`](super::Event::LayersRebuilt) arrives, whichever is first: when the
/// host lets go of its system objects (a lost device, a failed call, a rebuild asked for) it
/// keeps what the targets point at alive until that event has been delivered, so a pointer
/// read in a call that comes before the event (an [`App::presented`](super::App::presented),
/// say) is still that of a live object. Nothing is shown through such a target any more.
/// `generation` goes up by one each time the system objects are let go of, for a caller that
/// would rather compare than keep count. Content attached to a target must be let go of by
/// the time the event's handler returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayerTarget {
    /// Windows: an `IDCompositionVisual2*` (so also an `IDCompositionVisual*` and an
    /// `IUnknown*`): give it to `ICoreWebView2CompositionController::SetRootVisualTarget`, or
    /// set a composition swap chain as its content (`SetContent`) and say
    /// [`Cx::commit_layers`](super::Cx::commit_layers). Its top-left corner is the slot's, in
    /// device px; the host cuts what it shows to the slot. Do not set its offset or clip:
    /// content that must sit elsewhere gets a visual of its own under this one.
    ///
    /// macOS: an `NSView*`, not retained for the caller, on the main thread. Add the content
    /// as its subview (`addSubview:`), with the view's bounds as the content's frame and an
    /// autoresizing mask of width and height sizable: the host sizes this view with the slot,
    /// in the frame's own Core Animation transaction, and the content follows. Its bounds are
    /// the slot in points; the host clips to them. Do not move, resize, hide or remove this
    /// view itself, and take the content out of it (`removeFromSuperview`) when the target
    /// dies.
    pub visual: *mut std::ffi::c_void,
    /// Windows: the host's `ID3D11Device*`, made with BGRA support: a swap chain for the layer
    /// can be made on it (`CreateSwapChainForComposition`), so the window has one device. Its
    /// immediate context is used by the host on the loop's thread only; use it there too.
    /// macOS: null (there is no device; Metal content brings its own).
    pub device: *mut std::ffi::c_void,
    /// How many times the host has let go of its system objects since it started.
    pub generation: u64,
    /// Whether the device is the software rasterizer (WARP). Always false on macOS.
    pub software: bool,
    /// Linux: where the layer's content is handed over as pixels, which the host lays under
    /// its own frame at every present ([`LayerPixels::write`]). `visual` and `device` are null
    /// there and `software` is true: no system compositor or graphics device is involved.
    #[cfg(target_os = "linux")]
    pub pixels: LayerPixels,
}

/// What the composition layers can do in this window ([`Cx::layer_capabilities`](super::Cx::layer_capabilities)),
/// for an application that picks between a layer and its child-window path at start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayerCapabilities {
    /// Layers can be made here, and their content is shown under the toolkit's menus, tooltips,
    /// shadows and scrims. False without [`Config::layers`](super::Config::layers) and on a
    /// system without layers (any but Windows, macOS and Linux). On Windows a layer can still
    /// fail to be made (no graphics device): [`Cx::create_layer`](super::Cx::create_layer)
    /// answers that.
    pub embedding: bool,
    /// The content is handed over as pixels ([`LayerTarget::pixels`]) and laid under the frame
    /// by the host (Linux, on X11, XWayland and native Wayland alike).
    pub pixels: bool,
    /// The content is attached to a visual of the system's compositor
    /// ([`LayerTarget::visual`]: Windows' DirectComposition visual, or on macOS an `NSView`
    /// shown by Core Animation).
    pub system: bool,
    /// [`Cx::place_layer_rounded`](super::Cx::place_layer_rounded) cuts the content itself to
    /// the rounded corners (Windows: a DirectComposition rectangle clip with radii). Where it
    /// is false the content is cut to the square slot and the corners the toolkit draws over
    /// it hide what lies past the curve.
    pub rounded_clip: bool,
    /// What the toolkit draws over a slot shows above the content (menus, tooltips, dialogs,
    /// their shadows): wherever [`embedding`](Self::embedding) is.
    pub front: bool,
    /// [`Cx::hold_layers`](super::Cx::hold_layers) holds a frame's composition change until
    /// the content has painted (Windows).
    pub hold: bool,
}

/// The capabilities of a window's layers on this system: `on` when the window was made with
/// [`Config::layers`](super::Config::layers) (and so has layer state).
pub(super) fn capabilities(on: bool) -> LayerCapabilities {
    let embedding = on && cfg!(any(windows, target_os = "macos", target_os = "linux"));
    let win = on && cfg!(windows);
    LayerCapabilities {
        embedding,
        pixels: on && cfg!(target_os = "linux"),
        system: on && cfg!(any(windows, target_os = "macos")),
        rounded_clip: win,
        front: embedding,
        hold: win,
    }
}

/// What the host did for the layers after one frame's present, for an application that
/// measures ([`Cx::last_layer_frame`](super::Cx::last_layer_frame)). Times are of the loop's
/// thread only: what the system's compositor and the graphics card do afterwards is not in them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct LayerFrame {
    /// The frame's number ([`Presented::frame`](super::Presented::frame)).
    pub frame: u64,
    /// The front surface was given the whole frame (a frame at a new size).
    pub whole: bool,
    /// Pixels written to the front surface.
    pub uploaded: u64,
    /// Whether a composition change was committed. False for a frame that changed nothing a
    /// layer shows: such a frame makes no system call for the layers.
    pub committed: bool,
    /// The frame's composition change was set on the system's objects but not committed: the
    /// application held it ([`Cx::hold_layers`](super::Cx::hold_layers)), and it shows at the
    /// release, the next frame that is not held, or the hold's instant.
    pub held: bool,
    /// Copying the pixels out of the frame and taking the ground colour out of them.
    pub key: Duration,
    /// Writing them to the front surface, and moving and trimming.
    pub upload: Duration,
    /// The commit.
    pub commit: Duration,
}

// ---- the model ---------------------------------------------------------------------------------

/// A slot as the application gave it: where, and over which flat colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub(super) rect: WideRect,
    pub(super) ground: Rgb,
    /// The radius of the slot's corners in device px; 0 for square ones.
    pub(super) radius: u32,
}

#[derive(Clone, Debug)]
struct Slot {
    id: LayerId,
    /// What the application last asked for: `None` while hidden or never placed.
    want: Option<Placed>,
    /// What the last plan gave the layer's visual and keyed the front surface by.
    shown: Option<Placed>,
    /// The front surface is known to be transparent all over this slot, where it is shown.
    /// It is a fact about a place: [`Slots::plan`] takes it back when the slot moves to where
    /// another slot's pixels may lie.
    clear: bool,
    /// Where the last frames drew nothing over the slot ([`Slots::note_open`]).
    open: Open,
}

/// Which pixels of a slot showed its content with nothing of the toolkit's over them, as the
/// frames presented so far left them: one bit a pixel of `rect`, set where the frame's alpha
/// was 0. A pixel no frame has told about since the slot took `rect` is not open.
#[derive(Clone, Debug, Default)]
struct Open {
    rect: DevRect,
    bits: Vec<u64>,
}

impl Open {
    /// Starts again, nothing open, for the slot's place `rect` in the window.
    fn reset(&mut self, rect: DevRect) {
        let n = (rect.2 - rect.0) as usize * (rect.3 - rect.1) as usize;
        self.rect = rect;
        self.bits.clear();
        self.bits.resize(n.div_ceil(64), 0);
    }

    fn at(&self, x: u32, y: u32) -> bool {
        let r = self.rect;
        if x < r.0 || y < r.1 || x >= r.2 || y >= r.3 {
            return false;
        }
        let i = (y - r.1) as usize * (r.2 - r.0) as usize + (x - r.0) as usize;
        self.bits
            .get(i / 64)
            .is_some_and(|w| w >> (i % 64) & 1 == 1)
    }
}

/// Writes the open bits of one row of a slot's pixels `px`, the first being bit `i`: set where
/// the alpha is 0, cleared elsewhere. A word at a time: up to 64 pixels make one word, which
/// replaces its part of the bits in one write. Bits past the end of `bits` are not written.
fn note_row(bits: &mut [u64], mut i: usize, mut px: &[[u8; 4]]) {
    while !px.is_empty() {
        let (word, bit) = (i / 64, i % 64);
        let n = (64 - bit).min(px.len());
        let mut v = 0u64;
        for (k, p) in px[..n].iter().enumerate() {
            v |= u64::from(p[3] == 0) << k;
        }
        let mask = if n == 64 { u64::MAX } else { (1u64 << n) - 1 } << bit;
        if let Some(w) = bits.get_mut(word) {
            *w = (*w & !mask) | ((v << bit) & mask);
        }
        px = &px[n..];
        i += n;
    }
}

/// One block of the frame to key and write to the front surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Upload {
    /// The slot it belongs to, by its place in the order of creation.
    pub(super) slot: usize,
    pub(super) rect: DevRect,
    pub(super) ground: Rgb,
    /// The block is the whole of the slot that lies in the window.
    pub(super) covers: bool,
    /// The front surface is already transparent there: a block with no overlay in it need not
    /// be written.
    pub(super) skip_if_clear: bool,
}

/// What one frame asks of the system, in the order it is done: resize the front surface, write
/// the whole frame, move the visuals, write the keyed blocks, trim, commit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    /// The front surface's new size, when the frame's differs from the last.
    pub(super) resize: Option<(u32, u32)>,
    /// The whole frame goes to the front surface first (a frame at a new size).
    pub(super) whole: bool,
    /// Layers whose visual moves, shows or hides (`None`).
    pub(super) moves: Vec<(usize, Option<WideRect>)>,
    /// Of the layers that move or show, those whose content is cut to rounded corners: the
    /// rectangle and the radius in device px, set after the move (which cuts it square).
    pub(super) rounds: Vec<(usize, WideRect, u32)>,
    pub(super) uploads: Vec<Upload>,
    /// The rectangles the front surface keeps; everything else turns transparent.
    pub(super) trim: Option<Vec<DevRect>>,
    /// Slots that changed place or ground in a frame that did not draw all of them: drawn again
    /// in the next frame, so that every pixel of the slot is keyed by its present ground.
    pub(super) redraw: Vec<DevRect>,
}

impl Plan {
    /// Nothing to do: the frame makes no system call for the layers.
    pub(super) fn is_empty(&self) -> bool {
        self.resize.is_none()
            && !self.whole
            && self.moves.is_empty()
            && self.uploads.is_empty()
            && self.trim.is_none()
    }
}

/// The overlap of two device rectangles, if they share any pixel.
pub(super) fn overlap(a: DevRect, b: DevRect) -> Option<DevRect> {
    let r = (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    (r.0 < r.2 && r.1 < r.3).then_some(r)
}

/// The part of `r` inside a client area of `size`, if any.
pub(super) fn cut(r: WideRect, size: (u32, u32)) -> Option<DevRect> {
    let (w, h) = (
        size.0.min(i32::MAX as u32) as i32,
        size.1.min(i32::MAX as u32) as i32,
    );
    let c = (r.0.max(0), r.1.max(0), r.2.min(w), r.3.min(h));
    (c.0 < c.2 && c.1 < c.3).then_some((c.0 as u32, c.1 as u32, c.2 as u32, c.3 as u32))
}

fn within(inner: DevRect, outer: DevRect) -> bool {
    inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
}

/// The layers of one window and what the system was last told about each: the books the host
/// keeps so that a frame asks the system only for what changed. No system call is made here.
#[derive(Clone, Debug, Default)]
pub(super) struct Slots {
    slots: Vec<Slot>,
    /// The frame's size at the last plan; (0, 0) before the first.
    size: (u32, u32),
    /// The front surface holds a whole frame, not only the slots.
    whole: bool,
}

impl Slots {
    /// A new layer, above the ones made before, hidden until it is placed.
    pub(super) fn create(&mut self) -> Result<LayerId, LayerError> {
        if self.slots.len() >= MAX_LAYERS {
            return Err(LayerError::TooManyLayers);
        }
        let id = LAST_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |last| {
                last.checked_add(1)
            })
            .map(|last| LayerId(last + 1))
            .map_err(|_| LayerError::TooManyLayers)?;
        self.slots.push(Slot {
            id,
            want: None,
            shown: None,
            clear: true,
            open: Open::default(),
        });
        Ok(id)
    }

    /// The layer's place in the order of creation.
    pub(super) fn index(&self, id: LayerId) -> Option<usize> {
        self.slots.iter().position(|s| s.id == id)
    }

    pub(super) fn len(&self) -> usize {
        self.slots.len()
    }

    /// The id of the layer at place `i` in the order of creation (macOS: which layer a press on
    /// a target view belongs to).
    #[cfg(any(target_os = "macos", test))]
    pub(super) fn id_at(&self, i: usize) -> Option<LayerId> {
        self.slots.get(i).map(|s| s.id)
    }

    /// Forgets the layer; its place in the order is answered, for the caller's own list. The
    /// front surface no longer holds a whole frame afterwards (the caller trims it to
    /// [`kept`](Self::kept) at once).
    pub(super) fn remove(&mut self, id: LayerId) -> Option<usize> {
        let i = self.index(id)?;
        self.slots.remove(i);
        self.whole = false;
        Some(i)
    }

    /// The slot the next frame shows the layer in. A rectangle with no area hides it.
    pub(super) fn place(
        &mut self,
        id: LayerId,
        rect: WideRect,
        ground: Rgb,
    ) -> Result<(), LayerError> {
        self.place_rounded(id, rect, ground, 0)
    }

    /// As [`place`](Self::place), the content cut to corners of `radius` device px (0:
    /// square). The radius is held to half the slot's shorter side.
    pub(super) fn place_rounded(
        &mut self,
        id: LayerId,
        rect: WideRect,
        ground: Rgb,
        radius: u32,
    ) -> Result<(), LayerError> {
        let i = self.index(id).ok_or(LayerError::UnknownLayer)?;
        let side =
            (i64::from(rect.2) - i64::from(rect.0)).min(i64::from(rect.3) - i64::from(rect.1));
        let radius = radius.min(u32::try_from(side.max(0) / 2).unwrap_or(u32::MAX));
        self.slots[i].want = (rect.0 < rect.2 && rect.1 < rect.3).then_some(Placed {
            rect,
            ground,
            radius,
        });
        Ok(())
    }

    /// Hides the layer from the next frame on.
    pub(super) fn hide(&mut self, id: LayerId) -> Result<(), LayerError> {
        let i = self.index(id).ok_or(LayerError::UnknownLayer)?;
        self.slots[i].want = None;
        Ok(())
    }

    /// The top-most layer (the last made) whose slot, as the application last placed it,
    /// holds device px `(x, y)`, and that slot. Hidden layers hold nothing.
    pub(super) fn at(&self, x: i64, y: i64) -> Option<(LayerId, WideRect)> {
        self.slots.iter().rev().find_map(|s| {
            let p = s.want?;
            let inside = x >= i64::from(p.rect.0)
                && x < i64::from(p.rect.2)
                && y >= i64::from(p.rect.1)
                && y < i64::from(p.rect.3);
            inside.then_some((s.id, p.rect))
        })
    }

    /// Where the application last put the layer, if it is to be shown.
    pub(super) fn wanted(&self, id: LayerId) -> Option<Placed> {
        self.slots[self.index(id)?].want
    }

    /// The parts of the front surface that belong to a shown slot, in a window of the size last
    /// planned for: what a trim keeps.
    pub(super) fn kept(&self) -> Vec<DevRect> {
        self.slots
            .iter()
            .filter_map(|s| cut(s.shown?.rect, self.size))
            .collect()
    }

    /// Everything the system holds is gone (a device was lost and made again): nothing is
    /// shown, the front surface is empty, and the next plan gives every placed layer its slot
    /// again.
    pub(super) fn reset(&mut self) {
        for s in &mut self.slots {
            s.shown = None;
            s.clear = true;
        }
        self.whole = false;
        self.size = (0, 0);
    }

    /// What the frame just presented asks of the system. `size` is the frame's size in device
    /// px, `presented` the device rectangles it drew, and `whole_ok` false keeps the front
    /// surface to the slots even at a new size (a backdrop key is in force).
    ///
    /// The plan is taken as done: the books are brought up to it here. A caller whose system
    /// call then fails makes its devices again and says [`reset`](Self::reset).
    pub(super) fn plan(&mut self, size: (u32, u32), presented: &[DevRect], whole_ok: bool) -> Plan {
        self.plan_held(size, presented, whole_ok, false)
    }

    /// [`plan`](Self::plan) for a frame whose composition change the application holds
    /// ([`Cx::hold_layers`](super::Cx::hold_layers)) when `held`: such a frame carries the
    /// whole frame on the front surface whenever it drew the whole window, at a new size or
    /// not, so that while it waits for its commit nothing of the window's own pixels, which
    /// reach the screen at once, can be seen apart from the composition the screen still
    /// shows (the front surface of the frame before, when that one was whole too).
    pub(super) fn plan_held(
        &mut self,
        size: (u32, u32),
        presented: &[DevRect],
        whole_ok: bool,
        held: bool,
    ) -> Plan {
        let mut plan = Plan::default();
        if size.0 == 0 || size.1 == 0 || (self.slots.is_empty() && !self.whole) {
            return plan;
        }
        let first = self.size == (0, 0);
        let resized = size != self.size;
        if resized {
            plan.resize = Some(size);
        }
        let all = (0, 0, size.0, size.1);
        let any_shown = self.slots.iter().any(|s| s.want.is_some());
        // A frame at a new size carries everything, so that the window's own pixels, which
        // take another way to the screen, are covered while the two could be seen apart.
        plan.whole = whole_ok
            && ((resized && !first) || held)
            && any_shown
            && presented.iter().any(|&d| within(all, d));
        let was_whole = std::mem::replace(&mut self.whole, plan.whole);
        let mut retrim = was_whole && !plan.whole;
        // Where the front surface may hold pixels before this plan: the places of the slots
        // that are not known clear. `clear` is said of a slot, the surface is laid out by
        // place, so a slot that moves keeps its `clear` only where it lands on none of these.
        let occupied: Vec<WideRect> = self
            .slots
            .iter()
            .filter(|s| !s.clear)
            .filter_map(|s| s.shown.map(|p| p.rect))
            .collect();
        let meets = |a: WideRect, b: WideRect| a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3;
        for (i, s) in self.slots.iter_mut().enumerate() {
            let changed = s.want != s.shown;
            let moved = s.want.map(|p| (p.rect, p.radius)) != s.shown.map(|p| (p.rect, p.radius));
            if moved {
                plan.moves.push((i, s.want.map(|p| p.rect)));
                if let Some(p) = s.want.filter(|p| p.radius > 0) {
                    plan.rounds.push((i, p.rect, p.radius));
                }
                retrim |= !plan.whole;
                if let Some(to) = s.want
                    && occupied.iter().any(|&h| meets(h, to.rect))
                {
                    // Another slot's overlay may still lie there (the trim keeps the place,
                    // which is this slot's now): a block with no overlay must be written.
                    s.clear = false;
                }
            }
            // After a resize the part of the slot inside the window may differ with the slot's
            // own rectangle unchanged.
            retrim |= resized && !plan.whole && s.shown.is_some();
            if was_whole && !plan.whole {
                // The slot's pixels came with the whole frame: what they hold is not known here.
                s.clear = false;
            }
            s.shown = s.want;
            let Some(placed) = s.want else {
                s.clear = true;
                continue;
            };
            let Some(inside) = cut(placed.rect, size) else {
                continue;
            };
            let blocks: Vec<DevRect> = if plan.whole {
                vec![inside]
            } else {
                presented
                    .iter()
                    .filter_map(|&d| overlap(inside, d))
                    .collect()
            };
            for rect in blocks {
                plan.uploads.push(Upload {
                    slot: i,
                    rect,
                    ground: placed.ground,
                    covers: rect == inside,
                    skip_if_clear: s.clear && !plan.whole,
                });
            }
            if changed && !presented.iter().any(|&d| within(inside, d)) {
                plan.redraw.push(inside);
            }
        }
        self.size = size;
        if retrim {
            plan.trim = Some(self.kept());
        }
        plan
    }

    /// Notes which pixels of the device rectangle `block` of the frame `bmp` show slot `slot`'s
    /// content with nothing drawn over them (alpha 0), for [`open_layer_at`](Self::open_layer_at). The
    /// slot's place is its shown one, cut to the window of the last plan; when that changed
    /// since the last note, everything noted before is forgotten. A block outside the slot or
    /// the bitmap notes nothing.
    pub(super) fn note_open(&mut self, slot: usize, block: DevRect, bmp: &Bitmap) {
        let size = self.size;
        let Some(s) = self.slots.get_mut(slot) else {
            return;
        };
        let Some(rect) = s.shown.and_then(|p| cut(p.rect, size)) else {
            return;
        };
        if s.open.rect != rect || s.open.bits.is_empty() {
            s.open.reset(rect);
        }
        let Some(b) = overlap(block, rect) else {
            return;
        };
        let w = bmp.width as usize;
        if b.2 > bmp.width || b.3 > bmp.height || bmp.pixels.len() < w * bmp.height as usize * 4 {
            return;
        }
        let rw = (rect.2 - rect.0) as usize;
        for y in b.1..b.3 {
            let row = &bmp.pixels
                [(y as usize * w + b.0 as usize) * 4..(y as usize * w + b.2 as usize) * 4];
            let i = (y - rect.1) as usize * rw + (b.0 - rect.0) as usize;
            note_row(&mut s.open.bits, i, row.as_chunks::<4>().0);
        }
    }

    /// The layer whose shown slot holds device px `(x, y)`, when the last frames drew nothing
    /// of the toolkit's there ([`note_open`](Self::note_open)): a press there is the content's.
    /// Of slots that overlap, the one above (made later) answers, or nothing when the toolkit
    /// drew over it there. Answers the slot's shown place too (not cut to the window).
    pub(super) fn open_layer_at(&self, x: i64, y: i64) -> Option<(LayerId, WideRect)> {
        let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y)) else {
            return None;
        };
        let s = self.slots.iter().rev().find(|s| {
            s.shown
                .and_then(|p| cut(p.rect, self.size))
                .is_some_and(|r| x >= r.0 && y >= r.1 && x < r.2 && y < r.3)
        })?;
        let shown = s.shown?;
        let rect = cut(shown.rect, self.size)?;
        (s.open.rect == rect && s.open.at(x, y)).then_some((s.id, shown.rect))
    }

    /// The caller wrote (or skipped) a planned block: `overlay` says whether any pixel of it
    /// was not fully transparent.
    pub(super) fn wrote(&mut self, upload: &Upload, overlay: bool) {
        let Some(s) = self.slots.get_mut(upload.slot) else {
            return;
        };
        if overlay {
            s.clear = false;
        } else if upload.covers {
            s.clear = true;
        }
    }
}

/// The device rectangle `r` of `bmp` as the front surface's pixels: premultiplied `0xAARRGGBB`
/// in rows of the rectangle's width, written into `out` (emptied first). A pixel that is not
/// opaque has `ground` taken out of it by its alpha ([`lifted`]), so open ground becomes
/// transparent; an opaque pixel is the toolkit's own and stays as it is. True when any pixel of the block
/// is not fully transparent. A rectangle that reaches outside the bitmap gives an empty block
/// and false.
pub(super) fn keyed(bmp: &Bitmap, r: DevRect, ground: Rgb, out: &mut Vec<u32>) -> bool {
    out.clear();
    let (w, h) = (bmp.width as usize, bmp.height as usize);
    let (x0, y0, x1, y1) = (r.0 as usize, r.1 as usize, r.2 as usize, r.3 as usize);
    if x0 >= x1 || y0 >= y1 || x1 > w || y1 > h || bmp.pixels.len() < w * h * 4 {
        return false;
    }
    let g = [
        u32::from(ground[0]),
        u32::from(ground[1]),
        u32::from(ground[2]),
    ];
    let mut any = 0u32;
    // The last blended pixel and what it became: a scrim or a shadow over flat ground is long
    // runs of one value, which then cost a comparison each. (0 is not a blended pixel.)
    let mut last = (0u32, 0u32);
    out.reserve((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        let row = &bmp.pixels[(y * w + x0) * 4..(y * w + x1) * 4];
        out.extend(row.as_chunks::<4>().0.iter().map(|px| {
            let px = u32::from_le_bytes(*px);
            let px = if px >= 0xff00_0000 {
                px
            } else if px < 0x0100_0000 {
                0
            } else if px == last.0 {
                last.1
            } else {
                last = (px, lifted(px, g));
                last.1
            };
            any |= px;
            px
        }));
    }
    any != 0
}

/// Makes the device rectangle `rect` of `bmp` (cut to it) open ground of a slot: the colour
/// stays, the alpha becomes 0, "nothing of the toolkit's here".
fn open(bmp: &mut Bitmap, rect: WideRect) {
    let (w, h) = (bmp.width as i32, bmp.height as i32);
    let (x0, x1) = (rect.0.clamp(0, w) as usize, rect.2.clamp(0, w) as usize);
    let (y0, y1) = (rect.1.clamp(0, h) as usize, rect.3.clamp(0, h) as usize);
    let stride = bmp.width as usize;
    for y in y0..y1 {
        let row = &mut bmp.pixels[(y * stride + x0) * 4..(y * stride + x1.max(x0)) * 4];
        for px in row.as_chunks_mut::<4>().0 {
            px[3] = 0;
        }
    }
}

/// What a pixel of the frame, `px` (`0xAARRGGBB`), is on the front surface over a slot of the
/// ground `g` (red, green, blue): premultiplied `0xAARRGGBB`. The frame's colour is the
/// drawing over the ground and its alpha how much of the pixel is the toolkit's
/// ([`Painter::layered`](crate::gfx::Painter::layered)), so the ground's share,
/// `(1 - alpha) * ground`, is taken out again and what is left is the toolkit's own light,
/// held to its alpha. Alpha 255 is the pixel as it is and alpha 0 nothing.
#[inline]
pub(super) fn lifted(px: u32, g: [u32; 3]) -> u32 {
    let a = px >> 24;
    match a {
        255 => px,
        0 => 0,
        _ => {
            let keep = 255 - a;
            let ch = |shift: u32, g: u32| {
                let c = (px >> shift) & 0xff;
                // Rounded: `(keep * g) / 255` to the nearest.
                let under = (keep * g + 127) / 255;
                c.saturating_sub(under).min(a)
            };
            (a << 24) | (ch(16, g[0]) << 16) | (ch(8, g[1]) << 8) | ch(0, g[2])
        }
    }
}

/// The drawing half of [`Cx::place_layer`](super::Cx::place_layer): fills `slot` (logical px)
/// with `ground` through the painter (so inside its clip) and marks what was filled, inside
/// `frame` too (the device rectangle the frame draws). Answers the slot in device px as the
/// painter rounds it, or `None`, having drawn nothing, for a slot with no area or one that is
/// not made of numbers.
pub(super) fn paint_slot(
    p: &mut crate::gfx::Painter,
    frame: WideRect,
    slot: crate::gfx::Rect,
    ground: Rgb,
) -> Option<WideRect> {
    let sane = [slot.x, slot.y, slot.w, slot.h]
        .iter()
        .all(|v| v.is_finite())
        && slot.w > 0.0
        && slot.h > 0.0;
    if !sane {
        return None;
    }
    let d = p.dev_rect(slot);
    if d.0 >= d.2 || d.1 >= d.3 {
        return None;
    }
    p.fill(slot, ground);
    // The painter's own clip, read by clipping to more than any window holds (which changes
    // nothing): the mark goes only where the fill went.
    let own = p.clip(crate::gfx::Rect::new(-1.0e7, -1.0e7, 2.0e7, 2.0e7));
    let meet = |a: WideRect, b: WideRect| (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    let cut = meet(meet(d, frame), own);
    if cut.0 < cut.2 && cut.1 < cut.3 {
        open(p.bmp, cut);
        // From here on the painter keeps the alpha of what it draws over the slot (the host's
        // painters are layered already: `layer_painter`).
        p.set_layered();
    }
    Some(d)
}

/// How much of the device pixel `(x, y)` lies inside the rounded rectangle `d` with corners of
/// `r` device px, from 0 to 1, read at the pixel's centre with a one-pixel ramp across the
/// curve. The straight sides lie on pixel edges, so a pixel of `d` away from the corners is
/// wholly inside.
fn rounded_cover(d: WideRect, r: f32, x: i32, y: i32) -> f32 {
    if x < d.0 || y < d.1 || x >= d.2 || y >= d.3 {
        return 0.0;
    }
    let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
    let (l, t, rr, b) = (
        d.0 as f32 + r,
        d.1 as f32 + r,
        d.2 as f32 - r,
        d.3 as f32 - r,
    );
    let ox = if cx < l {
        cx - l
    } else if cx > rr {
        cx - rr
    } else {
        0.0
    };
    let oy = if cy < t {
        cy - t
    } else if cy > b {
        cy - b
    } else {
        0.0
    };
    if ox == 0.0 || oy == 0.0 {
        return 1.0;
    }
    (r - (ox * ox + oy * oy).sqrt() + 0.5).clamp(0.0, 1.0)
}

/// [`open`] for a slot with rounded corners: inside `cut` (a part of the slot `d`), each pixel
/// wholly inside the rounded rectangle becomes `ground` at alpha 0, open ground of the slot;
/// a pixel on its curve becomes `ground` laid over what was drawn there by the pixel's share
/// inside, with an alpha of what lies outside (the share outside times the pixel's alpha), so
/// that the front surface carries the corner's blended edge over the content; a pixel outside
/// the curve is left as it is.
fn open_rounded(bmp: &mut Bitmap, d: WideRect, cut: WideRect, r: f32, ground: Rgb) {
    let (w, h) = (bmp.width as i32, bmp.height as i32);
    // Nothing outside the slot is touched.
    let (x0, x1) = (cut.0.max(d.0).clamp(0, w), cut.2.min(d.2).clamp(0, w));
    let (y0, y1) = (cut.1.max(d.1).clamp(0, h), cut.3.min(d.3).clamp(0, h));
    let stride = bmp.width as usize;
    // BGRA in memory.
    let g = [ground[2], ground[1], ground[0]];
    // Only the four corner squares, `r` on a side, hold the curve: every other pixel of the
    // slot is wholly inside ([`rounded_cover`] answers 1 there).
    let ri = r as i32;
    for y in y0..y1 {
        let corner_row = y < d.1.saturating_add(ri) || y >= d.3.saturating_sub(ri);
        for x in x0..x1 {
            let corner = corner_row && (x < d.0.saturating_add(ri) || x >= d.2.saturating_sub(ri));
            if !corner {
                let i = (y as usize * stride + x as usize) * 4;
                let px = &mut bmp.pixels[i..i + 4];
                px[..3].copy_from_slice(&g);
                px[3] = 0;
                continue;
            }
            let cover = rounded_cover(d, r, x, y);
            if cover <= 0.0 {
                continue;
            }
            let i = (y as usize * stride + x as usize) * 4;
            let px = &mut bmp.pixels[i..i + 4];
            if cover >= 1.0 {
                px[..3].copy_from_slice(&g);
                px[3] = 0;
                continue;
            }
            for c in 0..3 {
                let v = f32::from(px[c]) * (1.0 - cover) + f32::from(g[c]) * cover;
                px[c] = v.round().clamp(0.0, 255.0) as u8;
            }
            px[3] = (f32::from(px[3]) * (1.0 - cover)).round() as u8;
        }
    }
}

/// [`paint_slot`] for a slot with corners of `radius` logical px: the ground fills the rounded
/// slot only, and the corners outside the curve keep what was drawn there. Answers the slot in
/// device px and the radius in device px, held to half the slot's shorter side; a radius of 0
/// (or not made of numbers) is [`paint_slot`]'s square slot.
pub(super) fn paint_slot_rounded(
    p: &mut crate::gfx::Painter,
    frame: WideRect,
    slot: crate::gfx::Rect,
    ground: Rgb,
    radius: f32,
) -> Option<(WideRect, u32)> {
    let side = slot.w.min(slot.h) / 2.0;
    let dev = (radius.max(0.0).min(side) * p.scale).floor();
    if !(dev.is_finite() && dev >= 1.0) {
        return paint_slot(p, frame, slot, ground).map(|d| (d, 0));
    }
    let sane = [slot.x, slot.y, slot.w, slot.h]
        .iter()
        .all(|v| v.is_finite())
        && slot.w > 0.0
        && slot.h > 0.0;
    if !sane {
        return None;
    }
    let d = p.dev_rect(slot);
    if d.0 >= d.2 || d.1 >= d.3 {
        return None;
    }
    let half = (i64::from(d.2) - i64::from(d.0)).min(i64::from(d.3) - i64::from(d.1)) / 2;
    let r = (dev as i64).min(half).max(0) as u32;
    let own = p.clip(crate::gfx::Rect::new(-1.0e7, -1.0e7, 2.0e7, 2.0e7));
    let meet = |a: WideRect, b: WideRect| (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    let cut = meet(meet(d, frame), own);
    if cut.0 < cut.2 && cut.1 < cut.3 {
        open_rounded(p.bmp, d, cut, r as f32, ground);
        p.set_layered();
    }
    Some((d, r))
}

/// The device rectangle `r` in logical px at `scale`. The sides are taken as floats: the
/// difference of two `i32` corners can be more than an `i32` holds.
pub(super) fn logical(r: WideRect, scale: f32) -> crate::gfx::Rect {
    crate::gfx::Rect::new(
        r.0 as f32 / scale,
        r.1 as f32 / scale,
        (r.2 as f32 - r.0 as f32) / scale,
        (r.3 as f32 - r.1 as f32) / scale,
    )
}

/// The layers of a window made with `on` ([`Config::layers`](super::Config::layers)): none
/// when it is off, and then no code of the layers runs for the window.
#[cfg(any(windows, target_os = "macos"))]
pub(super) fn for_config(on: bool, software: bool) -> Option<Layers> {
    on.then(|| Layers::new(software))
}

/// Linux: the layers of a window made with `on`, whose content wakes the host with the waker
/// `wake` makes. Nothing is made, the waker included, for a window without layers.
#[cfg(target_os = "linux")]
pub(super) fn for_config_pixels(on: bool, wake: impl FnOnce() -> pixels::Waker) -> Option<Layers> {
    on.then(|| Layers::new(wake()))
}

/// Makes `p`, a painter the host made for a frame or a damaged piece of one, layered
/// ([`Painter::layered`](crate::gfx::Painter::layered)) when its window has layers (`on`:
/// made with [`Config::layers`](super::Config::layers)) and no backdrop key is in force
/// (`keyed`), before the application draws. So every frame and every piece of such a window
/// blends by the one rule, whether or not it places a slot: a shadow redrawn in part by a
/// frame whose damage misses the slot has no seam where the old part meets the new. A window
/// with a backdrop key cannot place a layer ([`LayerError::Backdrop`]) and keeps the painter
/// of a window without layers.
pub(super) fn layer_painter(p: &mut crate::gfx::Painter, on: bool, keyed: bool) {
    if on && !keyed {
        p.set_layered();
    }
}

/// Whether the pixel at device px `(x, y)` of the frame `bmp` shows a layer's content with
/// nothing of the toolkit's over it: it lies in a shown slot and its alpha is still 0, as
/// [`Cx::place_layer`](super::Cx::place_layer) left it. A press there is the content's.
pub(super) fn open_at(bmp: &Bitmap, slots: &Slots, x: i64, y: i64) -> bool {
    let (w, h) = (i64::from(bmp.width), i64::from(bmp.height));
    if x < 0 || y < 0 || x >= w || y >= h || bmp.pixels.len() < (w * h * 4) as usize {
        return false;
    }
    let inside = |s: &&Slot| {
        s.shown.is_some_and(|p| {
            x >= i64::from(p.rect.0)
                && x < i64::from(p.rect.2)
                && y >= i64::from(p.rect.1)
                && y < i64::from(p.rect.3)
        })
    };
    if !slots.slots.iter().any(|s| inside(&s)) {
        return false;
    }
    // Alpha 0: nothing was drawn there since the slot was placed.
    bmp.pixels[((y * w + x) * 4) as usize + 3] == 0
}

/// Whether a press in the window takes the keyboard back from a native child. Without layers
/// (`open` is `None`) it is as it always was: it does when native children are managed. With
/// layers, `open` says whether the press landed on a layer's content with nothing drawn over
/// it ([`open_at`]): such a press is the content's and takes nothing; every other one does.
pub(super) fn press_takes_focus(native_children: bool, open: Option<bool>) -> bool {
    match open {
        None => native_children,
        Some(open) => !open,
    }
}

/// The button of a press the content took, by the number the platform's watch gives it
/// (macOS: 0 left, 1 right, 2 middle, 3 back, 4 forward, as AppKit numbers them); any other
/// number is no button of the toolkit's, and its press is not told.
#[cfg(any(target_os = "macos", test))]
pub(super) fn content_button(n: u8) -> Option<super::Button> {
    use super::Button;
    match n {
        0 => Some(Button::Left),
        1 => Some(Button::Right),
        2 => Some(Button::Middle),
        3 => Some(Button::Back),
        4 => Some(Button::Forward),
        _ => None,
    }
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod tests;
