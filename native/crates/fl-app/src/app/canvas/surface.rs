//! The canvas's picture on the GPU: Vello draws the scene into a texture on the app's own device, and egui shows that texture. The
//! picture never comes back to the CPU (no readback), and it is only drawn again when something changed (Barro's lesson 9, 12).
//!
//! The texture is the window's size in device pixels and opaque (the backdrop is part of the scene), so what Vello writes needs no
//! colour conversion: egui shows the bytes as they are.

use anyhow::{anyhow, Result};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use fl_render::{GpuRenderer, Scene};

pub struct Surface {
    renderer: GpuRenderer,
    /// The adapter is the CPU in disguise (software Vulkan): drawing chalk per pixel on it costs more than showing pictures.
    pub software: bool,
    state: RenderState,
    target: Option<Target>,
    /// What is being drawn right now (a stroke the pen has not lifted from), on its own transparent picture over the page's.
    live: Option<Target>,
    /// A second picture of the page, drawn ahead (the page without the shapes about to be moved) and swapped in when it is wanted.
    spare: Option<Target>,
    /// How the live picture (straight alpha) is laid over the page.
    blend: super::live_blend::LiveBlend,
    /// How long the last draw took to build on the card's side (encoding and submit, not the card's own time), in ms.
    pub last_ms: f64,
    /// The same for the live picture.
    pub live_ms: f64,
}

struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    id: egui::TextureId,
}

impl Surface {
    /// Starts Vello on the device egui draws with. Compiles Vello's shaders, which takes a moment: do it once, on the first frame.
    pub fn new(state: &RenderState) -> Result<Surface> {
        let info = state.adapter.get_info();
        let (name, software) = (info.name, info.device_type == wgpu::DeviceType::Cpu);
        let renderer = GpuRenderer::from_device(state.device.clone(), state.queue.clone(), name).map_err(|e| anyhow!("start the picture's renderer: {e}"))?;
        let blend = super::live_blend::LiveBlend::new(&state.device, state.target_format);
        Ok(Surface { renderer, software, state: state.clone(), target: None, live: None, spare: None, blend, last_ms: 0.0, live_ms: 0.0 })
    }

    pub fn adapter(&self) -> &str {
        &self.renderer.adapter
    }

    /// The texture of this size, made again (and given to egui) only when the size changed.
    fn target(&mut self, size: (u32, u32)) -> &Target {
        let mut slot = self.target.take();
        Self::make(&self.state, &mut slot, size);
        self.target = slot;
        self.target.as_ref().unwrap()
    }

    fn make(state: &RenderState, slot: &mut Option<Target>, size: (u32, u32)) {
        if slot.as_ref().is_none_or(|t| t.size != size) {
            let texture = state.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("frameling canvas"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let mut r = state.renderer.write();
            let id = match slot.take() {
                // The same egui id, pointing at the new texture, so what was queued for drawing still has a texture to name.
                Some(old) => {
                    r.update_egui_texture_from_wgpu_texture(&state.device, &view, wgpu::FilterMode::Nearest, old.id);
                    old.id
                }
                None => r.register_native_texture(&state.device, &view, wgpu::FilterMode::Nearest),
            };
            *slot = Some(Target { size, texture, id });
        }
    }

    /// Draws the scene into the texture and gives egui's name for it.
    pub fn draw(&mut self, scene: &Scene) -> Result<egui::TextureId> {
        let size = (scene.width, scene.height);
        let (texture, id) = {
            let t = self.target(size);
            (t.texture.clone(), t.id)
        };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let t0 = std::time::Instant::now();
        self.renderer.render_to_view(scene, &view)?;
        self.last_ms = t0.elapsed().as_secs_f64() * 1000.0;
        Ok(id)
    }

    /// Draws the live scene (a transparent picture of what is being drawn) and gives egui's name for it. The time it took is `live_ms`.
    pub fn draw_live(&mut self, scene: &Scene) -> Result<egui::TextureId> {
        let size = (scene.width, scene.height);
        let mut slot = self.live.take();
        Self::make(&self.state, &mut slot, size);
        self.live = slot;
        let t = self.live.as_ref().unwrap();
        let (texture, id) = (t.texture.clone(), t.id);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let t0 = std::time::Instant::now();
        self.renderer.render_to_view(scene, &view)?;
        self.live_ms = t0.elapsed().as_secs_f64() * 1000.0;
        Ok(id)
    }

    /// The live picture, ready for egui to lay over the page with the blend its straight alpha asks for. None before one was drawn.
    pub fn live_draw(&self, part: [f32; 4]) -> Option<super::live_blend::LiveDraw> {
        let t = self.live.as_ref()?;
        Some(self.blend.of(&self.state.device, &t.texture.create_view(&wgpu::TextureViewDescriptor::default()), part))
    }

    /// Draws the scene into the spare picture, to be swapped in later (`promote_spare`). The page on show is not touched.
    pub fn draw_spare(&mut self, scene: &Scene) -> Result<()> {
        let size = (scene.width, scene.height);
        let mut slot = self.spare.take();
        Self::make(&self.state, &mut slot, size);
        self.spare = slot;
        let view = self.spare.as_ref().unwrap().texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer.render_to_view(scene, &view)?;
        Ok(())
    }

    /// Shows the spare picture as the page (what was the page becomes the spare). False if there is none of the page's size.
    pub fn promote_spare(&mut self) -> bool {
        let fits = match (&self.spare, &self.target) {
            (Some(sp), Some(t)) => sp.size == t.size,
            (Some(_), None) => true,
            _ => false,
        };
        if fits {
            std::mem::swap(&mut self.spare, &mut self.target);
        }
        fits
    }

    /// The texture egui has for the picture, if one was drawn.
    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.target.as_ref().map(|t| t.id)
    }
}
