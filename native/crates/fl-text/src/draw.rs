//! Drawing a text shape: what `drawText`, `textBounds` and `hitText` in `src/text/draw.ts` do, with outlines in place of the
//! canvas's `fillText`. A text shape comes out as a few pieces, each a path in the text's own space and the opacity it is filled
//! with; the caller puts the text's matrix on them and fills them in the text's colour.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use fl_doc::jv::{f_or, s};
use fl_doc::symbols::{transform_matrix, Mat};
use kurbo::{Affine, BezPath};
use serde_json::Value;

use crate::anim::{active_animators, glyph_looks, is_animated};
use crate::layout::{hit_glyphs, layout_text_in, Glyph, Rect, TextLayout};
use crate::outline::{colour_glyphs_in, text_path};
use crate::shape::measure;
use crate::style::TextStyle;

/// A text shape's style and where its letters go.
#[derive(Debug)]
pub struct Prepared {
    pub style: TextStyle,
    pub layout: TextLayout,
}

static CACHE: OnceLock<Mutex<HashMap<String, Arc<Prepared>>>> = OnceLock::new();

/// The layout of a text shape, kept by everything that changes it (not the shape itself, since posed copies differ).
pub fn prepared(shape: &Value) -> Arc<Prepared> {
    let on_path = shape.get("onPath").map(|p| p.to_string()).unwrap_or_default();
    let parts = shape.get("parts").map(|p| p.to_string()).unwrap_or_default();
    let key = format!(
        "{}\u{0}{}|{}|{}|{}|{}|{}|{}|{}|{parts}",
        s(shape, "text").unwrap_or(""),
        s(shape, "font").unwrap_or(""),
        f_or(shape, "size", 48.0),
        f_or(shape, "weight", 400.0),
        shape.get("italic").and_then(Value::as_bool).unwrap_or(false) as u8,
        s(shape, "align").unwrap_or("left"),
        shape.get("lineHeight").and_then(Value::as_f64).map(|v| v.to_string()).unwrap_or_default(),
        f_or(shape, "letterSpacing", 0.0),
        on_path
    ) + &format!("|{}", f_or(shape, "stretch", 100.0));
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(p) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return p.clone();
    }
    let style = TextStyle::from_value(shape);
    let specs = style.specs();
    let layout = layout_text_in(&style, &|t, st| measure(t, &specs[st]));
    let made = Arc::new(Prepared { style, layout });
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if c.len() > 400 {
        c.clear();
    }
    c.insert(key, made.clone());
    made
}

