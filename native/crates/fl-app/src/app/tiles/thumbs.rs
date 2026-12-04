//! Tile pictures as textures, made once for each picture and kept until it changes.

use egui::{Color32, ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use fl_doc::jv::f_or;
use fl_doc::tiles::edit::grid_pixels;
use fl_doc::tiles::model::{tile_drawing_at, tile_size};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub struct Thumbs {
    map: HashMap<String, TextureHandle>,
}

impl Thumbs {
    /// A tile's picture at a frame: its texture, as the whole tile (a drawing that holds only its painted part is laid out on the grid).
    pub fn texture(&mut self, ctx: &Context, doc: &Value, blobs: &fl_format::load::Blobs, tile: &Value, frame: f64) -> Option<TextureId> {
        let d = tile_drawing_at(doc, tile, frame)?;
        let (tw, th) = tile_size(doc);
        let key = format!("{}|{}|{}|{}|{}|{}|{}", d.get("pixels").and_then(fl_doc::doc::blob_key).unwrap_or(""), f_or(d, "x", 0.0), f_or(d, "y", 0.0), f_or(d, "width", 0.0), f_or(d, "height", 0.0), tw, th);
        if self.map.len() > 600 {
            self.map.clear();
        }
        if !self.map.contains_key(&key) {
            let px = grid_pixels(d, blobs, tw as usize, th as usize);
            let img = ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &px);
            let tex = ctx.load_texture(format!("tile-{key}"), img, TextureOptions::NEAREST);
            self.map.insert(key.clone(), tex);
        }
        self.map.get(&key).map(TextureHandle::id)
    }
}

/// Paints a tile's texture in a box, turned or mirrored as the flags say (`drawTileAt`).
pub fn paint_turned(p: &egui::Painter, tex: TextureId, r: egui::Rect, flags: u32, tint: Color32) {
    let [a, b, c, d] = fl_doc::tiles::cells::flag_matrix(flags).map(|x| x as f32);
    let mut mesh = egui::Mesh::with_texture(tex);
    for (i, (u, v)) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].iter().enumerate() {
        // The pixel that lands at (u, v) comes from (a u + b v, c u + d v): the inverse of a flip or quarter turn is its transpose.
        let uv = egui::pos2(a * u + b * v + 0.5, c * u + d * v + 0.5);
        let pos = egui::pos2(r.left() + (u + 0.5) * r.width(), r.top() + (v + 0.5) * r.height());
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color: tint });
        let _ = i;
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    p.add(egui::Shape::mesh(mesh));
}
