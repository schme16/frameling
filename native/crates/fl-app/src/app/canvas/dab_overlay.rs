//! The pixel brush's stroke on the card: one texture for each tile the stroke has reached, holding the stroke's own picture (the colour
//! it laid and how much, premultiplied), drawn over the page. Only the rows that changed since the last frame are sent to the card, and
//! the page's own picture is not drawn again until the pen lifts, when the layer is written once and the page shows it.
//!
//! The textures are nearest-neighbour, as the page draws a pixel layer, and are placed through the same matrix as the page, so a turned
//! or flipped view shows the stroke where it will land.

use crate::app::draw::dab::session::{Session, TILE};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use std::collections::HashMap;

struct Tile {
    texture: wgpu::Texture,
    id: egui::TextureId,
}

#[derive(Default)]
pub struct DabOverlay {
    tiles: HashMap<usize, Tile>,
    /// Which stroke the tiles are for (the session's address), so a new stroke starts clean.
    owner: usize,
    /// What the last frame cost: the rows sent to the card, in ms and in bytes, and how many tiles it made.
    pub sync_ms: f64,
    pub sent_bytes: usize,
    pub made: usize,
}

fn make(state: &RenderState) -> Tile {
    let texture = state.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("frameling pixel brush tile"),
        size: wgpu::Extent3d { width: TILE as u32, height: TILE as u32, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let id = state.renderer.write().register_native_texture(&state.device, &view, wgpu::FilterMode::Nearest);
    Tile { texture, id }
}

impl DabOverlay {
    pub fn is_empty(&self) -> bool {
        self.tiles.is_empty()
    }

    /// Lets go of the tiles (the stroke is over).
    pub fn clear(&mut self, state: &RenderState) {
        let mut r = state.renderer.write();
        for (_, t) in self.tiles.drain() {
            r.free_texture(&t.id);
            t.texture.destroy();
        }
        self.owner = 0;
    }

    /// Sends the rows that changed since the last frame to the card, making the tile's texture the first time the stroke reaches it.
    pub fn sync(&mut self, state: &RenderState, session: &mut Session, owner: usize) {
        if self.owner != owner {
            self.clear(state);
            self.owner = owner;
        }
        let t0 = std::time::Instant::now();
        let (mut sent, mut made) = (0, 0);
        for d in session.take_dirty() {
            let Some(bytes) = session.overlay(d.tile) else { continue };
            let tile = self.tiles.entry(d.tile).or_insert_with(|| {
                made += 1;
                make(state)
            });
            let (w, h) = ((d.x1 - d.x0 + 1) as u32, (d.y1 - d.y0 + 1) as u32);
            state.queue.write_texture(
                wgpu::TexelCopyTextureInfo { texture: &tile.texture, mip_level: 0, origin: wgpu::Origin3d { x: d.x0 as u32, y: d.y0 as u32, z: 0 }, aspect: wgpu::TextureAspect::All },
                bytes,
                wgpu::TexelCopyBufferLayout { offset: ((d.y0 as usize * TILE + d.x0 as usize) * 4) as u64, bytes_per_row: Some((TILE * 4) as u32), rows_per_image: None },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
            sent += (w * h * 4) as usize;
        }
        self.sync_ms = t0.elapsed().as_secs_f64() * 1000.0;
        self.sent_bytes = sent;
        self.made = made;
    }

    /// Draws the tiles over the page. `map` takes a document point to the window.
    pub fn paint(&self, painter: &egui::Painter, session: &Session, map: &dyn Fn((f64, f64)) -> egui::Pos2) {
        self.paint_faded(painter, session, map, 1.0);
    }

    /// `paint`, faded to `alpha` (a tile copy shows the stroke as faded as the rest of it).
    pub fn paint_faded(&self, painter: &egui::Painter, session: &Session, map: &dyn Fn((f64, f64)) -> egui::Pos2, alpha: f32) {
        let tint = egui::Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
        let ps = session.pixel_size;
        for (ti, tile) in &self.tiles {
            let (gx, gy) = session.tile_origin(*ti);
            let (vw, vh) = (TILE.min(session.width - gx), TILE.min(session.height - gy));
            let (x0, y0) = (gx as f64 * ps, gy as f64 * ps);
            let (x1, y1) = ((gx + vw) as f64 * ps, (gy + vh) as f64 * ps);
            let (u, v) = (vw as f32 / TILE as f32, vh as f32 / TILE as f32);
            let mut mesh = egui::Mesh::with_texture(tile.id);
            for (p, uv) in [((x0, y0), (0.0, 0.0)), ((x1, y0), (u, 0.0)), ((x1, y1), (u, v)), ((x0, y1), (0.0, v))] {
                mesh.vertices.push(egui::epaint::Vertex { pos: map(p), uv: egui::pos2(uv.0, uv.1), color: tint });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}
