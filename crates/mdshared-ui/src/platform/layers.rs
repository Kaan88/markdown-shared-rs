//! Windows: the system side of the host's composition layers ([`host::layers`]). One Direct3D 11
//! device (hardware, or the software rasterizer WARP when hardware fails or is not wanted), one
//! DirectComposition desktop device made from it, and two composition targets on the host's
//! window: one below the window's child windows, whose visuals show the application's content
//! above the pixels the window itself presents, and one above everything, whose only visual
//! shows the front surface (the toolkit's own pixels that lie over a layer).
//!
//! [`host::layers`]: crate::host::layers
//!
//! **Who owns what.** [`Compositor`] owns the devices, the targets, the front surface and every
//! layer's two visuals. The host's model (`host/layers.rs`) decides what is placed, uploaded,
//! trimmed and committed and calls in here; nothing here decides anything. The application owns
//! what it attaches to a layer's inner visual (through the raw pointers of
//! [`Compositor::raw_target`]) and must let go of it before the visual is released.
//!
//! The two system libraries (d3d11.dll, dcomp.dll) are loaded by name when the first compositor
//! is made, not linked into the application: a program built with the feature whose window
//! never makes the devices (no layer made, no rebuild asked for) does not load them, and its
//! import table is what it was.
//!
//! Every call answers the system's own error. A failure that means the device is gone
//! ([`Compositor::lost`] turns true) is the host's cue to drop this compositor and make another.
//!
//! Deliberately not here: any decision (which pixels, when to commit); the content itself (a web
//! view, a swap chain: the application's); a second window; other systems.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Foundation::{E_NOINTERFACE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device,
    ID3D11DeviceContext, ID3D11Resource,
};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BORDER_MODE_HARD, DCOMPOSITION_BORDER_MODE_INHERIT, IDCompositionDesktopDevice,
    IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual2, IDCompositionVisual3,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
pub(crate) use windows::core::{Error, Result};
use windows::core::{GUID, HRESULT, Interface};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

/// A device rectangle of the client area: x0, y0, x1, y1, the far edges not included.
pub(crate) type DevRect = (u32, u32, u32, u32);

/// The error of a call made with no compositor.
pub(crate) fn no_device() -> Error {
    Error::empty()
}

/// An error for the runner's tests, which make calls fail on purpose.
#[cfg(test)]
pub(crate) fn failure() -> Error {
    Error::from(windows::Win32::Foundation::E_FAIL)
}

fn rect(r: DevRect) -> RECT {
    RECT {
        left: r.0 as i32,
        top: r.1 as i32,
        right: r.2 as i32,
        bottom: r.3 as i32,
    }
}

/// The two visuals of one layer: `outer` is the host's (its offset, its clip, whether it shows)
/// and `inner`, its only child, is what the application attaches content to, so that nothing
/// the application or its content sets on `inner` moves the layer.
pub(crate) struct Visuals {
    outer: IDCompositionVisual2,
    inner: IDCompositionVisual2,
    /// The outer visual's clip has radii and a hard border ([`Compositor::round`]), to be
    /// undone when the slot is placed square again.
    rounded: std::cell::Cell<bool>,
}

/// What a layer's target points at ([`Compositor::raw_target`]), held after the compositor
/// that made it is gone: the pointers an application was handed stay those of live objects for
/// as long as this is kept. Nothing is shown through it.
pub(crate) struct Kept {
    _inner: IDCompositionVisual2,
    _d3d: ID3D11Device,
}

/// The devices, the two targets on the window and the front surface.
pub(crate) struct Compositor {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    warp: bool,
    dcomp: IDCompositionDesktopDevice,
    /// Held so the targets stay on the window; never read.
    _targets: [IDCompositionTarget; 2],
    /// The root of the target below the child windows: the layers' outer visuals are its
    /// children, in the order the layers were made (a later one above an earlier one).
    content_root: IDCompositionVisual2,
    /// Held so the front surface stays shown; never read.
    _front_visual: IDCompositionVisual2,
    front: IDCompositionVirtualSurface,
    front_size: (u32, u32),
}

