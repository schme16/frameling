//! Small questions about a document, in plain functions, so quests read like sentences (`src/quests/predicates.ts`).

use fl_doc::doc::{blob_key, cel_at, layers};
use fl_format::load::Blobs;
use serde_json::Value;

/// The document and the bytes that go with it (the pixels of every pixel drawing).
#[derive(Clone, Copy)]
pub struct Doc<'a> {
    pub v: &'a Value,
    pub blobs: &'a Blobs,
}

fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// The drawing showing on a layer at `frame`, if any.
pub fn drawing_at<'a>(doc: &'a Value, layer: &Value, frame: f64) -> Option<fl_format::packed::Drawing<'a>> {
    let i = cel_at(layer, frame)?;
    let id = layer.get("cels")?.get(i)?.get("drawingId")?.as_str()?;
    fl_format::packed::drawing(doc, id)
}

/// The bytes of a pixel drawing, as far as the document knows them.
pub fn pixels_of<'a>(d: &Value, blobs: &'a Blobs) -> &'a [u8] {
    d.get("pixels").and_then(blob_key).and_then(|k| blobs.get(k)).map(Vec::as_slice).unwrap_or(&[])
}

fn alpha_count(px: &[u8]) -> usize {
    px.chunks_exact(4).filter(|p| p[3] > 0).count()
}

/// Does this drawing have anything on it?
pub fn drawing_has_ink(d: Option<&Value>, blobs: &Blobs) -> bool {
    let Some(d) = d else { return false };
    match str_of(d, "kind") {
        "vector" => !list(d, "shapes").is_empty(),
        "tilemap" => list(d, "cells").iter().any(|c| c.as_f64().is_some_and(|n| n != 0.0)),
        "camera" => false,
        _ => alpha_count(pixels_of(d, blobs)) > 0,
    }
}

/// How many pixels of a pixel drawing are painted (0 for other drawings).
pub fn painted_pixels(d: Option<&Value>, blobs: &Blobs) -> usize {
    match d {
        Some(d) if str_of(d, "kind") == "pixel" => alpha_count(pixels_of(d, blobs)),
        _ => 0,
    }
}

/// Is there anything drawn on any layer at this frame?
pub fn has_ink_at(doc: Doc, frame: f64) -> bool {
    layers(doc.v).iter().any(|l| drawing_has_ink(drawing_at(doc.v, l, frame).as_deref(), doc.blobs))
}

/// Does some layer have its own drawing on `frame`, different from the one on the frame before? (Not just a hold.)
pub fn own_drawing_at(doc: &Value, frame: f64) -> bool {
    if frame < 1.0 {
        return false;
    }
    layers(doc).iter().any(|l| {
        let (a, b) = (cel_at(l, frame - 1.0), cel_at(l, frame));
        match (a, b) {
            (Some(a), Some(b)) => {
                let cels = list(l, "cels");
                cels[a].get("drawingId") != cels[b].get("drawingId")
            }
            _ => false,
        }
    })
}

