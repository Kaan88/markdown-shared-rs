//! A layer's content for the example: a composition swap chain made on the host's own Direct3D
//! device and set as the content of the layer's target visual. Each picture is written whole
//! from memory and presented; nothing is rendered on the graphics card.

use mdshared_ui::host::LayerTarget;
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Resource, ID3D11Texture2D,
};
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISwapChain1,
};
use windows::core::{Interface, Result};

/// A swap chain shown by one layer.
pub struct Chain {
    chain: IDXGISwapChain1,
    ctx: ID3D11DeviceContext,
    visual: IDCompositionVisual,
    size: (u32, u32),
}

impl Chain {
    /// Makes a `w` x `h` swap chain on the target's device and sets it as the content of the
    /// target's visual. The caller says `Cx::commit_layers` afterwards.
    pub fn attach(target: &LayerTarget, w: u32, h: u32) -> Result<Chain> {
        let (w, h) = (w.max(1), h.max(1));
        // SAFETY: the two pointers are the host's live COM objects (`Cx::layer_target` says
        // which interfaces); they are borrowed here and cloned, which counts them, before the
        // borrow ends. The other calls are COM calls on live objects.
        unsafe {
            let device = ID3D11Device::from_raw_borrowed(&target.device)
                .ok_or_else(windows::core::Error::empty)?
                .clone();
            let visual = IDCompositionVisual::from_raw_borrowed(&target.visual)
                .ok_or_else(windows::core::Error::empty)?
                .clone();
            let ctx = device.GetImmediateContext()?;
            let dxgi: IDXGIDevice = device.cast()?;
            let adapter: IDXGIAdapter = dxgi.GetAdapter()?;
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForComposition(&device, &desc, None)?;
            visual.SetContent(&chain)?;
            Ok(Chain {
                chain,
                ctx,
                visual,
                size: (w, h),
            })
        }
    }

    /// The swap chain's size, device px.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Shows `pixels` (premultiplied `0xAARRGGBB`, rows of the chain's width). Too few pixels
    /// show nothing.
    pub fn show(&self, pixels: &[u32]) -> Result<()> {
        if pixels.len() < self.size.0 as usize * self.size.1 as usize {
            return Ok(());
        }
        // SAFETY: COM calls on live objects; `pixels` holds the buffer's rows (checked above),
        // read with a pitch of its width.
        unsafe {
            let tex: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let res: ID3D11Resource = tex.cast()?;
            self.ctx
                .UpdateSubresource(&res, 0, None, pixels.as_ptr().cast(), self.size.0 * 4, 0);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }

    /// Takes the swap chain off the visual: before the layer is removed, or when the host says
    /// its layers were rebuilt. The caller says `Cx::commit_layers` when the layer lives on.
    pub fn detach(self) {
        // SAFETY: a COM call on a live visual; it only lets go of the content.
        let _ = unsafe { self.visual.SetContent(None) };
    }
}
