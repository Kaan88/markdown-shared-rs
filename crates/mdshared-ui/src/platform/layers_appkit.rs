//! macOS: the system side of the host's composition layers ([`host::layers`]), with AppKit
//! views and Core Animation layers inside winit's view. Each layer is two views, added as
//! subviews of winit's view above the layer that shows the window's own pixels (softbuffer's):
//! an outer one that is the host's (its frame, its clip, whether it shows, and who gets a press
//! in it) and an inner one, its only subview, which the application puts its content in (a
//! `WKWebView`, say). Above every layer lies one more Core Animation layer, the front, whose
//! picture is the toolkit's own pixels over the slots (a menu, a shadow, a dialog's scrim).
//!
//! [`host::layers`]: crate::host::layers
//!
//! **Who owns what.** [`Compositor`] owns the outer and inner views, the front layer and the
//! pixels behind it. The host's model (`host/layers.rs`) decides what is placed, written,
//! trimmed and committed and calls in here; nothing here decides anything. The application owns
//! the views it puts in an inner view and must take them out by the time it is told the target
//! is dead.
//!
//! **One change on screen.** Nothing here commits a Core Animation transaction of its own that
//! the frame is not inside: the host opens one [`Transaction`] before a frame's draw and closes
//! it after the layers' work, so the window's own pixels (softbuffer's present, whose own
//! transaction nests inside), the slots' moves and sizes and the front's picture are shown
//! together. That is why a frame at a new size needs no whole-frame front here (the host asks
//! for none on macOS).
//!
//! **Presses.** A view inside a slot would take every press there, also one on a menu the
//! toolkit draws over the page. The outer view therefore answers AppKit's hit test itself:
//! where the front holds a pixel of the toolkit's the press goes on to winit's view (the
//! toolkit's), and elsewhere to the application's content, as AppKit would send it.
//!
//! The front's pixels are kept here, in memory, as the window's size (`Front`): Core
//! Animation's picture of a layer is replaced whole, not written in part. A commit makes one
//! picture of the smallest rectangle that holds every pixel the front has.
//!
//! Deliberately not here: any decision (which pixels, when to commit); the content itself;
//! a graphics device (there is none to hand out: [`Compositor::raw_target`] answers a null
//! device); a lost device (nothing here is ever lost); a second window; other systems.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSResponder, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo, CGImageComponentInfo, CGImagePixelFormatInfo,
};
use objc2_foundation::NSPoint;
use objc2_quartz_core::{CALayer, CATransaction};

/// A device rectangle of the client area: x0, y0, x1, y1, the far edges not included.
pub(crate) type DevRect = (u32, u32, u32, u32);

/// Why a call here did nothing: the text says what was missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Error(String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub(crate) type Result<T> = std::result::Result<T, Error>;

/// The error of a call made with no compositor.
pub(crate) fn no_device() -> Error {
    Error(String::from("no compositor"))
}

/// An error for the runner's tests, which make calls fail on purpose.
#[cfg(test)]
pub(crate) fn failure() -> Error {
    Error(String::from("failed on purpose"))
}

/// Where the layers' outer views lie on the axis toward the viewer: above the layer that shows
/// the window's own pixels (softbuffer's sublayer of winit's view, at 0), whatever order AppKit
/// keeps the sublayers in.
const CONTENT_Z: f64 = 1.0;
/// The front's place on that axis: above every layer.
const FRONT_Z: f64 = 2.0;

/// A Core Animation transaction with its implicit animations off, committed when dropped.
/// Transactions nest: one opened inside another is shown when the outermost is committed. The
/// host holds one round a frame with layers, so the window's pixels and the layers' changes
/// are one change on screen.
pub(crate) struct Transaction(());

impl Transaction {
    pub(crate) fn begin() -> Transaction {
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        Transaction(())
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        CATransaction::commit();
    }
}

/// The front's pixels: premultiplied `0xAARRGGBB`, rows of the window's width in device px.
#[derive(Debug, Default)]
pub(crate) struct Front {
    size: (u32, u32),
    px: Vec<u32>,
    /// The smallest rectangle outside which every pixel is transparent (`None`: all are).
    extent: Option<DevRect>,
    /// Changed since the last picture was made.
    dirty: bool,
    /// Device px per point, as at the last commit.
    scale: f64,
}

fn meet(a: DevRect, b: DevRect) -> Option<DevRect> {
    let r = (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3));
    (r.0 < r.2 && r.1 < r.3).then_some(r)
}

fn join(a: Option<DevRect>, b: DevRect) -> DevRect {
    match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
    }
}