/// A drawing's shapes with their ids and origins left out, as text, so two copies compare as the same until something changes.
fn without_ids(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            out.push('{');
            for (k, x) in m {
                if k == "id" || k == "origin" {
                    continue;
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                without_ids(x, out);
                out.push(',');
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for x in a {
                without_ids(x, out);
                out.push(',');
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn same_shapes(a: &[Value], b: &[Value]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let (mut x, mut y) = (String::new(), String::new());
    for s in a {
        without_ids(s, &mut x);
    }
    for s in b {
        without_ids(s, &mut y);
    }
    x == y
}

fn n(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

/// Do two drawings look different? Ids don't count, so a copy is "the same" until something changes.
pub fn drawings_differ(a: Option<&Value>, b: Option<&Value>, blobs: &Blobs) -> bool {
    let (Some(a), Some(b)) = (a, b) else { return false };
    let (ka, kb) = (str_of(a, "kind"), str_of(b, "kind"));
    if ka != kb {
        return true;
    }
    if ka == "vector" {
        return !same_shapes(list(a, "shapes"), list(b, "shapes"));
    }
    if ka == "pixel" {
        let (pa, pb) = (pixels_of(a, blobs), pixels_of(b, blobs));
        if pa.len() != pb.len() || n(a, "width") != n(b, "width") || n(a, "x") != n(b, "x") || n(a, "y") != n(b, "y") {
            return true;
        }
        return pa != pb;
    }
    false
}

/// Has the drawing on `frame` been changed from the one just before it, with both holding something?
pub fn changed_from_previous(doc: Doc, frame: f64) -> bool {
    if frame < 1.0 {
        return false;
    }
    layers(doc.v).iter().any(|l| {
        let (a, b) = (drawing_at(doc.v, l, frame - 1.0), drawing_at(doc.v, l, frame));
        let (a, b) = (a.as_deref(), b.as_deref());
        let (Some(da), Some(db)) = (a, b) else { return false };
        // Not the same object: two cels holding one drawing are a hold, not a change.
        da.get("id") != db.get("id") && drawing_has_ink(a, doc.blobs) && drawing_has_ink(b, doc.blobs) && drawings_differ(a, b, doc.blobs)
    })
}

/// Is there a closed outline at this frame? A rectangle or ellipse (a closed path), or a hand-drawn line whose two ends meet (near enough for a
/// bucket to work, and big enough to be on purpose).
pub fn has_closed_shape_at(doc: &Value, frame: f64) -> bool {
    layers(doc).iter().any(|l| {
        let Some(d) = drawing_at(doc, l, frame).filter(|d| str_of(d, "kind") == "vector") else { return false };
        let d = &*d;
        list(d, "shapes").iter().any(|s| match str_of(s, "type") {
            "path" => list(s, "paths").iter().any(|p| p.get("closed").is_some_and(truthy) && list(p, "points").len() >= 3),
            "stroke" => {
                let pts = list(s, "points");
                if pts.len() < 8 {
                    return false;
                }
                let (first, last) = (&pts[0], &pts[pts.len() - 1]);
                let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
                for p in pts {
                    min_x = min_x.min(n(p, "x"));
                    max_x = max_x.max(n(p, "x"));
                    min_y = min_y.min(n(p, "y"));
                    max_y = max_y.max(n(p, "y"));
                }
                let size = (max_x - min_x).min(max_y - min_y);
                let gap = (n(first, "x") - n(last, "x")).hypot(n(first, "y") - n(last, "y"));
                let brush = s.get("brush").map(|b| n(b, "size")).unwrap_or(0.0);
                size >= 30.0 && gap <= (brush * 2.5).max(size * 0.15)
            }
            _ => false,
        })
    })
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(x) => x.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// "start:length" of every cel on every layer, to spot a hold being changed.
pub fn cel_signature(doc: &Value) -> String {
    let fmt = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { v.to_string() };
    layers(doc).iter().map(|l| list(l, "cels").iter().map(|c| format!("{}:{}", fmt(n(c, "start")), fmt(n(c, "length")))).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join("|")
}

/// The frame where the bouncing ball squashes: the marker called contact, or frame 9 (index 8) of the template.
pub fn squash_frame(doc: &Value) -> f64 {
    list(doc, "markers").iter().find(|m| str_of(m, "name") == "contact").map(|m| n(m, "frame")).unwrap_or(8.0)
}

pub fn is_bouncing_ball(doc: &Value) -> bool {
    str_of(doc, "name") == "Bouncing ball" && layers(doc).iter().any(|l| str_of(l, "name") == "Ball")
}

pub fn has_vector_layer(doc: &Value) -> bool {
    layers(doc).iter().any(|l| str_of(l, "kind") == "vector")
}

pub fn has_pixel_layer(doc: &Value) -> bool {
    layers(doc).iter().any(|l| str_of(l, "kind") == "pixel")
}

/// Painted pixels across every pixel drawing at this frame.
pub fn painted_at(doc: Doc, frame: f64) -> usize {
    layers(doc.v).iter().map(|l| painted_pixels(drawing_at(doc.v, l, frame).as_deref(), doc.blobs)).sum()
}
