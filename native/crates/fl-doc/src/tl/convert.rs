//! Turning a drawing key into one for another kind of layer, for pasting keys across vector and pixel layers
//! (`src/clipboard/frames.ts` and the picture parts of `src/clipboard/convert.ts`). Vector drawings become pixels on the layer's grid;
//! pixel drawings become a vector drawing holding one picture (a symbol with a pixel layer inside). The drawing of shapes into pixels
//! needs a renderer, which is not here: the caller gives one (`Raster`), so the same code is held to today's with a stand-in and runs
//! with the real one in the app.

use serde_json::{json, Value};

use super::frame_clip::{pixel_grid, ClipLayer, Converted, FrameClip};
use super::pixels::{drawing_from_grid, harden_edges, place_on_grid, trim, Block};
use super::symbols_make::made_key;
use crate::doc::{uid, BlobCopy};
use crate::jv::{f, has, list, s, s_or_empty};
use crate::shape_kinds::ShapeKinds;
use crate::symbols::{free_symbol_name, new_instance};

/// What the converter needs a renderer for.
pub trait Raster {
    /// The shapes drawn alone, at their place on the page, into a `gw` x `gh` picture of art pixels that are `pixel_size` page units
    /// across, with nothing behind them: straight-alpha RGBA, exactly `gw * gh * 4` bytes. See-through where nothing is drawn.
    fn draw(&self, doc: &Value, shapes: &[Value], gw: usize, gh: usize, pixel_size: f64) -> Vec<u8>;
    /// Moves every colour to the nearest one of the document's palette (a layer that keeps to its palette). The pixels and how many moved.
    fn to_palette(&self, doc: &Value, pixels: Vec<u8>) -> (Vec<u8>, usize);
}

/// What a paste across kinds changed that is worth saying (`ConvertNotes`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// Pixels that were part see-through and became solid or clear.
    pub softened: usize,
    /// Drawings with shapes past the page edge.
    pub off_page: usize,
}

/// `PictureSymbol`: a picture of pixels as something a vector layer can hold.
#[derive(Clone, Debug)]
pub struct PictureSymbol {
    pub symbol_id: String,
    pub symbol: Value,
    /// The pixels of the picture, as the drawing inside the symbol.
    pub drawing: Value,
    pub instance: Value,
    /// The bytes of that drawing.
    pub blob: BlobCopy,
}

