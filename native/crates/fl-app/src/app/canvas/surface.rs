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
    state: RenderState,
    target: Option<Target>,
    /// How long the last draw took to build on the card's side (encoding and submit, not the card's own time), in ms.
    pub last_ms: f64,
}

struct Target {
    size: (u32, u32),
    texture: wgpu::Texture,
    id: egui::TextureId,
}

impl Surface {
    /// Starts Vello on the device egui draws with. Compiles Vello's shaders, which takes a moment: do it once, on the first frame.
    pub fn new(state: &RenderState) -> Result<Surface> {
        let name = state.adapter.get_info().name;
        let renderer = GpuRenderer::from_device(state.device.clone(), state.queue.clone(), name).map_err(|e| anyhow!("start the picture's renderer: {e}"))?;
        Ok(Surface { renderer, state: state.clone(), target: None, last_ms: 0.0 })
    }

    pub fn adapter(&self) -> &str {
        &self.renderer.adapter
    }

    /// The texture of this size, made again (and given to egui) only when the size changed.
    fn target(&mut self, size: (u32, u32)) -> &Target {
        if self.target.as_ref().is_none_or(|t| t.size != size) {
            let texture = self.state.device.create_texture(&wgpu::TextureDescriptor {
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
            let mut r = self.state.renderer.write();
            let id = match self.target.take() {
                // The same egui id, pointing at the new texture, so what was queued for drawing still has a texture to name.
                Some(old) => {
                    r.update_egui_texture_from_wgpu_texture(&self.state.device, &view, wgpu::FilterMode::Nearest, old.id);
                    old.id
                }
                None => r.register_native_texture(&self.state.device, &view, wgpu::FilterMode::Nearest),
            };
            self.target = Some(Target { size, texture, id });
        }
        self.target.as_ref().unwrap()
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

    /// The texture egui has for the picture, if one was drawn.
    pub fn texture_id(&self) -> Option<egui::TextureId> {
        self.target.as_ref().map(|t| t.id)
    }
}