impl Front {
    /// Makes the front `size` device px (each side at least 1). What it held inside the new
    /// size is kept; the rest is gone.
    pub(crate) fn resize(&mut self, size: (u32, u32)) {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.size {
            return;
        }
        let mut px = vec![0u32; size.0 as usize * size.1 as usize];
        let extent = self.extent.and_then(|e| meet(e, (0, 0, size.0, size.1)));
        if let Some(e) = extent {
            let (old_w, new_w) = (self.size.0 as usize, size.0 as usize);
            let (x0, x1) = (e.0 as usize, e.2 as usize);
            for y in e.1 as usize..e.3 as usize {
                px[y * new_w + x0..y * new_w + x1]
                    .copy_from_slice(&self.px[y * old_w + x0..y * old_w + x1]);
            }
        }
        self.px = px;
        self.size = size;
        self.extent = extent;
        self.dirty = true;
    }

    /// Writes `rows` (rows of `stride` pixels, the first at the rectangle's top-left corner)
    /// into the rectangle `r`. A rectangle with no area or one that reaches outside the front,
    /// or too few pixels, writes nothing.
    pub(crate) fn write(&mut self, r: DevRect, rows: &[u32], stride: usize) {
        if !(r.0 < r.2 && r.1 < r.3 && r.2 <= self.size.0 && r.3 <= self.size.1) {
            return;
        }
        let (w, h) = ((r.2 - r.0) as usize, (r.3 - r.1) as usize);
        if stride < w || rows.len() < stride * (h - 1) + w {
            return;
        }
        let full = self.size.0 as usize;
        for y in 0..h {
            let at = (r.1 as usize + y) * full + r.0 as usize;
            self.px[at..at + w].copy_from_slice(&rows[y * stride..y * stride + w]);
        }
        self.extent = Some(join(self.extent, r));
        self.dirty = true;
    }

    /// Every pixel outside `keep` turns transparent.
    pub(crate) fn trim(&mut self, keep: &[DevRect]) {
        let Some(e) = self.extent else {
            return;
        };
        let full = self.size.0 as usize;
        let mut spans: Vec<(u32, u32)> = Vec::with_capacity(keep.len());
        let mut extent = None;
        for y in e.1..e.3 {
            spans.clear();
            spans.extend(
                keep.iter()
                    .filter(|k| k.1 <= y && y < k.3)
                    .map(|k| (k.0.max(e.0), k.2.min(e.2)))
                    .filter(|s| s.0 < s.1),
            );
            spans.sort_unstable();
            let row = &mut self.px[y as usize * full..(y as usize + 1) * full];
            let mut x = e.0;
            for &(a, b) in &spans {
                if a > x {
                    row[x as usize..a as usize].fill(0);
                }
                x = x.max(b);
            }
            if x < e.2 {
                row[x as usize..e.2 as usize].fill(0);
            }
        }
        for &k in keep {
            if let Some(k) = meet(k, e) {
                extent = Some(join(extent, k));
            }
        }
        self.extent = extent;
        self.dirty = true;
    }

    /// The alpha of the pixel at device px `(x, y)`: 0 outside the front.
    pub(crate) fn alpha(&self, x: f64, y: f64) -> u8 {
        if !(x >= 0.0 && y >= 0.0 && x < f64::from(self.size.0) && y < f64::from(self.size.1)) {
            return 0;
        }
        let i = y as usize * self.size.0 as usize + x as usize;
        self.px.get(i).map_or(0, |p| (p >> 24) as u8)
    }

    /// What a commit has to show: `None` when nothing changed since the last picture was
    /// shown, `Some(None)` when every pixel is transparent (show nothing), and otherwise the
    /// extent's pixels. The front stays changed until [`shown`](Self::shown) is called, so a
    /// commit that fails before it shows its picture leaves the work to the next one.
    fn pending(&self) -> Option<Option<(DevRect, Box<[u32]>)>> {
        self.dirty.then(|| self.extent_pixels())
    }

    /// The picture [`pending`](Self::pending) answered is on screen: the front is as shown.
    fn shown(&mut self) {
        self.dirty = false;
    }

    /// The pixels of the extent, rows of its width: what one picture shows, and where.
    fn extent_pixels(&self) -> Option<(DevRect, Box<[u32]>)> {
        let e = self.extent?;
        let full = self.size.0 as usize;
        let mut out = Vec::with_capacity((e.2 - e.0) as usize * (e.3 - e.1) as usize);
        for y in e.1 as usize..e.3 as usize {
            out.extend_from_slice(&self.px[y * full + e.0 as usize..y * full + e.2 as usize]);
        }
        Some((e, out.into_boxed_slice()))
    }
}

/// Core Graphics' release of a picture's pixels: the box [`picture`] gave away.
unsafe extern "C-unwind" fn release(_info: *mut c_void, data: NonNull<c_void>, size: usize) {
    let slice = std::ptr::slice_from_raw_parts_mut(data.cast::<u32>().as_ptr(), size / 4);
    // SAFETY: `data` and `size` are those of the box `picture` turned into a raw pointer, and
    // Core Graphics calls this once, when the provider is done with them.
    drop(unsafe { Box::from_raw(slice) });
}