/// `pictureSymbol`: a symbol with one pixel layer inside it, and an instance to place. `pixels` is the whole art grid (`gw` x `gh`, art
/// pixels of `pixel_size` page units). Only the part that shows goes in, and the symbol turns and resizes around its middle. None when
/// nothing shows.
pub fn picture_symbol(pixels: &[u8], gw: usize, gh: usize, pixel_size: f64, name: &str, locked_palette: bool) -> Option<PictureSymbol> {
    let t = trim(pixels, gw, gh, 0, 0);
    if t.is_blank() {
        return None;
    }
    let id = uid("p");
    let key = made_key();
    let mut drawing = json!({"id": id, "kind": "pixel", "width": t.width, "height": t.height, "pixels": {"$blob": key}});
    if t.x != 0 {
        drawing["x"] = json!(t.x);
    }
    if t.y != 0 {
        drawing["y"] = json!(t.y);
    }
    let origin = ((t.x as f64 + t.width as f64 / 2.0) * pixel_size, (t.y as f64 + t.height as f64 / 2.0) * pixel_size);
    let mut inner = json!({"id": uid("l"), "name": "Layer 1", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": crate::jv::num(pixel_size)});
    if locked_palette {
        inner["paletteLock"] = Value::Bool(true);
    }
    inner["cels"] = json!([{"id": uid("c"), "start": 0, "length": 1, "drawingId": id}]);
    let symbol_id = uid("y");
    let symbol = json!({"id": symbol_id, "name": name, "layers": [inner], "length": 1, "origin": {"x": crate::jv::num(origin.0), "y": crate::jv::num(origin.1)}});
    let instance = new_instance(&symbol_id, origin);
    Some(PictureSymbol { symbol_id, symbol, drawing, instance, blob: BlobCopy::made(key, t.pixels) })
}

/// `keyConverter`: converts clip drawings for `pasteClip`, reading from `doc` (the document as it is before the paste) and adding up
/// what it changed.
pub struct KeyConverter<'a> {
    pub doc: &'a Value,
    pub kinds: &'a ShapeKinds,
    pub raster: &'a dyn Raster,
    pub notes: Notes,
    names: Vec<String>,
}

impl<'a> KeyConverter<'a> {
    pub fn new(doc: &'a Value, kinds: &'a ShapeKinds, raster: &'a dyn Raster) -> KeyConverter<'a> {
        KeyConverter { doc, kinds, raster, notes: Notes::default(), names: Vec::new() }
    }

    /// One clip drawing for a layer of the other kind, or None when it isn't a pair of kinds this turns into one another.
    pub fn convert(&mut self, clip: &FrameClip, di: usize, from: &ClipLayer, to: &Value, block: &Block) -> Option<Converted> {
        let d = &clip.drawings[di];
        let to_kind = s_or_empty(to, "kind");
        if s(d, "kind") == Some("vector") && to_kind == "pixel" {
            return Some(self.to_pixels(d, to));
        }
        if s(d, "kind") == Some("pixel") && to_kind == "vector" {
            let (gw, gh) = from.grid?;
            return Some(self.to_picture(block, (gw as usize, gh as usize), from.pixel_size.unwrap_or(1.0)));
        }
        None
    }

    /// Shapes as pixels on a layer's art grid (`shapesToPixels`): each art pixel is `pixelSize` page units, drawn without smoothing (an
    /// art pixel is more than half covered or it is clear), and, when the layer's palette is locked, snapped to the nearest palette
    /// colour. The shapes stay where they were on the page.
    fn to_pixels(&mut self, d: &Value, to: &Value) -> Converted {
        let (gw, gh) = pixel_grid(self.doc, to);
        let (gw, gh, ps) = (gw as usize, gh as usize, f(to, "pixelSize"));
        let shapes = list(d, "shapes");
        // Today's draws them in a document of their own with one layer, which takes a drawing, a layer and a key's ids; they are taken
        // here too so every id after comes out the same.
        let _ = (uid("v"), uid("l"), uid("c"));
        let drawn = self.raster.draw(self.doc, shapes, gw, gh, ps);
        let (hard, softened) = harden_edges(&drawn, 128);
        let pixels = if has(to, "paletteLock") { self.raster.to_palette(self.doc, hard).0 } else { hard };
        let off_page = crate::shape_geom::shapes_bounds(self.doc, self.kinds, shapes).is_some_and(|b| {
            let (w, h) = (gw as f64 * ps, gh as f64 * ps);
            b.x < -0.5 || b.y < -0.5 || b.x + b.w > w + 0.5 || b.y + b.h > h + 0.5
        });
        self.notes.softened += softened;
        if off_page {
            self.notes.off_page += 1;
        }
        let id = uid("p");
        let key = made_key();
        let (drawing, t) = drawing_from_grid(&id, &key, &pixels, gw, gh);
        Converted { drawing, blobs: vec![BlobCopy::made(key, t.pixels)], ..Default::default() }
    }

    /// A pixel drawing as a vector drawing holding one picture: a symbol with a pixel layer inside.
    fn to_picture(&mut self, block: &Block, grid: (usize, usize), pixel_size: f64) -> Converted {
        let mut name = free_symbol_name(self.doc, "Picture");
        let mut i = 2;
        while self.names.contains(&name) {
            name = format!("Picture {}", i + 1);
            i += 1;
        }
        self.names.push(name.clone());
        let px = place_on_grid(block, grid.0, grid.1);
        match picture_symbol(&px, grid.0, grid.1, pixel_size, &name, false) {
            // A drawing with nothing showing becomes an empty vector drawing, so the key still lands.
            None => Converted { drawing: json!({"id": uid("v"), "kind": "vector", "shapes": []}), ..Default::default() },
            Some(sym) => Converted {
                drawing: json!({"id": uid("v"), "kind": "vector", "shapes": [sym.instance]}),
                symbols: vec![(sym.symbol_id.clone(), sym.symbol.clone())],
                drawings: vec![sym.drawing.clone()],
                blobs: vec![sym.blob.clone()],
            },
        }
    }
}

/// `sayConverted`: what a paste across kinds says it changed, in plain words.
pub fn say_converted(conv: &[(String, String, usize)], notes: &Notes) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (from, to, count) in conv {
        let n = if *count == 1 { "a drawing".to_string() } else { format!("{count} drawings") };
        if from == "vector" && to == "pixel" {
            parts.push(format!("Turned {n} into pixels: curves became hard-edged pixels on this layer's grid, and they won't turn back into curves"));
        } else if from == "pixel" && to == "vector" {
            parts.push(format!("Turned {n} into {}: they stay pixels, and you can move, turn and resize them", if *count == 1 { "a picture" } else { "pictures" }));
        }
    }
    if notes.off_page > 0 {
        parts.push("anything past the page edge was left out".into());
    }
    if parts.is_empty() { String::new() } else { format!("{}.", parts.join("; ")) }
}
