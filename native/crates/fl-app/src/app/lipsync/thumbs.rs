//! Little pictures of each frame of a mouth symbol, for the buttons in the Lip sync panel (`SymbolThumb`): the symbol's own layers drawn
//! on the CPU round its registration point, once, and again only when the symbol or the drawings it holds change.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use egui::{ColorImage, TextureHandle, TextureOptions};
use fl_doc::symbols::symbol_content;
use serde_json::{json, Value};

#[derive(Default)]
pub struct Thumbs {
    cache: HashMap<(String, usize), TextureHandle>,
    /// The symbol, the document version it was last looked at, and a number that changes when its look does.
    seen: HashMap<String, (u64, u64)>,
    pub made: usize,
}

/// A number that changes when the symbol, or a drawing in it, does.
fn fingerprint(doc: &Value, symbol: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Some(c) = symbol_content(doc, symbol) {
        c.def.to_string().hash(&mut h);
        for l in c.layers {
            for cel in l["cels"].as_array().into_iter().flatten() {
                if let Some(d) = cel["drawingId"].as_str().and_then(|id| fl_format::packed::drawing(doc, id)) {
                    d.to_string().hash(&mut h);
                }
            }
        }
    }
    h.finish()
}

impl Thumbs {
    /// The picture of frame `index` of a symbol, `size` points across, or None when it cannot be drawn.
    pub fn get(&mut self, ctx: &egui::Context, doc: &Value, blobs: &fl_format::load::Blobs, version: u64, symbol: &str, index: usize, size: f32) -> Option<TextureHandle> {
        let seen = self.seen.get(symbol).copied();
        if seen.is_none_or(|(v, _)| v != version) {
            let fp = fingerprint(doc, symbol);
            if seen.is_some_and(|(_, old)| old != fp) {
                self.cache.retain(|(s, _), _| s != symbol);
            }
            self.seen.insert(symbol.to_string(), (version, fp));
        }
        let key = (symbol.to_string(), index);
        if let Some(t) = self.cache.get(&key) {
            return Some(t.clone());
        }
        let content = symbol_content(doc, symbol)?;
        // Every frame is fitted the same way: the box the symbol covers over all its frames, in the middle with a little room round it.
        let b = fl_doc::shape_geom::symbol_bounds(doc, &crate::app::draw::kinds::kinds(), symbol)?;
        if b.w <= 0.0 || b.h <= 0.0 {
            return None;
        }
        let ppp = ctx.pixels_per_point();
        let px = (size * ppp).round().max(1.0) as u32;
        let k = ((size as f64 - 6.0) / b.w).min((size as f64 - 6.0) / b.h);
        let mini = json!({
            "format": "frameling", "version": 5, "id": "thumb", "name": "thumb", "width": 100, "height": 100, "fps": doc["fps"],
            "length": content.length, "background": "#ffffff", "layers": content.layers, "drawings": doc["drawings"], "symbols": doc["symbols"],
        });
        let view = fl_render::View::window(px, px, (b.x + b.w / 2.0, b.y + b.h / 2.0), k, ppp as f64);
        let opts = fl_render::RenderOptions { background: false, camera: false, ..Default::default() };
        let scene = fl_render::build_scene_blobs(&mini, blobs, index as f64, &opts, &view);
        let img = fl_render::render_cpu(&scene, fl_render::CpuOptions::default()).ok()?;
        let tex = ctx.load_texture(format!("lipsync-thumb-{symbol}-{index}"), ColorImage::from_rgba_premultiplied([img.width as usize, img.height as usize], &img.rgba), TextureOptions::LINEAR);
        self.made += 1;
        self.cache.insert(key, tex.clone());
        Some(tex)
    }
}