/// Forget layouts (a font finished loading or changed under us).
pub fn forget() {
    if let Some(c) = CACHE.get() {
        c.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
    crate::shape::forget_measures();
}

/// `textMatrix`.
pub fn text_matrix(shape: &Value) -> Mat {
    transform_matrix(&shape["transform"], (0.0, 0.0))
}

/// A path to fill and how opaque to fill it.
#[derive(Debug, Clone)]
pub struct Piece {
    pub path: BezPath,
    pub alpha: f64,
    /// Where its baseline starts in the text's space, and whether it is drawn upright: an upright piece's baseline is put on a whole
    /// pixel when the text is drawn without turning (the canvas does the same, for crisp lines).
    pub origin: (f64, f64),
    pub upright: bool,
    /// Its own colour, when its words have one (None: the text's colour).
    pub color: Option<String>,
}

/// The frame an animated text shape is posed at (frames since its key began; 0 when it was not posed).
pub fn posed_frame(shape: &Value) -> f64 {
    shape.get("posedFrame").and_then(Value::as_f64).unwrap_or(0.0)
}

fn at(path: &BezPath, m: Affine) -> BezPath {
    m * path
}

/// One run of text to draw: a line, or a letter when the letters go their own ways, with the matrix that puts it in the text's space.
struct Run {
    text: String,
    m: Affine,
    alpha: f64,
    origin: (f64, f64),
    upright: bool,
    /// The style it is set in (a place in `TextStyle::specs`).
    style: usize,
}

/// A straight line's letters as stretches of one style: where each starts, its words and its style. Text without parts is whole lines.
pub(crate) fn stretches(layout: &TextLayout, plain: bool) -> Vec<(f64, f64, String, usize)> {
    if plain {
        return layout.lines.iter().filter(|l| !l.text.is_empty()).map(|l| (l.x, l.y, l.text.clone(), 0)).collect();
    }
    let mut out: Vec<(f64, f64, String, usize)> = Vec::new();
    let mut last: Option<&Glyph> = None;
    for g in &layout.glyphs {
        match (last, out.last_mut()) {
            (Some(l), Some(o)) if l.line == g.line && l.style == g.style => o.2.push_str(&g.ch),
            _ => out.push((g.x, g.y, g.ch.clone(), g.style)),
        }
        last = Some(g);
    }
    out
}

/// The runs of a text shape, in its own space. Animated text needs its frame (`posedFrame`, from the poser).
fn runs(shape: &Value) -> Vec<Run> {
    let opacity = f_or(shape, "opacity", 1.0);
    if s(shape, "text").unwrap_or("").is_empty() || opacity <= 0.0 || opacity.is_nan() {
        return Vec::new();
    }
    let p = prepared(shape);
    let (style, layout) = (&p.style, &p.layout);
    let mut out: Vec<Run> = Vec::new();
    if !is_animated(shape) {
        if style.on_path.is_some() {
            // Each letter is turned to follow the curve.
            for g in layout.glyphs.iter().filter(|g| g.letter >= 0) {
                let m = Affine::translate((g.x, g.y)) * Affine::rotate(g.rot.unwrap_or(0.0));
                out.push(Run { text: g.ch.clone(), m, alpha: opacity, origin: (g.x, g.y), upright: g.rot.unwrap_or(0.0) == 0.0, style: g.style });
            }
        } else if style.letter_spacing == 0.0 {
            for (x, y, text, style) in stretches(layout, style.parts.is_empty()) {
                out.push(Run { text, m: Affine::translate((x, y)), alpha: opacity, origin: (x, y), upright: true, style });
            }
        } else {
            for g in layout.glyphs.iter().filter(|g| g.letter >= 0) {
                out.push(Run { text: g.ch.clone(), m: Affine::translate((g.x, g.y)), alpha: opacity, origin: (g.x, g.y), upright: true, style: g.style });
            }
        }
    } else {
        let animators = active_animators(shape);
        let looks = glyph_looks(&animators, layout, posed_frame(shape));
        for (g, l) in layout.glyphs.iter().zip(&looks) {
            if g.letter < 0 {
                continue;
            }
            let look = l.look;
            let a = opacity * look.opacity;
            if a <= 0.001 || look.scale == 0.0 {
                continue;
            }
            let turned = g.rot.is_some();
            let still = look.dx == 0.0 && look.dy == 0.0 && look.scale == 1.0 && look.rotation == 0.0;
            let mut m = Affine::IDENTITY;
            if !still {
                m = Affine::translate((l.cx + look.dx, l.cy + look.dy));
                if look.rotation != 0.0 {
                    m *= Affine::rotate(look.rotation * std::f64::consts::PI / 180.0);
                }
                if look.scale != 1.0 {
                    m *= Affine::scale(look.scale);
                }
                m *= Affine::translate((-l.cx, -l.cy));
            }
            m *= if turned { Affine::translate((g.x, g.y)) * Affine::rotate(g.rot.unwrap()) } else { Affine::translate((g.x, g.y)) };
            out.push(Run { text: g.ch.clone(), m, alpha: a.min(1.0), origin: (m.as_coeffs()[4], m.as_coeffs()[5]), upright: look.rotation == 0.0 && !turned, style: g.style });
        }
    }
    out
}

/// `drawText`: the pieces of a text shape in its own space.
pub fn pieces(shape: &Value) -> Vec<Piece> {
    let style = &prepared(shape).style;
    let (specs, colours) = (style.specs(), style.colours());
    runs(shape).into_iter().map(|r| Piece { path: at(&text_path(&r.text, &specs[r.style]), r.m), alpha: r.alpha, origin: r.origin, upright: r.upright, color: colours[r.style].clone() }).collect()
}

/// A colour picture of a letter (an emoji) to lay on the text: its pixels, and the matrix that takes them to the text's space.
#[derive(Debug, Clone)]
pub struct ColourPiece {
    pub rgba: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
    pub m: Affine,
    pub alpha: f64,
}

/// The colour letters of a text shape (the outlines of `pieces` have none of them: an emoji font holds pictures, not shapes).
pub fn colour_pieces(shape: &Value) -> Vec<ColourPiece> {
    let style = &prepared(shape).style;
    let (specs, colours) = (style.specs(), style.colours());
    let rgb = |c: Option<&str>| c.and_then(fl_doc::colour::parse_hex).map(|c| [c[0], c[1], c[2]]);
    let fg = rgb(s(shape, "color")).unwrap_or([0, 0, 0]);
    let mut out = Vec::new();
    for r in runs(shape) {
        let fg = rgb(colours[r.style].as_deref()).unwrap_or(fg);
        for g in colour_glyphs_in(&r.text, &specs[r.style], fg).iter() {
            out.push(ColourPiece { rgba: g.rgba.clone(), width: g.width, height: g.height, m: r.m * g.to_run, alpha: r.alpha });
        }
    }
    out
}

fn corners(b: &Rect) -> [(f64, f64); 4] {
    [(b.x, b.y), (b.x + b.w, b.y), (b.x, b.y + b.h), (b.x + b.w, b.y + b.h)]
}

/// The outline round a text's letters, when it has one: how far it reaches outside them (in the text's own units) and its colour.
pub fn outline_of(shape: &Value) -> Option<(f64, String)> {
    let w = shape.get("outlineWidth").and_then(Value::as_f64).filter(|w| w.is_finite() && *w > 0.0)?;
    let c = shape.get("outlineColor").and_then(Value::as_str).unwrap_or("#000000").to_string();
    Some((w.min(500.0), c))
}

/// `textBounds`: the text's box on the stage.
pub fn bounds(shape: &Value) -> Rect {
    let p = prepared(shape);
    let m = text_matrix(shape);
    let mut b = p.layout.bbox;
    if let Some((w, _)) = outline_of(shape) {
        b = Rect { x: b.x - w, y: b.y - w, w: b.w + 2.0 * w, h: b.h + 2.0 * w };
    }
    let pts = corners(&b).map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let x = pts.iter().fold(f64::INFINITY, |a, p| a.min(p.0));
    let y = pts.iter().fold(f64::INFINITY, |a, p| a.min(p.1));
    let x1 = pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.0));
    let y1 = pts.iter().fold(f64::NEG_INFINITY, |a, p| a.max(p.1));
    Rect { x, y, w: x1 - x, h: y1 - y }
}

