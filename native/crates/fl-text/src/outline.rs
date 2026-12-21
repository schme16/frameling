//! Letters as outlines: a shaped run becomes one path (skrifa draws each glyph unhinted, in the font's own units, and the run
//! scales and places them). Outlines are kept by font and glyph, and finished runs by what they say and how they are set.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use kurbo::{Affine, BezPath, PathEl, Point};
use skrifa::instance::{LocationRef, NormalizedCoord};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::types::F2Dot14;
use skrifa::{FontRef, GlyphId, MetadataProvider};

use skrifa::bitmap::{BitmapData, BitmapStrikes};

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

/// A letter that is a picture (an emoji): its pixels, and the matrix that takes them to the run's space (its first baseline at y = 0).
#[derive(Clone)]
pub struct ColourGlyph {
    pub rgba: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub to_run: Affine,
}

type Picture = Option<(Arc<Vec<u8>>, u32, u32, f64, f64, f64)>;

thread_local! {
    static PICTURES: RefCell<HashMap<(u64, u32, u32, u32), Picture>> = RefCell::new(HashMap::new());
    static COLOURS: RefCell<HashMap<String, Arc<Vec<ColourGlyph>>>> = RefCell::new(HashMap::new());
    static GLYPHS: RefCell<HashMap<GlyphKey, Option<(Arc<BezPath>, f64)>>> = RefCell::new(HashMap::new());
    static RUNS: RefCell<HashMap<String, Arc<BezPath>>> = RefCell::new(HashMap::new());
}

/// A letter thickened all round: every point of every contour moved out along the corner's bisector by half of `strength`, so each
/// stroke grows by `strength` and the letter stays centred. This is the shape Skia gives a fake bold (a stroke along the outline,
/// mitred), worked out the way FreeType's `FT_Outline_Embolden` does on the outline's own points, control points included (so y is
/// up and the outline is in font units). Chromium draws a bold the font lacks this way, and so does this.
pub fn embolden(path: &BezPath, strength: f64) -> BezPath {
    let half = strength / 2.0;
    if half == 0.0 {
        return path.clone();
    }
    // Every contour's points in order, and the shoelace area of all of them to know which way the outer contours turn.
    let mut contours: Vec<Vec<Point>> = Vec::new();
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => contours.push(vec![p]),
            PathEl::LineTo(p) => contours.last_mut().map(|c| c.push(p)).unwrap_or(()),
            PathEl::QuadTo(a, p) => contours.last_mut().map(|c| c.extend([a, p])).unwrap_or(()),
            PathEl::CurveTo(a, b, p) => contours.last_mut().map(|c| c.extend([a, b, p])).unwrap_or(()),
            PathEl::ClosePath => {}
        }
    }
    // A contour that ends on its own start has that point twice; it is one point.
    let unique: Vec<usize> = contours.iter().map(|c| if c.len() > 1 && c.last() == c.first() { c.len() - 1 } else { c.len() }).collect();
    let mut area = 0.0;
    for (c, &n) in contours.iter().zip(&unique) {
        for i in 0..n {
            let (a, b) = (c[i], c[(i + 1) % n]);
            area += a.x * b.y - b.x * a.y;
        }
    }
    // Clockwise (y up) is what TrueType draws its filled contours as; the other way is PostScript's.
    let truetype = area < 0.0;
    let mut moved: Vec<Vec<Point>> = Vec::new();
    for (c, &n) in contours.iter().zip(&unique) {
        let mut out: Vec<Point> = c.iter().map(|p| *p).collect();
        // The points that count: each of them with the one before and the one after that is not on top of it.
        let at = |i: usize, step: isize| -> Option<(usize, f64, f64, f64)> {
            let mut j = i;
            for _ in 0..n {
                j = ((j as isize + step).rem_euclid(n as isize)) as usize;
                let (dx, dy) = (c[j].x - c[i].x, c[j].y - c[i].y);
                let l = dx.hypot(dy);
                if l > 1e-9 {
                    return Some((j, dx / l, dy / l, l));
                }
            }
            None
        };
        for i in 0..n {
            if i > 0 && c[i] == c[i - 1] {
                out[i] = out[i - 1];
                continue;
            }
            let (Some((_, ix, iy, l_in)), Some((_, ox, oy, l_out))) = (at(i, -1), at(i, 1)) else { continue };
            // The way in points forward, so turn the step back.
            let (ix, iy) = (-ix, -iy);
            let d = ix * ox + iy * oy;
            if d > -0.9375 {
                let d = d + 1.0;
                let (mut sx, mut sy) = (iy + oy, ix + ox);
                if truetype {
                    sx = -sx;
                } else {
                    sy = -sy;
                }
                let mut q = ox * iy - oy * ix;
                if truetype {
                    q = -q;
                }
                let l = l_in.min(l_out);
                sx = if half * q <= l * d { sx * half / d } else { sx * l / q };
                sy = if half * q <= l * d { sy * half / d } else { sy * l / q };
                out[i] = Point::new(c[i].x + sx, c[i].y + sy);
            }
        }
        if unique[moved.len()] < c.len() {
            let first = out[0];
            *out.last_mut().unwrap() = first;
        }
        moved.push(out);
    }
    let mut result = BezPath::new();
    let (mut ci, mut pi) = (0usize, 0usize);
    let next = |ci: usize, pi: &mut usize| -> Point {
        let p = moved[ci][*pi];
        *pi += 1;
        p
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(_) => {
                ci = if result.elements().is_empty() { 0 } else { ci + 1 };
                pi = 0;
                result.move_to(next(ci, &mut pi));
            }
            PathEl::LineTo(_) => result.line_to(next(ci, &mut pi)),
            PathEl::QuadTo(..) => {
                let a = next(ci, &mut pi);
                let p = next(ci, &mut pi);
                result.quad_to(a, p);
            }
            PathEl::CurveTo(..) => {
                let a = next(ci, &mut pi);
                let b = next(ci, &mut pi);
                let p = next(ci, &mut pi);
                result.curve_to(a, b, p);
            }
            PathEl::ClosePath => result.close_path(),
        }
    }
    result
}

