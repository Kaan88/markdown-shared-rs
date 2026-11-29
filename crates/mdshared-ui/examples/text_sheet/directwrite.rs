//! TS6 of the text sheet: the sheet's text drawn by DirectWrite, through Direct2D into a WIC
//! bitmap, the way a native Windows application draws it: ClearType antialiasing, the
//! "natural symmetric" rendering mode, and the gamma, enhanced contrast, ClearType level and
//! pixel geometry of the system's own rendering parameters (the primary monitor's, as
//! `IDWriteFactory::CreateRenderingParams` reads them). Also the system's settings that TS5
//! follows. Windows only; nothing of this is in the library.

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1CreateFactory, ID2D1Factory,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT, DWRITE_LINE_METRICS, DWRITE_PIXEL_GEOMETRY_BGR, DWRITE_PIXEL_GEOMETRY_FLAT,
    DWRITE_PIXEL_GEOMETRY_RGB, DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL_SYMMETRIC,
    DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGR, IWICImagingFactory,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{BOOL, HSTRING, w};
use windows_numerics::Vector2;

use mdshared_text::Bitmap;

/// One line of text to draw: in `family` at `weight`, `size_dip` device-independent pixels
/// (the sheet's logical px), starting at device x `x`, its line box centred on device y `cy`
/// and its top on a whole pixel, as the painter's `text` places its own layout.
pub struct Op {
    pub text: String,
    pub mono: bool,
    pub weight: u16,
    pub size_dip: f32,
    pub x: i32,
    pub cy: f32,
    pub rgb: [u8; 3],
}

/// The system's text settings: what TS5 follows and what TS6 draws with.
#[derive(Clone, Debug, Default)]
pub struct System {
    /// `SPI_GETFONTSMOOTHING`, `SPI_GETFONTSMOOTHINGTYPE` (2 is ClearType),
    /// `SPI_GETFONTSMOOTHINGCONTRAST` (1000 to 2200) and `SPI_GETFONTSMOOTHINGORIENTATION`
    /// (1 is RGB, 0 BGR), or `None` where the query failed.
    pub smoothing: Option<u32>,
    pub smoothing_type: Option<u32>,
    pub contrast: Option<u32>,
    pub orientation: Option<u32>,
    /// DirectWrite's default rendering parameters for the primary monitor.
    pub dwrite_gamma: Option<f32>,
    pub dwrite_enhanced_contrast: Option<f32>,
    pub dwrite_cleartype_level: Option<f32>,
    pub dwrite_geometry: Option<&'static str>,
    pub dwrite_mode: Option<i32>,
    /// The families TS6 draws in: the first of each list DirectWrite finds installed.
    pub ui_family: String,
    pub mono_family: String,
}

fn spi(action: u32) -> Option<u32> {
    let mut value: u32 = 0;
    // SAFETY: the actions passed in write one BOOL or UINT (4 bytes) to `pvparam`.
    let ok = unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW(
            action,
            0,
            (&mut value as *mut u32).cast(),
            0,
        )
    };
    (ok != 0).then_some(value)
}

fn dwrite() -> windows::core::Result<IDWriteFactory> {
    // SAFETY: a plain factory creation; the result is reference counted by the windows crate.
    unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
}

/// The first family of `list` that the system's collection has, or the last one.
fn installed(factory: &IDWriteFactory, list: &[&str]) -> String {
    let mut collection = None;
    // SAFETY: `collection` is an out parameter the call fills with a counted reference.
    if unsafe { factory.GetSystemFontCollection(&mut collection, false) }.is_ok()
        && let Some(collection) = collection
    {
        for name in list {
            let (mut index, mut exists) = (0u32, BOOL(0));
            // SAFETY: the name is a live HSTRING; index and exists are out parameters.
            let ok = unsafe {
                collection.FindFamilyName(&HSTRING::from(*name), &mut index, &mut exists)
            };
            if ok.is_ok() && exists.as_bool() {
                return (*name).to_string();
            }
        }
    }
    list.last().copied().unwrap_or("Segoe UI").to_string()
}

