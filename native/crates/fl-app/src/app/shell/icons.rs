//! The icons (`src/ui/icons.tsx`): the same 163 drawings, as the SVG the Electron app renders them from (`icons.json`, written
//! by the shell goldens), rasterised to the pixel size asked for with `currentColor` as white and tinted when drawn. Drawn
//! from vectors at the real pixel size, so they stay sharp at any scale, with their faint parts (opacity) kept, which a glyph
//! font could not hold.

use std::collections::HashMap;

use egui::{Color32, ColorImage, Context, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2};
use serde_json::Value;

pub struct Icons {
    svgs: HashMap<String, String>,
    textures: HashMap<(String, u32), TextureHandle>,
}

impl Icons {
    pub fn from_json(v: &Value) -> Icons {
        let svgs = v.as_object().map(|o| o.iter().filter_map(|(k, s)| s.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default();
        Icons { svgs, textures: HashMap::new() }
    }

    /// Adds the icons only the native app has (`extras.rs`).
    pub fn add_native(&mut self) {
        for (name, svg) in crate::app::extras::icons() {
            self.svgs.entry(name.to_string()).or_insert(svg);
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.svgs.contains_key(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.svgs.keys()
    }

    /// The SVG for a name; an unknown name is the plain dot the app draws.
    fn svg(&self, name: &str) -> &str {
        self.svgs.get(name).or_else(|| self.svgs.get("__fallback")).map(String::as_str).unwrap_or("")
    }

    /// The icon as white pixels with alpha, `px` square.
    pub fn rasterise(&self, name: &str, px: u32) -> Option<ColorImage> {
        rasterise(self.svg(name), px)
    }

    fn texture(&mut self, ctx: &Context, name: &str, px: u32) -> Option<TextureHandle> {
        let key = (if self.has(name) { name.to_string() } else { "__fallback".to_string() }, px);
        if let Some(t) = self.textures.get(&key) {
            return Some(t.clone());
        }
        let img = rasterise(self.svg(name), px)?;
        let t = ctx.load_texture(format!("icon-{}-{}", key.0, px), img, TextureOptions::LINEAR);
        self.textures.insert(key, t.clone());
        Some(t)
    }

    /// Paints an icon into a rect, in a colour.
    pub fn paint(&mut self, ui: &Ui, name: &str, rect: Rect, color: Color32) {
        let ppp = ui.ctx().pixels_per_point();
        let px = (rect.width().max(rect.height()) * ppp).round().max(1.0) as u32;
        if let Some(t) = self.texture(ui.ctx(), name, px) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(t.id(), rect, uv, color);
        }
    }

    /// Paints an icon into a rect with a painter of the caller's (so its clip rect holds).
    pub fn paint_with(&mut self, p: &egui::Painter, name: &str, rect: Rect, color: Color32) {
        let ppp = p.ctx().pixels_per_point();
        let px = (rect.width().max(rect.height()) * ppp).round().max(1.0) as u32;
        if let Some(t) = self.texture(p.ctx(), name, px) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            p.image(t.id(), rect, uv, color);
        }
    }

    /// Paints an icon with a painter of its own (a layer over the rest, which a `Ui` can't draw into).
    pub fn paint_at_layer(&mut self, ctx: &Context, painter: &egui::Painter, name: &str, centre: egui::Pos2, size: f32, color: Color32) {
        let ppp = ctx.pixels_per_point();
        let px = (size * ppp).round().max(1.0) as u32;
        if let Some(t) = self.texture(ctx, name, px) {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(t.id(), Rect::from_center_size(centre, Vec2::splat(size)), uv, color);
        }
    }

    /// Paints an icon of `size` points centred on a point.
    pub fn paint_at(&mut self, ui: &Ui, name: &str, centre: egui::Pos2, size: f32, color: Color32) {
        self.paint(ui, name, Rect::from_center_size(centre, Vec2::splat(size)), color);
    }
}

/// SVG to pixels: the markup's `currentColor` is white, and the size is the one asked for whatever the markup says.
pub fn rasterise(svg: &str, px: u32) -> Option<ColorImage> {
    let svg = svg.replace("currentColor", "#ffffff");
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let mut pm = resvg::tiny_skia::Pixmap::new(px, px)?;
    let t = resvg::tiny_skia::Transform::from_scale(px as f32 / size.width(), px as f32 / size.height());
    resvg::render(&tree, t, &mut pm.as_mut());
    // tiny-skia holds premultiplied pixels, which egui wants as is.
    let pixels: Vec<Color32> = pm.pixels().iter().map(|p| Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha())).collect();
    Some(ColorImage::new([px as usize, px as usize], pixels))
}