/// A picture of `px` (premultiplied `0xAARRGGBB`, rows of `w`) in the device's RGB space, as
/// softbuffer makes the window's own.
fn picture(
    space: &CGColorSpace,
    w: usize,
    h: usize,
    px: Box<[u32]>,
) -> Option<CFRetained<CGImage>> {
    let len = px.len() * 4;
    if w == 0 || h == 0 || px.len() < w * h {
        return None;
    }
    let data = Box::into_raw(px).cast::<c_void>();
    // SAFETY: `data` points at `len` live bytes that only the provider owns from here on; it
    // gives them back through `release`. No info pointer is used.
    let provider =
        unsafe { CGDataProvider::with_data(std::ptr::null_mut(), data, len, Some(release)) }?;
    let info = CGBitmapInfo(
        CGImageAlphaInfo::PremultipliedFirst.0
            | CGImageComponentInfo::Integer.0
            | CGImageByteOrderInfo::Order32Little.0
            | CGImagePixelFormatInfo::Packed.0,
    );
    // SAFETY: the provider holds `w * h` pixels of four bytes in rows of `w * 4` bytes, the
    // layout given; no decode array is passed.
    unsafe {
        CGImage::new(
            w,
            h,
            8,
            32,
            w * 4,
            Some(space),
            info,
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

/// The device rectangle `r` as a frame in `parent`'s coordinates (points), whichever way up
/// they run.
fn frame_of(r: (i32, i32, i32, i32), scale: f64, parent: &NSView) -> CGRect {
    let s = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let (x, top) = (f64::from(r.0) / s, f64::from(r.1) / s);
    let (w, h) = (
        (f64::from(r.2) - f64::from(r.0)) / s,
        (f64::from(r.3) - f64::from(r.1)) / s,
    );
    let y = if parent.isFlipped() {
        top
    } else {
        parent.bounds().size.height - top - h
    };
    CGRect::new(CGPoint::new(x, y), CGSize::new(w, h))
}

/// The pixels of the rectangle `r` of a bitmap (BGRA bytes, rows of `stride` pixels), as
/// premultiplied `0xAARRGGBB` words in rows of `stride`: from the rectangle's first pixel to
/// its last and no further, so a small rectangle of a large bitmap copies only its own rows.
/// `None` for a rectangle with no area, one wider than a row, or one that reaches past the
/// bytes.
fn rect_words(bytes: &[u8], r: DevRect, stride: usize) -> Option<Vec<u32>> {
    let (words, _) = bytes.as_chunks::<4>();
    if !(r.0 < r.2 && r.1 < r.3) || r.2 as usize > stride {
        return None;
    }
    let (w, h) = ((r.2 - r.0) as usize, (r.3 - r.1) as usize);
    let first = (r.1 as usize)
        .checked_mul(stride)?
        .checked_add(r.0 as usize)?;
    let end = stride
        .checked_mul(h - 1)?
        .checked_add(w)?
        .checked_add(first)?;
    let rows = words.get(first..end)?;
    Some(rows.iter().map(|b| u32::from_le_bytes(*b)).collect())
}

/// The scale of the window `view` is in: device px per point, 1 when it has none.
fn scale_of(view: &NSView) -> f64 {
    view.window().map_or(1.0, |w| w.backingScaleFactor())
}

define_class!(
    // SAFETY: an NSView subclass used on the main thread only. It overrides `isFlipped` and
    // `hitTest:` with the signatures AppKit declares, and its ivars are Rust state only.
    #[unsafe(super(NSView, NSResponder, objc2_foundation::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MdsharedLayerSlot"]
    #[ivars = Rc<RefCell<Front>>]
    struct Slot;

    impl Slot {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, point: NSPoint) -> Option<Retained<NSView>> {
            if self.toolkit_at(point) {
                // The toolkit drew over the content here: the press is winit's view's.
                None
            } else {
                // SAFETY: NSView's own `hitTest:`, with the point AppKit gave.
                unsafe { msg_send![super(self), hitTest: point] }
            }
        }
    }
);

impl Slot {
    fn new(mtm: MainThreadMarker, front: Rc<RefCell<Front>>) -> Retained<Slot> {
        let this = Slot::alloc(mtm).set_ivars(front);
        // SAFETY: NSView's designated initializer, on a freshly allocated object.
        unsafe { msg_send![super(this), initWithFrame: CGRect::ZERO] }
    }

    /// Whether `point` (in the superview's coordinates) lies in this slot over a pixel the
    /// toolkit drew there.
    fn toolkit_at(&self, point: NSPoint) -> bool {
        let frame = self.frame();
        let inside = point.x >= frame.origin.x
            && point.y >= frame.origin.y
            && point.x < frame.origin.x + frame.size.width
            && point.y < frame.origin.y + frame.size.height;
        if !inside || self.isHidden() {
            return false;
        }
        // SAFETY: AppKit's superview, read on the main thread, is a live NSView or none.
        let Some(parent) = (unsafe { self.superview() }) else {
            return false;
        };
        let top = if parent.isFlipped() {
            point.y
        } else {
            parent.bounds().size.height - point.y
        };
        let Ok(front) = self.ivars().try_borrow() else {
            return false;
        };
        let s = front.scale;
        front.alpha((point.x * s).floor(), (top * s).floor()) != 0
    }
}

/// The two views of one layer: `outer` is the host's (its frame, its clip, whether it shows,
/// who gets a press) and `inner`, its only subview, is what the application puts content in,
/// so that nothing the application sets on `inner` moves the layer. Dropped, the outer view
/// leaves the window.
pub(crate) struct Visuals {
    outer: Retained<Slot>,
    inner: Retained<NSView>,
}

impl Visuals {
    /// The inner view, when `ptr` is it.
    pub(crate) fn target_if(&self, ptr: *const c_void) -> Option<Retained<NSView>> {
        std::ptr::eq(Retained::as_ptr(&self.inner).cast(), ptr).then(|| self.inner.clone())
    }
}

impl Drop for Visuals {
    fn drop(&mut self) {
        self.outer.removeFromSuperview();
    }
}

/// What a layer's target points at, held after the compositor that made it is gone: the
/// pointer an application was handed stays that of a live view for as long as this is kept.
/// The view is no longer in the window.
pub(crate) struct Kept {
    _inner: Retained<NSView>,
}

/// The front layer, its pixels, and winit's view that everything lies in.
pub(crate) struct Compositor {
    parent: Retained<NSView>,
    image: Retained<CALayer>,
    front: Rc<RefCell<Front>>,
    space: CFRetained<CGColorSpace>,
    /// Mouse moves for winit's view while the content holds the keyboard.
    tracking: Retained<NSTrackingArea>,
}

fn err(why: &str) -> Error {
    Error(String::from(why))
}

impl Compositor {
    /// Puts the front layer on `view`, winit's live NSView (as a pointer), with a front of
    /// `size` device px. `_warp` means nothing here: there is no device. Nothing is shown yet.
    pub(crate) fn new(view: isize, size: (u32, u32), _warp: bool) -> Result<Compositor> {
        MainThreadMarker::new().ok_or_else(|| err("layers are made on the main thread"))?;
        let ptr = view as *mut NSView;
        // SAFETY: the host passes the pointer of winit's view for its own live window, on the
        // main thread; a null one is refused by `retain`.
        let parent = unsafe { Retained::retain(ptr) }.ok_or_else(|| err("no view"))?;
        parent.setWantsLayer(true);
        let root = parent.layer().ok_or_else(|| err("the view has no layer"))?;
        let space = CGColorSpace::new_device_rgb().ok_or_else(|| err("no colour space"))?;
        let image = CALayer::new();
        let mut front = Front::default();
        front.resize(size);
        front.scale = scale_of(&parent);
        front.dirty = false;
        {
            let _t = Transaction::begin();
            image.setAnchorPoint(CGPoint::new(0.0, 0.0));
            image.setZPosition(FRONT_Z);
            image.setHidden(true);
            root.addSublayer(&image);
        }
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::ActiveInKeyWindow
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: winit's view handles the tracking area's `mouseMoved:`, on the main thread;
        // no user info is passed.
        let tracking = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                parent.bounds(),
                options,
                Some(&parent),
                None,
            )
        };
        parent.addTrackingArea(&tracking);
        Ok(Compositor {
            parent,
            image,
            front: Rc::new(RefCell::new(front)),
            space,
            tracking,
        })
    }

    /// Never: there is no device to lose.
    pub(crate) fn warp(&self) -> bool {
        false
    }

    /// Never lost.
    pub(crate) fn lost(&self) -> bool {
        false
    }

    /// A new layer: its two views, above every layer made before, not shown until placed.
    pub(crate) fn add(&self) -> Result<Visuals> {
        let mtm = MainThreadMarker::new().ok_or_else(|| err("not on the main thread"))?;
        let outer = Slot::new(mtm, self.front.clone());
        outer.setWantsLayer(true);
        outer.setClipsToBounds(true);
        outer.setHidden(true);
        if let Some(layer) = outer.layer() {
            layer.setMasksToBounds(true);
            layer.setZPosition(CONTENT_Z);
        }
        let inner = NSView::initWithFrame(NSView::alloc(mtm), outer.bounds());
        inner.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        outer.addSubview(&inner);
        self.parent.addSubview(&outer);
        Ok(Visuals { outer, inner })
    }

    /// Takes a layer's views out of the window.
    pub(crate) fn remove(&self, v: &Visuals) -> Result<()> {
        v.outer.removeFromSuperview();
        Ok(())
    }

    /// Shows a layer in the device rectangle `to` of the client area (its content cut to it),
    /// or hides it (`None`).
    pub(crate) fn place(&self, v: &Visuals, to: Option<(i32, i32, i32, i32)>) -> Result<()> {
        let Some(r) = to else {
            v.outer.setHidden(true);
            return Ok(());
        };
        v.outer
            .setFrame(frame_of(r, scale_of(&self.parent), &self.parent));
        v.outer.setHidden(false);
        Ok(())
    }

    /// The layer's inner view (`NSView*`), not retained for the caller, and a null device.
    pub(crate) fn raw_target(&self, v: &Visuals) -> (*mut c_void, *mut c_void) {
        (
            Retained::as_ptr(&v.inner).cast_mut().cast(),
            std::ptr::null_mut(),
        )
    }

    /// A reference of its own to the view [`raw_target`](Self::raw_target) points at.
    pub(crate) fn keep(&self, v: &Visuals) -> Kept {
        Kept {
            _inner: v.inner.clone(),
        }
    }

    /// Makes the front `size` device px.
    pub(crate) fn resize_front(&mut self, size: (u32, u32)) -> Result<()> {
        self.front.borrow_mut().resize(size);
        Ok(())
    }

    /// Writes premultiplied pixels (rows of the rectangle's width) into `r` of the front.
    pub(crate) fn upload(&self, r: DevRect, pixels: &[u32]) -> Result<()> {
        let w = r.2.saturating_sub(r.0) as usize;
        self.front.borrow_mut().write(r, pixels, w);
        Ok(())
    }

    /// As [`upload`](Self::upload), from a whole bitmap's BGRA bytes in rows of `stride`
    /// pixels: the rectangle `r` of it goes to the same rectangle of the front.
    pub(crate) fn upload_bytes(&self, r: DevRect, bytes: &[u8], stride: u32) -> Result<()> {
        let stride = stride as usize;
        if let Some(px) = rect_words(bytes, r, stride) {
            self.front.borrow_mut().write(r, &px, stride);
        }
        Ok(())
    }

    /// Every pixel of the front outside `keep` turns transparent.
    pub(crate) fn trim(&self, keep: &[DevRect]) -> Result<()> {
        self.front.borrow_mut().trim(keep);
        Ok(())
    }

    /// Shows the front's pixels as they now are: one picture of their extent, or nothing. The
    /// front stays marked as changed until a picture of it is shown, so a commit that fails
    /// (no picture could be made) is tried again by the next one.
    pub(crate) fn commit(&self) -> Result<()> {
        let scale = scale_of(&self.parent);
        let shown = {
            let mut front = self.front.borrow_mut();
            front.scale = scale;
            let Some(shown) = front.pending() else {
                return Ok(());
            };
            shown
        };
        let _t = Transaction::begin();
        match shown {
            None => {
                self.image.setHidden(true);
                // SAFETY: no contents is a valid value of `contents`.
                unsafe { self.image.setContents(None) };
            }
            Some((e, px)) => {
                let (w, h) = ((e.2 - e.0) as usize, (e.3 - e.1) as usize);
                let image = picture(&self.space, w, h, px).ok_or_else(|| err("no picture"))?;
                let r = (e.0 as i32, e.1 as i32, e.2 as i32, e.3 as i32);
                self.image.setFrame(frame_of(r, scale, &self.parent));
                self.image.setContentsScale(scale);
                // SAFETY: a CGImage is a valid value of `contents`.
                unsafe { self.image.setContents(Some(image.as_ref())) };
                self.image.setHidden(false);
            }
        }
        self.front.borrow_mut().shown();
        Ok(())
    }
}

