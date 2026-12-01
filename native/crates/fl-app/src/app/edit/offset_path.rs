//! A shape a few pixels bigger or smaller all the way round (`src/geometry/offset.ts`): what Grow and Shrink do to picked shapes. It grows or
//! shrinks the area the shape covers by laying a band of twice the distance along its edge, then joins or cuts that band, so the corners come
//! out round or sharp as asked. Pure, on the plain shape values the document holds.

use crate::app::draw::shapes::with_env;
use fl_format::types::{LineCap, LineJoin, Shape, SubPath};
use fl_geom::boolean::{combinable, cover_of, geom_to_sub_paths, wear_look, SubPathOptions};
use fl_geom::merge::{difference, geom_area, item, line_area, union, Geom};
use serde_json::Value;
use std::collections::HashSet;

/// The furthest an offset goes, in document pixels. Past this a shape is gone or a blob.
pub const MAX_OFFSET: f64 = 200.0;
/// Smaller than this is not an offset at all.
const MIN_OFFSET: f64 = 0.05;
/// Anything smaller than this (square pixels) is a speck left over, not a shape.
const SPECK: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
    Round,
    Sharp,
}

/// The area `g` covers, grown by `d` pixels all round (`d` above 0) or shrunk (`d` below 0). None when it can't be worked out; an empty
/// geometry comes back for a shape that shrank away.
pub fn offset_geom(g: &Geom, d: f64, corners: Corners) -> Option<Geom> {
    if g.is_empty() {
        return Some(Vec::new());
    }
    if !d.is_finite() || d.abs() < MIN_OFFSET {
        return Some(g.clone());
    }
    let r = MAX_OFFSET.min(d.abs());
    let mut bands: Vec<Geom> = Vec::new();
    for poly in g {
        for ring in poly {
            // A ring repeats its first point at the end; the band wants it once.
            let pts = if ring.len() > 1 && ring[0] == ring[ring.len() - 1] { &ring[..ring.len() - 1] } else { &ring[..] };
            if pts.len() < 3 {
                continue;
            }
            let b = line_area(pts, true, r * 2.0, &if corners == Corners::Sharp { LineJoin::Miter } else { LineJoin::Round }, &LineCap::Butt);
            if !b.is_empty() {
                bands.push(b);
            }
        }
    }
    if bands.is_empty() {
        return Some(g.clone());
    }
    let band = if bands.len() == 1 { bands.remove(0) } else { union(&bands[0], &bands[1..])? };
    if d > 0.0 {
        union(g, &[band])
    } else {
        difference(g, &[band])
    }
}

/// The subpaths of an offset copy of one shape, or None when nothing is left (or it can't be worked out).
fn offset_paths(shape: &Shape, d: f64, corners: Corners) -> Option<Vec<SubPath>> {
    if !combinable(shape) {
        return None;
    }
    let it = item(shape.clone());
    let cover = with_env(|env| cover_of(&it, env));
    if cover.is_empty() {
        return None;
    }
    let out = offset_geom(&cover, d, corners)?;
    if out.is_empty() || geom_area(&out) < SPECK {
        return None;
    }
    let paths = geom_to_sub_paths(&out, &SubPathOptions { min_area: Some(SPECK), ..Default::default() });
    (!paths.is_empty()).then_some(paths)
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    None,
    Gone,
}

/// What happens to the original: a copy goes beside it (behind it when growing, in front when shrinking), or the shape itself changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Copy,
    Replace,
}

pub struct Offset {
    pub shapes: Vec<Value>,
    /// The shapes that came out, to pick afterwards.
    pub ids: Vec<String>,
    pub made: usize,
    pub gone: usize,
    pub skipped: usize,
}

/// Offsets every picked shape by `d` pixels (above 0 out, below 0 in), each replaced by its offset copy, wearing the original's colours and
/// outline. A problem comes back when nothing was made.
pub fn offset_shapes_replace(shapes: &[Value], ids: &HashSet<String>, d: f64, corners: Corners) -> Result<Offset, Problem> {
    offset_shapes(shapes, ids, d, corners, Keep::Replace)
}

/// `offsetShapes`: the same, and with `Keep::Copy` the offset shape is a new one beside the original.
pub fn offset_shapes(shapes: &[Value], ids: &HashSet<String>, d: f64, corners: Corners, keep: Keep) -> Result<Offset, Problem> {
    let mut out = Vec::with_capacity(shapes.len());
    let mut new_ids: Vec<String> = Vec::new();
    let (mut made, mut gone, mut skipped) = (0, 0, 0);
    for v in shapes {
        let id = v.get("id").and_then(Value::as_str).unwrap_or("");
        if !ids.contains(id) {
            out.push(v.clone());
            continue;
        }
        let Ok(shape) = serde_json::from_value::<Shape>(v.clone()) else {
            skipped += 1;
            out.push(v.clone());
            continue;
        };
        if !combinable(&shape) {
            skipped += 1;
            out.push(v.clone());
            continue;
        }
        match offset_paths(&shape, d, corners) {
            None => {
                gone += 1;
                out.push(v.clone());
            }
            Some(paths) => {
                made += 1;
                let mut copy = crate::app::draw::stroke::norm(serde_json::to_value(Shape::Path(wear_look(&shape, paths))).unwrap_or(Value::Null));
                if keep == Keep::Replace {
                    new_ids.push(id.to_string());
                    out.push(copy);
                    continue;
                }
                let fresh = fl_doc::doc::uid("");
                copy["id"] = Value::String(fresh.clone());
                new_ids.push(fresh);
                if d > 0.0 {
                    out.push(copy);
                    out.push(v.clone());
                } else {
                    out.push(v.clone());
                    out.push(copy);
                }
            }
        }
    }
    if made == 0 {
        return Err(if gone > 0 { Problem::Gone } else { Problem::None });
    }
    Ok(Offset { shapes: out, ids: new_ids, made, gone, skipped })
}

/// "Made 2 shapes 4 px bigger." (`offsetWords.done`)
pub fn done_words(o: &Offset, d: f64) -> String {
    let n = format!("{} shape{}", o.made, if o.made == 1 { "" } else { "s" });
    let way = if d > 0.0 { "bigger" } else { "smaller" };
    let left = if o.gone > 0 { format!(" {} shrank away to nothing and was left as it was.", o.gone) } else { String::new() };
    let skipped = if o.skipped > 0 { format!(" {} symbol{} or text left alone.", o.skipped, if o.skipped == 1 { "" } else { "s" }) } else { String::new() };
    format!("Made {n} {} px {way}.{left}{skipped}", fl_doc::edit_ops::plain_number(d.abs()))
}

pub fn problem_words(p: &Problem, d: f64) -> &'static str {
    match p {
        Problem::Gone if d < 0.0 => "That much would shrink the shape away to nothing. Try a smaller distance.",
        Problem::Gone => "That distance can\u{2019}t be worked out for this shape. Try a smaller one.",
        Problem::None => "Pick a shape first. Symbols, text and particles have no outline to copy.",
    }
}
