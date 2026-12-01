//! Letters as outlines: a shaped run becomes one path (skrifa draws each glyph unhinted, in the font's own units, and the run
//! scales and places them). Outlines are kept by font and glyph, and finished runs by what they say and how they are set.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use kurbo::{Affine, BezPath};
use skrifa::instance::{LocationRef, NormalizedCoord};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::types::F2Dot14;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use crate::shape::{shape_line, Face, FontSpec, Shaped};

/// What Skia leans a letter by when the font has no italic of its own (a quarter of its height).
const FAKE_ITALIC: f64 = 0.25;

struct Pen<'a>(&'a mut BezPath);

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0 as f64, cy0 as f64), (x as f64, y as f64));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0 as f64, cy0 as f64), (cx1 as f64, cy1 as f64), (x as f64, y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

type GlyphKey = (u64, u32, Vec<i16>, u32);

thread_local! {
    static GLYPHS: RefCell<HashMap<GlyphKey, Option<(Arc<BezPath>, f64)>>> = RefCell::new(HashMap::new());
    static RUNS: RefCell<HashMap<String, Arc<BezPath>>> = RefCell::new(HashMap::new());
}

/// A glyph's outline in the font's units (y up) and the font's units per em.
fn glyph_outline(face: &Face, id: u32) -> Option<(Arc<BezPath>, f64)> {
    let key: GlyphKey = (face.font.data.id(), face.font.index, face.coords.clone(), id);
    if let Some(hit) = GLYPHS.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = (|| {
        let font = FontRef::from_index(face.font.data.as_ref(), face.font.index).ok()?;
        let coords: Vec<NormalizedCoord> = face.coords.iter().map(|c| F2Dot14::from_bits(*c)).collect();
        let loc = LocationRef::new(&coords);
        let upem = font.metrics(skrifa::instance::Size::unscaled(), loc).units_per_em as f64;
        let glyph = font.outline_glyphs().get(GlyphId::new(id))?;
        let mut path = BezPath::new();
        glyph.draw(DrawSettings::unhinted(skrifa::instance::Size::unscaled(), loc), &mut Pen(&mut path)).ok()?;
        Some((Arc::new(path), upem.max(1.0)))
    })();
    GLYPHS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 20_000 {
            c.clear();
        }
        c.insert(key, made.clone());
    });
    made
}

/// A shaped run as a path in pixels, y down, its first baseline at y = 0 and its start at x = 0.
fn run_path(shaped: &Shaped, size: f64) -> BezPath {
    let mut out = BezPath::new();
    for g in &shaped.glyphs {
        let face = &shaped.faces[g.face];
        let Some((outline, upem)) = glyph_outline(face, g.id) else { continue };
        let k = size / upem;
        // Font units, y up: scale, lean when the font has no italic of its own, flip to y down, then move to the glyph's place.
        let lean = if face.skew != 0.0 { FAKE_ITALIC } else { 0.0 };
        let m = Affine::translate((g.x as f64, g.y as f64)) * Affine::scale_non_uniform(k, -k) * Affine::new([1.0, 0.0, lean, 1.0, 0.0, 0.0]);
        out.extend((m * &*outline).elements().iter().copied());
    }
    out
}

/// The outline of a line of text in a font, at its own origin (the left end of the baseline). Kept by what it says.
pub fn text_path(text: &str, spec: &FontSpec) -> Arc<BezPath> {
    let key = format!("{}\u{0}{}", spec.css(), text);
    if let Some(p) = RUNS.with(|c| c.borrow().get(&key).cloned()) {
        return p;
    }
    let shaped = shape_line(text, spec);
    let path = Arc::new(run_path(&shaped, spec.size.max(0.1)));
    RUNS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 6_000 {
            c.clear();
        }
        c.insert(key, path.clone());
    });
    path
}