impl Drop for Compositor {
    fn drop(&mut self) {
        let _t = Transaction::begin();
        self.image.removeFromSuperlayer();
        self.parent.removeTrackingArea(&self.tracking);
    }
}

/// A press on a layer's open content, seen before AppKit sends it to the content: which
/// layer (its target view's address), where (logical px from the top-left of winit's view)
/// and which button (0 left, 1 right, 2 middle, 3 back, 4 forward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ContentPress {
    pub(crate) target: usize,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) button: u8,
}

/// The slot view under `point` (winit's view's coordinates), the topmost shown one.
fn slot_at(parent: &NSView, point: NSPoint) -> Option<Retained<Slot>> {
    parent.subviews().to_vec().into_iter().rev().find_map(|v| {
        let slot = v.downcast::<Slot>().ok()?;
        let f = slot.frame();
        let inside = point.x >= f.origin.x
            && point.y >= f.origin.y
            && point.x < f.origin.x + f.size.width
            && point.y < f.origin.y + f.size.height;
        (inside && !slot.isHidden()).then_some(slot)
    })
}

/// The target view of the slot `view` lies in (the slot's subview `view` is in), if any.
fn target_of(view: &NSView) -> Option<Retained<NSView>> {
    let mut v = objc2::Message::retain(view);
    loop {
        // SAFETY: AppKit's superview, read on the main thread, is a live NSView or none.
        let up = unsafe { v.superview() }?;
        if up.downcast_ref::<Slot>().is_some() {
            return Some(v);
        }
        v = up;
    }
}