/// The two system libraries, loaded when the first compositor is made and kept for the life of
/// the process. They are loaded by name at run time, not linked: an application built with the
/// feature `layers` whose window never makes the devices loads neither.
struct Libraries {
    create_device: CreateDevice,
    create_composition: CreateComposition,
}

/// `D3D11CreateDevice`, as d3d11.dll exports it.
type CreateDevice = unsafe extern "system" fn(
    adapter: *mut c_void,
    driver: i32,
    software: *mut c_void,
    flags: u32,
    levels: *const i32,
    level_count: u32,
    sdk: u32,
    device: *mut *mut c_void,
    level: *mut i32,
    context: *mut *mut c_void,
) -> HRESULT;

/// `DCompositionCreateDevice2`, as dcomp.dll exports it.
type CreateComposition = unsafe extern "system" fn(
    rendering_device: *mut c_void,
    iid: *const GUID,
    device: *mut *mut c_void,
) -> HRESULT;

fn libraries() -> Result<&'static Libraries> {
    static LIBRARIES: OnceLock<Option<Libraries>> = OnceLock::new();
    LIBRARIES
        .get_or_init(|| {
            // SAFETY: the names are NUL-terminated and static, and the libraries are looked
            // for in the system directory only. Each address asked for is of a function whose
            // signature is the type it is transmuted to (`D3D11CreateDevice` since Windows 7,
            // `DCompositionCreateDevice2` since Windows 8.1); a missing library or function
            // gives null, which is `None` here.
            unsafe {
                let d3d11 = LoadLibraryExW(
                    windows_sys::w!("d3d11.dll"),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                let dcomp = LoadLibraryExW(
                    windows_sys::w!("dcomp.dll"),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                if d3d11.is_null() || dcomp.is_null() {
                    return None;
                }
                let create_device = GetProcAddress(d3d11, c"D3D11CreateDevice".as_ptr().cast())?;
                let create_composition =
                    GetProcAddress(dcomp, c"DCompositionCreateDevice2".as_ptr().cast())?;
                Some(Libraries {
                    create_device: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        CreateDevice,
                    >(create_device),
                    create_composition: std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        CreateComposition,
                    >(create_composition),
                })
            }
        })
        .as_ref()
        .ok_or_else(|| Error::new(E_NOINTERFACE, "Direct3D 11 or DirectComposition is missing"))
}

/// A hardware device, or WARP when `warp` is asked for or the hardware one cannot be made.
fn device(lib: &Libraries, warp: bool) -> Result<(ID3D11Device, ID3D11DeviceContext, bool)> {
    let make = |kind: D3D_DRIVER_TYPE| -> Result<(ID3D11Device, ID3D11DeviceContext)> {
        let mut dev = std::ptr::null_mut();
        let mut ctx = std::ptr::null_mut();
        let levels = [D3D_FEATURE_LEVEL_11_0.0];
        // SAFETY: the out pointers are live locals and the level list is a live array of one;
        // no adapter and no software module is given, as the two driver types used here
        // require. On success each out pointer holds one reference, which the wrappers take.
        unsafe {
            (lib.create_device)(
                std::ptr::null_mut(),
                kind.0,
                std::ptr::null_mut(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT.0,
                levels.as_ptr(),
                1,
                D3D11_SDK_VERSION,
                &mut dev,
                std::ptr::null_mut(),
                &mut ctx,
            )
            .ok()?;
            if dev.is_null() || ctx.is_null() {
                return Err(Error::empty());
            }
            Ok((
                ID3D11Device::from_raw(dev),
                ID3D11DeviceContext::from_raw(ctx),
            ))
        }
    };
    if !warp && let Ok((d, c)) = make(D3D_DRIVER_TYPE_HARDWARE) {
        return Ok((d, c, false));
    }
    let (d, c) = make(D3D_DRIVER_TYPE_WARP)?;
    Ok((d, c, true))
}

/// The DirectComposition desktop device that draws with `d3d`.
fn composition(lib: &Libraries, d3d: &ID3D11Device) -> Result<IDCompositionDesktopDevice> {
    let dxgi: IDXGIDevice = d3d.cast()?;
    let mut out = std::ptr::null_mut();
    // SAFETY: `dxgi` is a live COM object, the interface id is the one of the type the out
    // pointer is wrapped as, and on success the out pointer holds one reference.
    unsafe {
        (lib.create_composition)(dxgi.as_raw(), &IDCompositionDesktopDevice::IID, &mut out).ok()?;
        if out.is_null() {
            return Err(Error::empty());
        }
        Ok(IDCompositionDesktopDevice::from_raw(out))
    }
}

impl Compositor {
    /// Makes the devices and puts the two targets on `hwnd`, a live top-level window of this
    /// thread, with a front surface of `size` device px (at least 1 x 1). `warp` asks for the
    /// software rasterizer even where a hardware device could be made. Nothing is shown yet:
    /// the front surface is empty (transparent) and there is no layer.
    pub(crate) fn new(hwnd: isize, size: (u32, u32), warp: bool) -> Result<Compositor> {
        let lib = libraries()?;
        let (d3d, ctx, warp) = device(lib, warp)?;
        let dcomp = composition(lib, &d3d)?;
        let hwnd = HWND(hwnd as *mut c_void);
        // SAFETY: COM calls on objects made just above; `hwnd` is the host's own window on this
        // thread, and a dead handle only makes CreateTargetForHwnd fail.
        unsafe {
            let below = dcomp.CreateTargetForHwnd(hwnd, false)?;
            let above = dcomp.CreateTargetForHwnd(hwnd, true)?;
            let content_root = dcomp.CreateVisual()?;
            below.SetRoot(&content_root)?;
            let front_visual = dcomp.CreateVisual()?;
            let front = dcomp.CreateVirtualSurface(
                size.0.max(1),
                size.1.max(1),
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?;
            front_visual.SetContent(&front)?;
            above.SetRoot(&front_visual)?;
            dcomp.Commit()?;
            Ok(Compositor {
                d3d,
                ctx,
                warp,
                dcomp,
                _targets: [below, above],
                content_root,
                _front_visual: front_visual,
                front,
                front_size: (size.0.max(1), size.1.max(1)),
            })
        }
    }

    /// Whether the device is the software rasterizer.
    pub(crate) fn warp(&self) -> bool {
        self.warp
    }

    /// Whether the Direct3D device has been removed (a driver update, a reset of the graphics
    /// card, the session's adapter going away): everything made from it is dead then.
    pub(crate) fn lost(&self) -> bool {
        // SAFETY: a COM call on a live device, which only reads its state.
        unsafe { self.d3d.GetDeviceRemovedReason().is_err() }
    }

    /// A new layer: its two visuals, above every layer made before, not shown until placed.
    /// Not committed.
    pub(crate) fn add(&self) -> Result<Visuals> {
        // SAFETY: COM calls on live objects of this compositor.
        unsafe {
            let outer = self.dcomp.CreateVisual()?;
            let inner = self.dcomp.CreateVisual()?;
            outer.AddVisual(&inner, true, None)?;
            outer.cast::<IDCompositionVisual3>()?.SetVisible(false)?;
            self.content_root.AddVisual(&outer, true, None)?;
            Ok(Visuals {
                outer,
                inner,
                rounded: std::cell::Cell::new(false),
            })
        }
    }

    /// Takes a layer's visuals out of the window. Not committed. The application's content, if
    /// it is still attached to the inner visual, is no longer shown anywhere.
    pub(crate) fn remove(&self, v: &Visuals) -> Result<()> {
        // SAFETY: COM calls on live objects of this compositor.
        unsafe { self.content_root.RemoveVisual(&v.outer) }
    }

    /// Shows a layer in the device rectangle `to` of the client area (its content cut to that
    /// rectangle, which may reach outside the client area), or hides it (`None`). Not committed.
    pub(crate) fn place(&self, v: &Visuals, to: Option<(i32, i32, i32, i32)>) -> Result<()> {
        // SAFETY: COM calls on live visuals of this compositor.
        unsafe {
            let outer3: IDCompositionVisual3 = v.outer.cast()?;
            let Some(r) = to else {
                return outer3.SetVisible(false);
            };
            // Square again after rounded corners: the border mode back to the default the
            // square clip had before (`round` sets it again when it follows).
            if v.rounded.replace(false) {
                v.outer.SetBorderMode(DCOMPOSITION_BORDER_MODE_INHERIT)?;
            }
            v.outer.SetOffsetX2(r.0 as f32)?;
            v.outer.SetOffsetY2(r.1 as f32)?;
            // The sides as floats: the difference of two `i32` corners can be more than an
            // `i32` holds.
            v.outer
                .SetClip2(&windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: r.2 as f32 - r.0 as f32,
                    bottom: r.3 as f32 - r.1 as f32,
                })?;
            outer3.SetVisible(true)
        }
    }

    /// Cuts a shown layer's content to the device rectangle `r` of the client area with
    /// corners of `radius` device px: a rectangle clip with radii in place of the square one
    /// [`place`](Self::place) set, its edge not blended (hard), since the toolkit's front
    /// surface carries the corners' blended edge itself. Not committed.
    pub(crate) fn round(&self, v: &Visuals, r: (i32, i32, i32, i32), radius: u32) -> Result<()> {
        let radius = radius as f32;
        // SAFETY: COM calls on live objects of this compositor.
        unsafe {
            let clip = self.dcomp.CreateRectangleClip()?;
            clip.SetLeft2(0.0)?;
            clip.SetTop2(0.0)?;
            // The sides as floats: the difference of two `i32` corners can be more than an
            // `i32` holds.
            clip.SetRight2(r.2 as f32 - r.0 as f32)?;
            clip.SetBottom2(r.3 as f32 - r.1 as f32)?;
            clip.SetTopLeftRadiusX2(radius)?;
            clip.SetTopLeftRadiusY2(radius)?;
            clip.SetTopRightRadiusX2(radius)?;
            clip.SetTopRightRadiusY2(radius)?;
            clip.SetBottomLeftRadiusX2(radius)?;
            clip.SetBottomLeftRadiusY2(radius)?;
            clip.SetBottomRightRadiusX2(radius)?;
            clip.SetBottomRightRadiusY2(radius)?;
            v.outer.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
            v.rounded.set(true);
            v.outer.SetClip(&clip)
        }
    }

    /// The layer's inner visual (`IDCompositionVisual2`) and the Direct3D 11 device, as raw
    /// COM pointers that are not counted for the caller: they live as long as `v` and this
    /// compositor do.
    pub(crate) fn raw_target(&self, v: &Visuals) -> (*mut c_void, *mut c_void) {
        (v.inner.as_raw(), self.d3d.as_raw())
    }

    /// A reference of its own to each of the two objects [`raw_target`](Self::raw_target)
    /// points at for `v`.
    pub(crate) fn keep(&self, v: &Visuals) -> Kept {
        Kept {
            _inner: v.inner.clone(),
            _d3d: self.d3d.clone(),
        }
    }

    /// Makes the front surface `size` device px (at least 1 x 1). What it held inside the new
    /// size is kept. Not committed.
    pub(crate) fn resize_front(&mut self, size: (u32, u32)) -> Result<()> {
        let size = (size.0.max(1), size.1.max(1));
        if size == self.front_size {
            return Ok(());
        }
        // SAFETY: a COM call on the live surface.
        unsafe { self.front.Resize(size.0, size.1)? };
        self.front_size = size;
        Ok(())
    }

    /// Writes premultiplied pixels (`0xAARRGGBB`, rows of the rectangle's width) into the
    /// device rectangle `r` of the front surface. A rectangle with no area, one that reaches
    /// outside the surface, or too few pixels writes nothing. Not committed.
    pub(crate) fn upload(&self, r: DevRect, pixels: &[u32]) -> Result<()> {
        let Some((w, h)) = self.fits(r) else {
            return Ok(());
        };
        if pixels.len() < w as usize * h as usize {
            return Ok(());
        }
        // SAFETY: `pixels` holds at least `h` rows of `w` pixels (checked above), read with a
        // pitch of `w * 4` bytes.
        unsafe { self.upload_raw(r, pixels.as_ptr().cast(), w * 4) }
    }

    /// As [`upload`](Self::upload), from a whole bitmap's BGRA bytes: `bytes` holds rows of
    /// `stride` pixels, and the rectangle `r` of it goes to the same rectangle of the surface.
    /// Too few bytes for the rectangle write nothing.
    pub(crate) fn upload_bytes(&self, r: DevRect, bytes: &[u8], stride: u32) -> Result<()> {
        let Some((_, _)) = self.fits(r) else {
            return Ok(());
        };
        let (stride, need_rows) = (stride as usize, r.3 as usize);
        if r.2 as usize > stride || bytes.len() < stride * need_rows * 4 {
            return Ok(());
        }
        let first = (r.1 as usize * stride + r.0 as usize) * 4;
        // SAFETY: the rectangle lies inside `bytes` (checked above): its first pixel is at
        // `first`, and each of its rows starts `stride * 4` bytes after the one before.
        unsafe { self.upload_raw(r, bytes[first..].as_ptr().cast(), stride as u32 * 4) }
    }

    /// The width and height of `r` when it has area and lies inside the front surface.
    fn fits(&self, r: DevRect) -> Option<(u32, u32)> {
        (r.0 < r.2 && r.1 < r.3 && r.2 <= self.front_size.0 && r.3 <= self.front_size.1)
            .then(|| (r.2 - r.0, r.3 - r.1))
    }

    /// # Safety
    /// `data` must be readable for the rectangle's height in rows of `pitch` bytes, each row
    /// holding the rectangle's width in pixels, and `r` must have area.
    unsafe fn upload_raw(&self, r: DevRect, data: *const c_void, pitch: u32) -> Result<()> {
        let (w, h) = (r.2 - r.0, r.3 - r.1);
        let mut at = POINT::default();
        // SAFETY: COM calls on live objects. BeginDraw gives a surface and the place `at` in it
        // where the `w` x `h` rectangle is to be written; the box written is exactly that, and
        // the caller vouches for `data`. Every BeginDraw that succeeded is ended, also when
        // nothing could be written, or the surface would refuse every later BeginDraw.
        unsafe {
            let surface: IDXGISurface = self.front.BeginDraw(Some(&rect(r)), &mut at)?;
            let res = surface.cast::<ID3D11Resource>();
            if let Ok(res) = &res {
                let b = D3D11_BOX {
                    left: at.x as u32,
                    top: at.y as u32,
                    front: 0,
                    right: at.x as u32 + w,
                    bottom: at.y as u32 + h,
                    back: 1,
                };
                self.ctx.UpdateSubresource(res, 0, Some(&b), data, pitch, 0);
            }
            let ended = self.front.EndDraw();
            res.and(ended)
        }
    }

    /// Lets go of every pixel of the front surface outside `keep`: what is outside turns
    /// transparent and its memory is given back. An empty list empties the surface. Not
    /// committed.
    pub(crate) fn trim(&self, keep: &[DevRect]) -> Result<()> {
        let rects: Vec<RECT> = keep.iter().map(|&r| rect(r)).collect();
        // SAFETY: a COM call on the live surface with a live slice.
        unsafe { self.front.Trim(Some(&rects)) }
    }

    /// Hands everything set since the last commit to the system's compositor, as one change.
    pub(crate) fn commit(&self) -> Result<()> {
        // SAFETY: a COM call on the live device.
        unsafe { self.dcomp.Commit() }
    }
}