/// Reads the system's settings. Every query fails soft into `None`.
pub fn system() -> System {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETFONTSMOOTHING, SPI_GETFONTSMOOTHINGCONTRAST, SPI_GETFONTSMOOTHINGORIENTATION,
        SPI_GETFONTSMOOTHINGTYPE,
    };
    let mut s = System {
        smoothing: spi(SPI_GETFONTSMOOTHING),
        smoothing_type: spi(SPI_GETFONTSMOOTHINGTYPE),
        contrast: spi(SPI_GETFONTSMOOTHINGCONTRAST),
        orientation: spi(SPI_GETFONTSMOOTHINGORIENTATION),
        ui_family: "Segoe UI".into(),
        mono_family: "Consolas".into(),
        ..System::default()
    };
    if let Ok(factory) = dwrite() {
        // SAFETY: the getters read plain values from a live rendering-parameters object.
        if let Ok(params) = unsafe { factory.CreateRenderingParams() } {
            unsafe {
                s.dwrite_gamma = Some(params.GetGamma());
                s.dwrite_enhanced_contrast = Some(params.GetEnhancedContrast());
                s.dwrite_cleartype_level = Some(params.GetClearTypeLevel());
                let g = params.GetPixelGeometry();
                s.dwrite_geometry = Some(if g == DWRITE_PIXEL_GEOMETRY_RGB {
                    "RGB"
                } else if g == DWRITE_PIXEL_GEOMETRY_BGR {
                    "BGR"
                } else if g == DWRITE_PIXEL_GEOMETRY_FLAT {
                    "flat"
                } else {
                    "unknown"
                });
                s.dwrite_mode = Some(params.GetRenderingMode().0);
            }
        }
        s.ui_family = installed(&factory, &["Segoe UI Variable Text", "Segoe UI"]);
        s.mono_family = installed(&factory, &["Cascadia Mono", "Consolas", "Courier New"]);
    }
    s
}

/// Draws `ops` into the device rectangle `(x0, y0, w, h)` of `bmp` over the pixels already
/// there, which must be opaque (ClearType needs to know its background). `scale` is the
/// sheet's: the render target's DPI is 96 times it, so a size in DIPs is the logical size.
pub fn draw(
    bmp: &mut Bitmap,
    (x0, y0, w, h): (i32, i32, u32, u32),
    scale: f32,
    ops: &[Op],
    system: &System,
) -> windows::core::Result<()> {
    let stride = w * 4;
    let mut buf = vec![0u8; (stride * h) as usize];
    for row in 0..h as i32 {
        let from = ((y0 + row) as usize * bmp.width as usize + x0 as usize) * 4;
        let to = row as usize * stride as usize;
        buf[to..to + stride as usize].copy_from_slice(&bmp.pixels[from..from + stride as usize]);
    }
    // SAFETY: COM and the factories are used on this thread only, through the windows crate's
    // counted interfaces; every pointer passed is to a live local.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap =
            wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, stride, &buf)?;
        let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let target = d2d.CreateWicBitmapRenderTarget(&bitmap, &props)?;
        let factory = dwrite()?;
        let base = factory.CreateRenderingParams()?;
        let params = factory.CreateCustomRenderingParams(
            base.GetGamma(),
            base.GetEnhancedContrast(),
            base.GetClearTypeLevel(),
            base.GetPixelGeometry(),
            DWRITE_RENDERING_MODE_CLEARTYPE_NATURAL_SYMMETRIC,
        )?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        target.SetTextRenderingParams(&params);
        target.BeginDraw();
        for op in ops {
            let family = if op.mono {
                &system.mono_family
            } else {
                &system.ui_family
            };
            let format = factory.CreateTextFormat(
                &HSTRING::from(family.as_str()),
                None,
                DWRITE_FONT_WEIGHT(i32::from(op.weight)),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                op.size_dip,
                w!("en-us"),
            )?;
            let text: Vec<u16> = op.text.encode_utf16().collect();
            let layout = factory.CreateTextLayout(&text, &format, 100_000.0, 100_000.0)?;
            let mut lines = [DWRITE_LINE_METRICS::default(); 4];
            let mut count = 0u32;
            layout.GetLineMetrics(Some(&mut lines), &mut count)?;
            let height = lines[0].height * scale;
            let top = (op.cy - height / 2.0).round();
            let origin = Vector2 {
                X: (op.x - x0) as f32 / scale,
                Y: (top - y0 as f32) / scale,
            };
            let colour = D2D1_COLOR_F {
                r: f32::from(op.rgb[0]) / 255.0,
                g: f32::from(op.rgb[1]) / 255.0,
                b: f32::from(op.rgb[2]) / 255.0,
                a: 1.0,
            };
            let brush = target.CreateSolidColorBrush(&colour, None)?;
            target.DrawTextLayout(origin, &layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        target.EndDraw(None, None)?;
        drop(target);
        bitmap.CopyPixels(std::ptr::null(), stride, &mut buf)?;
    }
    for row in 0..h as i32 {
        let to = ((y0 + row) as usize * bmp.width as usize + x0 as usize) * 4;
        let from = row as usize * stride as usize;
        let dst = &mut bmp.pixels[to..to + stride as usize];
        dst.copy_from_slice(&buf[from..from + stride as usize]);
        for px in dst.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Ok(())
}