/// Sends `away` (a mouse move far outside every view) to whatever hears `view`'s mouse moves:
/// the owner of each of its tracking areas that asks for moves and handles `mouseMoved:` itself.
/// WebKit's `WKWebView` takes its moves this way, through an owner object of its own, so its
/// page's pointer leaves. An owner that only has `NSResponder`'s or `NSView`'s `mouseMoved:`
/// (a plain view) is not sent it: that hands the event up the responder chain, through the
/// slot to winit's view, which would tell the application of a pointer far outside the window.
fn send_leave(view: &NSView, away: &objc2_app_kit::NSEvent) {
    for area in view.trackingAreas().iter() {
        if !area.options().contains(NSTrackingAreaOptions::MouseMoved) {
            continue;
        }
        let Some(owner) = area.owner() else {
            continue;
        };
        if class_moves_itself(owner.class()) {
            // SAFETY: `mouseMoved:` takes one NSEvent and returns nothing, and the owner's
            // class implements it (checked above); this runs on the main thread, in AppKit's
            // event monitor.
            let () = unsafe { msg_send![&*owner, mouseMoved: away] };
        }
    }
}

/// Whether objects of `class` handle `mouseMoved:` themselves, with a method that is neither
/// `NSResponder`'s nor `NSView`'s (those hand the event up the responder chain).
fn class_moves_itself(class: &objc2::runtime::AnyClass) -> bool {
    let sel = objc2::sel!(mouseMoved:);
    let imp = |class: &objc2::runtime::AnyClass| {
        class
            .instance_method(sel)
            .map(|m| m.implementation() as usize)
    };
    let own = imp(class);
    own.is_some()
        && own != imp(<NSResponder as objc2::ClassType>::class())
        && own != imp(<NSView as objc2::ClassType>::class())
}