/// How much thicker Skia makes a letter for a bold the font lacks, in pixels: a stroke of a 24th of the size at 9 px and under, a 32nd
/// at 36 px and over, and in between along the line (`kStdFakeBoldInterp`). The letter grows by that much in every stroke.
pub fn fake_bold(size: f64) -> f64 {
    let t = ((size - 9.0) / 27.0).clamp(0.0, 1.0);
    size * (1.0 / 24.0 + t * (1.0 / 32.0 - 1.0 / 24.0))
}

/// A glyph's outline in the font's units (y up) and the font's units per em.
pub(crate) fn glyph_outline(face: &Face, id: u32) -> Option<(Arc<BezPath>, f64)> {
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
        let upem = upem.max(1.0);
        Some((Arc::new(path), upem))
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
        // A letter with colour layers is a picture (see `colour_glyphs`), not part of the one-colour outline.
        if crate::colr::has_layers(face, g.id) {
            continue;
        }
        let Some((outline, upem)) = glyph_outline(face, g.id) else { continue };
        let k = size / upem;
        // Font units, y up: scale, lean when the font has no italic of its own, flip to y down, then move to the glyph's place.
        let lean = if face.skew != 0.0 { FAKE_ITALIC } else { 0.0 };
        let outline = if face.embolden {
            Arc::new(embolden(&outline, fake_bold(size) / k))
        } else {
            outline
        };
        let m = Affine::translate((g.x as f64, g.y as f64)) * Affine::scale_non_uniform(k, -k) * Affine::new([1.0, 0.0, lean, 1.0, 0.0, 0.0]);
        out.extend((m * &*outline).elements().iter().copied());
    }
    out
}

