//! Windows.Graphics.Capture of one window: the composed picture of the window itself, its
//! DirectComposition visuals included, whatever covers it on the desktop and with the window in
//! the background. Polled from the loop's thread and read back to memory. It has a Direct3D
//! device of its own, so a run of the layers on the software rasterizer does not change how the
//! picture is taken.
//!
//! What it cannot say: a picture is delivered only when the window's composed picture changed,
//! and nothing proves that every composition of the system's is delivered. The client area's
//! origin in a picture is found by the caller (the window's frame takes a pixel on some sides).

use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, Result};

/// One captured picture of the window: BGRA bytes in rows of `w`.
pub struct Shot {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    /// The capture's own time stamp (QPC, 100 ns units).
    pub time: i64,
}

/// A hardware Direct3D 11 device of the capture's own.
fn device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let mut dev = None;
    let mut ctx = None;
    // SAFETY: the out pointers are live locals; no adapter and no software module is given.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )?;
    }
    match (dev, ctx) {
        (Some(dev), Some(ctx)) => Ok((dev, ctx)),
        _ => Err(windows::core::Error::empty()),
    }
}

/// A running capture of one window.
pub struct Capture {
    ctx: ID3D11DeviceContext,
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    staging: ID3D11Texture2D,
    pool_size: (u32, u32),
    /// Whether the system let the capture's border be turned off.
    pub border_off: bool,
}

impl Capture {
    /// Starts capturing `hwnd` into a pool of `pool_size` device px (the window may be
    /// smaller: each shot is cut to the content's size).
    pub fn new(hwnd: HWND, pool_size: (u32, u32)) -> Result<Capture> {
        let (d3d, ctx) = device()?;
        // SAFETY: COM and WinRT calls on live objects; `hwnd` is the host's live window.
        unsafe {
            let dxgi: IDXGIDevice = d3d.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let interop =
                windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                8,
                SizeInt32 {
                    Width: pool_size.0 as i32,
                    Height: pool_size.1 as i32,
                },
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(false);
            // No yellow border round the captured window, where the system allows it.
            let border_off = session.SetIsBorderRequired(false).is_ok();
            session.StartCapture()?;
            let staging = staging(&d3d, pool_size)?;
            Ok(Capture {
                ctx,
                _item: item,
                pool,
                session,
                staging,
                pool_size,
                border_off,
            })
        }
    }

    /// The next captured picture, if one is waiting.
    pub fn poll(&mut self) -> Option<Shot> {
        let frame = self.pool.TryGetNextFrame().ok()?;
        let out = (|| -> Result<Shot> {
            let size = frame.ContentSize()?;
            let time = frame.SystemRelativeTime()?.Duration;
            let w = (size.Width.max(0) as u32).min(self.pool_size.0);
            let h = (size.Height.max(0) as u32).min(self.pool_size.1);
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: COM calls on live objects; the mapped rows are read inside the mapped
            // size (`h` rows of `RowPitch` bytes, of which `w * 4` are pixels).
            unsafe {
                let tex: ID3D11Texture2D = access.GetInterface()?;
                let src: ID3D11Resource = tex.cast()?;
                let dst: ID3D11Resource = self.staging.cast()?;
                let b = D3D11_BOX {
                    left: 0,
                    top: 0,
                    front: 0,
                    right: w,
                    bottom: h,
                    back: 1,
                };
                self.ctx
                    .CopySubresourceRegion(&dst, 0, 0, 0, 0, &src, 0, Some(&b));
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                self.ctx.Map(&dst, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let (w, h) = (w as usize, h as usize);
                let mut px = vec![0u8; w * h * 4];
                for y in 0..h {
                    let row = std::slice::from_raw_parts(
                        (map.pData as *const u8).add(y * map.RowPitch as usize),
                        w * 4,
                    );
                    px[y * w * 4..(y + 1) * w * 4].copy_from_slice(row);
                }
                self.ctx.Unmap(&dst, 0);
                Ok(Shot { w, h, px, time })
            }
        })();
        let _ = frame.Close();
        out.ok()
    }

    /// Ends the capture.
    pub fn stop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn staging(d3d: &ID3D11Device, size: (u32, u32)) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.0,
        Height: size.1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut tex = None;
    // SAFETY: the description and the out pointer are live locals.
    unsafe { d3d.CreateTexture2D(&desc, None, Some(&mut tex))? };
    tex.ok_or_else(windows::core::Error::empty)
}

/// Writes a picture as a PNG.
pub fn write_png(shot: &Shot, path: &std::path::Path) -> std::io::Result<()> {
    let mut bmp = mdshared_text::Bitmap::new(shot.w.max(1) as u32, shot.h.max(1) as u32);
    let n = bmp.pixels.len().min(shot.px.len());
    bmp.pixels[..n].copy_from_slice(&shot.px[..n]);
    for px in bmp.pixels.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    bmp.write_png(path)
}