/// The input of a window's slots, watched with a local event monitor of the application
/// (AppKit calls it with each mouse event before it sends the event on):
///
/// - a press that AppKit's hit test sends into a layer's content is told to `press` (the event
///   still goes to the content), so the toolkit hears of it;
/// - a mouse move over a pixel the toolkit drew over a slot goes to winit's view and not to
///   the content, so the page under a menu neither hovers nor sets the cursor; when the pointer
///   comes onto such a pixel from the content, whatever hears the moves of each view the
///   application put in the slot's target (its tracking areas' owners, see [`send_leave`]) is
///   sent one move far outside it (it leaves), and winit's view's cursor is put back. WebKit ignores a move outside a web view that holds
///   the keyboard, so a page with the keyboard keeps its hover until the pointer is back on it.
///
/// Kept by the host for its window while it has layers; dropped, the monitor is removed.
pub(crate) struct SlotInput {
    monitor: Retained<objc2::runtime::AnyObject>,
}

impl SlotInput {
    /// Watches the window whose winit view is `view` (as a pointer, as for [`Compositor::new`]).
    pub(crate) fn new(view: isize, press: impl Fn(ContentPress) + 'static) -> Option<SlotInput> {
        use objc2_app_kit::{NSEvent, NSEventMask, NSEventType};
        MainThreadMarker::new()?;
        // SAFETY: the host passes the pointer of winit's view for its own live window, on the
        // main thread; a null one is refused by `retain`.
        let parent = unsafe { Retained::retain(view as *mut NSView) }?;
        let parent = objc2::rc::Weak::new(&*parent);
        let covered = std::cell::Cell::new(false);
        let block = block2::RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // SAFETY: AppKit hands the monitor a live event for the length of the call.
            let ev = unsafe { event.as_ref() };
            let pass = event.as_ptr();
            // AppKit calls a local monitor on the main thread; anything else is let through.
            if MainThreadMarker::new().is_none() {
                return pass;
            }
            let Some(parent) = parent.load() else {
                return pass;
            };
            let Some(window) = parent.window() else {
                return pass;
            };
            if ev.windowNumber() != window.windowNumber() {
                return pass;
            }
            let at = parent.convertPoint_fromView(ev.locationInWindow(), None);
            let kind = ev.r#type();
            if kind == NSEventType::MouseMoved {
                let slot = slot_at(&parent, at);
                let over = slot.as_ref().is_some_and(|s| s.toolkit_at(at));
                let was = covered.replace(over);
                if !over {
                    return pass;
                }
                if !was && let Some(slot) = slot {
                    // From the content onto the toolkit's pixels: the content's pointer
                    // leaves it, and winit's view's cursor comes back.
                    let away = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                        NSEventType::MouseMoved,
                        NSPoint::new(-1.0e5, -1.0e5),
                        ev.modifierFlags(),
                        ev.timestamp(),
                        ev.windowNumber(),
                        None,
                        0,
                        0,
                        0.0,
                    );
                    if let Some(away) = away {
                        for target in slot.subviews().iter() {
                            for content in target.subviews().iter() {
                                send_leave(&content, &away);
                            }
                        }
                    }
                    window.invalidateCursorRectsForView(&parent);
                }
                parent.mouseMoved(ev);
                return std::ptr::null_mut();
            }
            let button = match kind {
                NSEventType::LeftMouseDown => 0,
                NSEventType::RightMouseDown => 1,
                NSEventType::OtherMouseDown => match ev.buttonNumber() {
                    2 => 2,
                    3 => 3,
                    4 => 4,
                    _ => return pass,
                },
                _ => return pass,
            };
            // Where AppKit will send the press: its hit test takes a point in the superview.
            // SAFETY: AppKit's superview, read on the main thread, is a live NSView or none.
            let point = match unsafe { parent.superview() } {
                Some(up) => up.convertPoint_fromView(ev.locationInWindow(), None),
                None => at,
            };
            let Some(hit) = parent.hitTest(point) else {
                return pass;
            };
            if std::ptr::eq(&*hit, &*parent) {
                return pass;
            }
            if let Some(target) = target_of(&hit) {
                let y = if parent.isFlipped() {
                    at.y
                } else {
                    parent.bounds().size.height - at.y
                };
                press(ContentPress {
                    target: Retained::as_ptr(&target) as usize,
                    x: at.x,
                    y,
                    button,
                });
            }
            pass
        });
        let mask = NSEventMask::MouseMoved
            | NSEventMask::LeftMouseDown
            | NSEventMask::RightMouseDown
            | NSEventMask::OtherMouseDown;
        // SAFETY: AppKit copies the block, which returns the event it was given or null (to
        // drop it), as a local monitor must. It is removed in `drop`.
        let monitor =
            unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(mask, &block) }?;
        Some(SlotInput { monitor })
    }
}