/// `hitText`: is a stage point on the text's box (or, for words on a curve, on one of its letters)?
pub fn hit(shape: &Value, x: f64, y: f64, tol: f64) -> bool {
    let m = text_matrix(shape);
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 || det.is_nan() {
        return false;
    }
    let (dx, dy) = (x - m[4], y - m[5]);
    let lx = (m[3] * dx - m[2] * dy) / det;
    let ly = (-m[1] * dx + m[0] * dy) / det;
    let p = prepared(shape);
    let b = p.layout.bbox;
    let t = tol / f64::max(1e-6, f64::min(f_or(&shape["transform"], "scaleX", 1.0).abs(), f_or(&shape["transform"], "scaleY", 1.0).abs()));
    if p.style.on_path.is_some() {
        return hit_glyphs(&p.layout, lx, ly, t);
    }
    lx >= b.x - t && lx <= b.x + b.w + t && ly >= b.y - t && ly <= b.y + b.h + t
}

#[cfg(test)]
mod outline_bounds_tests {
    use super::*;

    #[test]
    fn an_outline_widens_the_text_box_by_its_width_each_side() {
        let plain = serde_json::json!({"type": "text", "text": "Hi", "font": "Nunito", "size": 40, "transform": {"x": 0, "y": 0, "rotation": 0, "scaleX": 1, "scaleY": 1}});
        let mut lined = plain.clone();
        lined["outlineWidth"] = serde_json::json!(5);
        assert_eq!(outline_of(&plain), None);
        assert_eq!(outline_of(&lined), Some((5.0, "#000000".to_string())));
        let (a, b) = (bounds(&plain), bounds(&lined));
        if a.w.is_finite() {
            assert!((b.w - a.w - 10.0).abs() < 1e-6 && (b.h - a.h - 10.0).abs() < 1e-6 && (a.x - b.x - 5.0).abs() < 1e-6, "{a:?} {b:?}");
        }
    }
}