/// The outline of a line of text in a font, at its own origin (the left end of the baseline). Kept by what it says.
pub fn text_path(text: &str, spec: &FontSpec) -> Arc<BezPath> {
    let key = format!("{}\u{0}{}", spec.cache_key(), text);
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

/// A glyph's picture from the font's own bitmaps (the strike nearest the size): pixels as straight RGBA, the pixel size they were made
/// at, and where their top left corner sits from the glyph's origin in those pixels (right, up).
fn glyph_picture(face: &Face, id: u32, size: f64) -> Picture {
    let key = (face.font.data.id(), face.font.index, id, size.round() as u32);
    if let Some(hit) = PICTURES.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made: Picture = (|| {
        let font = FontRef::from_index(face.font.data.as_ref(), face.font.index).ok()?;
        let strikes = BitmapStrikes::new(&font);
        let g = strikes.glyph_for_size(skrifa::instance::Size::new(size as f32), GlyphId::new(id))?;
        let (w, h) = (g.width, g.height);
        let rgba = match g.data {
            BitmapData::Png(bytes) => {
                let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
                dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
                let mut r = dec.read_info().ok()?;
                let mut buf = vec![0u8; r.output_buffer_size()?];
                let info = r.next_frame(&mut buf).ok()?;
                buf.truncate(info.buffer_size());
                let (w, h) = (info.width, info.height);
                let rgba: Vec<u8> = match info.color_type {
                    png::ColorType::Rgba => buf,
                    png::ColorType::Rgb => buf.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
                    _ => return None,
                };
                return Some((Arc::new(rgba), w, h, g.ppem_y as f64, (g.bearing_x + g.inner_bearing_x) as f64, (g.bearing_y + g.inner_bearing_y) as f64));
            }
            // Premultiplied, blue first.
            BitmapData::Bgra(bytes) => bytes
                .chunks(4)
                .flat_map(|p| {
                    let a = p[3] as f32 / 255.0;
                    let un = |c: u8| if a > 0.0 { ((c as f32 / a).round()).min(255.0) as u8 } else { 0 };
                    [un(p[2]), un(p[1]), un(p[0]), p[3]]
                })
                .collect::<Vec<u8>>(),
            BitmapData::Mask(_) => return None,
        };
        Some((Arc::new(rgba), w, h, g.ppem_y as f64, (g.bearing_x + g.inner_bearing_x) as f64, (g.bearing_y + g.inner_bearing_y) as f64))
    })();
    PICTURES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 2_000 {
            c.clear();
        }
        c.insert(key, made.clone());
    });
    made
}

/// The letters of a line that are colour pictures (emoji), placed as the run's glyphs are. Kept by what the run says.
pub fn colour_glyphs(text: &str, spec: &FontSpec) -> Arc<Vec<ColourGlyph>> {
    colour_glyphs_in(text, spec, [0, 0, 0])
}

/// The same, with the text's own colour `fg` for the layers of a colour font that ask for it.
pub fn colour_glyphs_in(text: &str, spec: &FontSpec, fg: [u8; 3]) -> Arc<Vec<ColourGlyph>> {
    let key = format!("{}\u{0}{}\u{0}{:02x}{:02x}{:02x}", spec.cache_key(), text, fg[0], fg[1], fg[2]);
    if let Some(p) = COLOURS.with(|c| c.borrow().get(&key).cloned()) {
        return p;
    }
    let size = spec.size.max(0.1);
    let shaped = shape_line(text, spec);
    let mut out = Vec::new();
    for g in &shaped.glyphs {
        let face = &shaped.faces[g.face];
        // A letter drawn from colour layers (COLR) is a picture of them, whatever outline it also has.
        if crate::colr::has_layers(face, g.id) {
            if let Some(d) = crate::colr::draw_glyph(face, g.id, size, fg) {
                out.push(ColourGlyph { rgba: d.rgba.clone(), width: d.width, height: d.height, to_run: Affine::translate((g.x as f64, g.y as f64)) * d.to_letter(size) });
            }
            continue;
        }
        // A letter with an outline is drawn from it; only the ones without are looked up as pictures.
        if glyph_outline(face, g.id).is_some_and(|(p, _)| !p.elements().is_empty()) {
            continue;
        }
        let Some((rgba, width, height, ppem, left, top)) = glyph_picture(face, g.id, size) else { continue };
        let k = size / ppem.max(1.0);
        out.push(ColourGlyph { rgba, width, height, to_run: Affine::translate((g.x as f64 + left * k, g.y as f64 - top * k)) * Affine::scale(k) });
    }
    let out = Arc::new(out);
    COLOURS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 6_000 {
            c.clear();
        }
        c.insert(key, out.clone());
    });
    out
}