impl Drop for SlotInput {
    fn drop(&mut self) {
        // SAFETY: the monitor this value added, removed once.
        unsafe { objc2_app_kit::NSEvent::removeMonitor(&self.monitor) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(w: u32, h: u32) -> Front {
        let mut f = Front::default();
        f.resize((w, h));
        f
    }

    #[test]
    fn a_written_block_lands_where_it_was_asked_and_widens_the_extent() {
        let mut f = front(10, 8);
        f.write((2, 3, 4, 5), &[1, 2, 3, 4], 2);
        assert_eq!(f.extent, Some((2, 3, 4, 5)));
        assert_eq!(f.px[3 * 10 + 2..3 * 10 + 4], [1, 2]);
        assert_eq!(f.px[4 * 10 + 2..4 * 10 + 4], [3, 4]);
        f.write((7, 0, 8, 1), &[9], 1);
        assert_eq!(f.extent, Some((2, 0, 8, 5)));
        // Outside the front, too few pixels, or no area: nothing.
        f.dirty = false;
        f.write((9, 7, 11, 8), &[5, 5], 2);
        f.write((0, 0, 2, 2), &[5, 5, 5], 2);
        f.write((3, 3, 3, 4), &[], 0);
        assert!(!f.dirty);
    }

    #[test]
    fn a_trim_keeps_the_pixels_inside_the_kept_rectangles_and_clears_the_rest() {
        let mut f = front(12, 6);
        let all = vec![0xff00_0000u32; 12 * 6];
        f.write((0, 0, 12, 6), &all, 12);
        f.trim(&[(1, 1, 4, 3), (3, 2, 6, 5)]);
        for y in 0..6u32 {
            for x in 0..12u32 {
                let kept = (1..4).contains(&x) && (1..3).contains(&y)
                    || (3..6).contains(&x) && (2..5).contains(&y);
                assert_eq!(f.alpha(f64::from(x), f64::from(y)) != 0, kept, "{x},{y}");
            }
        }
        assert_eq!(f.extent, Some((1, 1, 6, 5)));
        f.trim(&[]);
        assert_eq!(f.extent, None);
        assert!(f.px.iter().all(|&p| p == 0));
    }

    #[test]
    fn a_resize_keeps_what_lies_inside_the_new_size() {
        let mut f = front(8, 8);
        f.write((5, 5, 7, 7), &[0xff00_0001; 4], 2);
        f.resize((6, 10));
        assert_eq!(f.extent, Some((5, 5, 6, 7)));
        assert_eq!(f.alpha(5.0, 6.0), 0xff);
        assert_eq!(f.alpha(6.0, 6.0), 0);
        f.resize((4, 4));
        assert_eq!(f.extent, None);
        // A size of nothing is held to one pixel.
        f.resize((0, 0));
        assert_eq!(f.size, (1, 1));
    }

    #[test]
    fn the_alpha_outside_the_front_or_of_nonsense_is_nothing() {
        let f = front(4, 4);
        for (x, y) in [
            (-1.0, 0.0),
            (4.0, 0.0),
            (0.0, 4.0),
            (f64::NAN, 0.0),
            (f64::INFINITY, 1.0),
        ] {
            assert_eq!(f.alpha(x, y), 0);
        }
    }

    #[test]
    fn a_change_stays_to_be_shown_until_a_picture_of_it_is_shown() {
        let mut f = front(4, 4);
        f.dirty = false;
        assert!(f.pending().is_none());
        f.write((1, 1, 2, 2), &[7], 1);
        // A commit that fails reads what to show but never calls `shown`: the next one has
        // the same work.
        let first = f.pending().expect("a change");
        assert_eq!(first, Some(((1, 1, 2, 2), vec![7].into_boxed_slice())));
        assert_eq!(f.pending(), Some(first));
        f.shown();
        assert!(f.pending().is_none());
        // A trim to nothing is a change too: an empty picture.
        f.trim(&[]);
        assert_eq!(f.pending(), Some(None));
        f.shown();
        assert!(f.pending().is_none());
    }

    #[test]
    fn a_rectangle_s_words_are_its_rows_from_its_first_pixel_to_its_last() {
        // A 4 by 3 bitmap whose every pixel's bytes are its index.
        let bytes: Vec<u8> = (0..12u8).flat_map(|i| [i, 0, 0, 0]).collect();
        let px = rect_words(&bytes, (1, 1, 3, 3), 4).expect("inside");
        // Rows of the stride, from (1, 1) to (2, 2): no more than the rectangle reaches.
        assert_eq!(px, [5, 6, 7, 8, 9, 10]);
        let mut f = front(4, 3);
        f.write((1, 1, 3, 3), &px, 4);
        assert_eq!(
            f.extent_pixels().expect("written").1.as_ref(),
            &[5, 6, 9, 10]
        );
        // The last pixel of the bitmap is reached and not passed.
        assert_eq!(rect_words(&bytes, (3, 2, 4, 3), 4), Some(vec![11]));
        // No area, wider than a row, past the bytes, a stride of nothing: none.
        for (r, stride) in [
            ((1, 1, 1, 3), 4),
            ((2, 2, 1, 3), 4),
            ((0, 0, 5, 1), 4),
            ((0, 2, 4, 4), 4),
            ((0, 0, 1, 1), 0),
            ((0, u32::MAX - 1, 1, u32::MAX), 4),
        ] {
            assert_eq!(rect_words(&bytes, r, stride), None, "{r:?} {stride}");
        }
    }

    define_class!(
        // SAFETY: an NSObject subclass with one method of the signature AppKit declares for
        // `mouseMoved:`, and no ivars.
        #[unsafe(super(objc2_foundation::NSObject))]
        #[name = "MdsharedTestMover"]
        struct Mover;

        impl Mover {
            #[unsafe(method(mouseMoved:))]
            fn mouse_moved(&self, _event: &objc2_app_kit::NSEvent) {}
        }
    );

    #[test]
    fn views_hand_moves_up_the_chain_and_only_a_class_with_its_own_handler_takes_them() {
        use objc2::ClassType;
        // A web view takes its moves through its tracking area's owner, not itself.
        assert!(!class_moves_itself(objc2_web_kit::WKWebView::class()));
        assert!(!class_moves_itself(NSView::class()));
        assert!(!class_moves_itself(NSResponder::class()));
        // The slot answers the hit test, not moves: a move given it would go up to winit's view.
        assert!(!class_moves_itself(Slot::class()));
        // A class with no `mouseMoved:` at all, and one with a handler of its own.
        assert!(!class_moves_itself(objc2_foundation::NSObject::class()));
        assert!(class_moves_itself(Mover::class()));
    }

    #[test]
    fn the_extent_s_pixels_are_its_rows_only() {
        let mut f = front(5, 4);
        f.write((1, 1, 3, 3), &[1, 2, 3, 4], 2);
        let (e, px) = f.extent_pixels().expect("an extent");
        assert_eq!(e, (1, 1, 3, 3));
        assert_eq!(&*px, &[1, 2, 3, 4]);
        assert!(front(3, 3).extent_pixels().is_none());
    }
}
