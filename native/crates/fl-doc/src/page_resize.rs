//! Changing the page's size, two ways (`src/canvas/resize.ts`): make room round the artwork (canvas size, with an anchor), or scale
//! everything with the page (image size). Pure: they take a document and give back a new one, so the store can swap the parts in as one
//! undo step. Vector shapes, cameras, bones, in-between paths, guides and the pixel sizes inside effects follow the change. Pixel and tile
//! layers are not resized here (`has_pixel_art` says when a document has them): their grids come with the pixel work.

use crate::edit_ops::{anchor_offset, clamp_size};
use crate::jv::{f, list, s};
use crate::shape_geom::{carry_repeat, transform_shape};
use crate::shape_kinds::ShapeKinds;
use fl_geom::matrix::{scale_by, translate, Matrix};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// True when the document has pixel or tile layers, which scale in whole steps and are not resized here.
pub fn has_pixel_art(doc: &Value) -> bool {
    list(doc, "layers").iter().any(|l| matches!(s(l, "kind"), Some("pixel" | "tilemap")))
}

/// The pixels an effect's number is measured in, so it scales with the artwork (`EFFECTS` in `effects/model.ts`).
fn px_params(kind: &str) -> &'static [&'static str] {
    match kind {
        "blur" => &["radius"],
        "glow" => &["size"],
        "shadow" => &["x", "y", "softness"],
        "outline" => &["width"],
        "pixelate" => &["size"],
        "grain" => &["size"],
        "wave" => &["amount", "length"],
        "fringe" => &["distance"],
        "motionblur" => &["length"],
        _ => &[],
    }
}

fn scale_effects(effects: &[Value], k: f64) -> Vec<Value> {
    effects
        .iter()
        .map(|e| {
            let px = px_params(s(e, "kind").unwrap_or(""));
            if px.is_empty() {
                return e.clone();
            }
            let mut out = e.clone();
            if let Some(vals) = out.get_mut("values").and_then(Value::as_object_mut) {
                for key in px {
                    if let Some(v) = vals.get(*key).and_then(Value::as_f64) {
                        vals.insert((*key).into(), json!(v * k));
                    }
                }
            }
            if let Some(keys) = out.get_mut("keys").and_then(Value::as_array_mut) {
                for kf in keys {
                    if let Some(vals) = kf.get_mut("values").and_then(Value::as_object_mut) {
                        for (n, v) in vals.iter_mut() {
                            if px.contains(&n.as_str()) {
                                if let Some(x) = v.as_f64() {
                                    *v = json!(x * k);
                                }
                            }
                        }
                    }
                }
            }
            out
        })
        .collect()
}

fn map_xy(m: &Matrix, p: &Value) -> Value {
    json!({"x": m[0] * f(p, "x") + m[2] * f(p, "y") + m[4], "y": m[1] * f(p, "x") + m[3] * f(p, "y") + m[5]})
}

fn map_point(m: &Matrix, p: &Value) -> Value {
    let mut out = p.clone();
    let q = map_xy(m, p);
    out["x"] = q["x"].clone();
    out["y"] = q["y"].clone();
    for c in ["c1", "c2"] {
        if p.get(c).is_some_and(|v| !v.is_null()) {
            out[c] = map_xy(m, &p[c]);
        }
    }
    out
}

fn map_shape(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix) -> Value {
    if s(sh, "type") != Some("instance") {
        return carry_repeat(&transform_shape(doc, kinds, sh, m), m);
    }
    // Instances are done here so no symbol lookup is needed (only scale and move ever reach this).
    let mut out = sh.clone();
    let t = &sh["transform"];
    out["transform"]["x"] = json!(m[0] * f(t, "x") + m[4]);
    out["transform"]["y"] = json!(m[3] * f(t, "y") + m[5]);
    out["transform"]["scaleX"] = json!(f(t, "scaleX") * m[0]);
    out["transform"]["scaleY"] = json!(f(t, "scaleY") * m[3]);
    out
}

fn map_cels(cels: &[Value], m: &Matrix) -> Option<Vec<Value>> {
    let touched = |c: &Value| c.get("tween").is_some_and(|t| t.get("path").is_some_and(|p| !p.is_null()) || t.get("hints").is_some_and(|h| !h.is_null()));
    if !cels.iter().any(touched) {
        return None;
    }
    Some(
        cels.iter()
            .map(|c| {
                if !touched(c) {
                    return c.clone();
                }
                let mut out = c.clone();
                let tween = &mut out["tween"];
                if let Some(pts) = tween.get("path").and_then(|p| p.get("points")).and_then(Value::as_array).cloned() {
                    tween["path"]["points"] = Value::Array(pts.iter().map(|p| map_point(m, p)).collect());
                }
                if let Some(h) = tween.get("hints").and_then(Value::as_array).cloned() {
                    tween["hints"] = Value::Array(
                        h.iter()
                            .map(|x| {
                                let mut o = x.clone();
                                o["from"] = map_xy(m, &x["from"]);
                                o["to"] = map_xy(m, &x["to"]);
                                o
                            })
                            .collect(),
                    );
                }
                out
            })
            .collect(),
    )
}

/// Stage layers with their own geometry (bones, skin meshes, motion paths) moved by the matrix.
fn map_layers(layers: &[Value], m: &Matrix, k: f64) -> Vec<Value> {
    layers
        .iter()
        .map(|l| {
            let mut out = l.clone();
            if let Some(cels) = map_cels(list(l, "cels"), m) {
                out["cels"] = Value::Array(cels);
            }
            if s(l, "kind") == Some("vector") {
                if let Some(rig) = l.get("rig").filter(|r| !r.is_null()) {
                    let scale_pose = |p: &Value| -> Value {
                        let mut o = Map::new();
                        if let Some(src) = p.as_object() {
                            for (id, b) in src {
                                let mut nb = b.clone();
                                if let Some(x) = b.get("x").and_then(Value::as_f64) {
                                    nb["x"] = json!(x * m[0]);
                                }
                                if let Some(y) = b.get("y").and_then(Value::as_f64) {
                                    nb["y"] = json!(y * m[3]);
                                }
                                o.insert(id.clone(), nb);
                            }
                        }
                        Value::Object(o)
                    };
                    let mut r = rig.clone();
                    r["bones"] = Value::Array(
                        list(rig, "bones")
                            .iter()
                            .map(|b| {
                                let mut nb = b.clone();
                                let q = map_xy(m, b);
                                nb["x"] = q["x"].clone();
                                nb["y"] = q["y"].clone();
                                nb["length"] = json!(f(b, "length") * k);
                                nb
                            })
                            .collect(),
                    );
                    if rig.get("poses").is_some_and(|p| !p.is_null()) {
                        r["poses"] = Value::Array(
                            list(rig, "poses")
                                .iter()
                                .map(|p| {
                                    let mut np = p.clone();
                                    np["pose"] = scale_pose(&p["pose"]);
                                    np
                                })
                                .collect(),
                        );
                    }
                    out["rig"] = r;
                }
            }
            if let Some(mesh) = l.get("bind").and_then(|b| b.get("mesh")).filter(|x| !x.is_null()) {
                let pts: Vec<Value> = list(mesh, "points").iter().enumerate().map(|(i, v)| json!(if i % 2 == 1 { m[3] * v.as_f64().unwrap_or(0.0) + m[5] } else { m[0] * v.as_f64().unwrap_or(0.0) + m[4] })).collect();
                out["bind"]["mesh"]["points"] = Value::Array(pts);
            }
            if k != 1.0 && list(l, "effects").len() > 0 {
                out["effects"] = Value::Array(scale_effects(list(l, "effects"), k));
            }
            out
        })
        .collect()
}

fn map_guides(guides: Option<&Vec<Value>>, fx: impl Fn(f64) -> f64, fy: impl Fn(f64) -> f64) -> Option<Vec<Value>> {
    guides.map(|g| {
        g.iter()
            .map(|x| {
                let mut o = x.clone();
                o["at"] = json!(if s(x, "axis") == Some("x") { fx(f(x, "at")) } else { fy(f(x, "at")) });
                o
            })
            .collect()
    })
}

/// Which layer each drawing is shown on, and whether that is the stage (symbol space never moves).
fn on_stage(doc: &Value) -> HashMap<String, bool> {
    let mut map = HashMap::new();
    for l in list(doc, "layers") {
        for c in list(l, "cels") {
            if let Some(id) = s(c, "drawingId") {
                map.entry(id.to_string()).or_insert(true);
            }
        }
    }
    if let Some(symbols) = doc.get("symbols").and_then(Value::as_object) {
        for sym in symbols.values() {
            for l in list(sym, "layers") {
                for c in list(l, "cels") {
                    if let Some(id) = s(c, "drawingId") {
                        map.entry(id.to_string()).or_insert(false);
                    }
                }
            }
        }
    }
    map
}

/// What the change did that someone might want to know.
pub struct Resized {
    pub doc: Value,
    pub cropped: bool,
}

/// The page made `w` x `h`, with the artwork staying the size it is. The anchor says where the old page sits in the new one; anything
/// that ends up outside is kept on vector layers (it just isn't shown).
pub fn resize_canvas(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64, anchor: &str) -> Resized {
    let (w, h) = (clamp_size(w), clamp_size(h));
    let (ow, oh) = (f(doc, "width"), f(doc, "height"));
    let (dx, dy) = anchor_offset(ow, oh, w, h, anchor);
    let m = translate(dx, dy);
    let stage = on_stage(doc);
    let mut drawings = doc.get("drawings").cloned().unwrap_or_else(|| json!({}));
    if let Some(map) = drawings.as_object_mut() {
        for (id, d) in map.iter_mut() {
            if stage.get(id) != Some(&true) || (dx == 0.0 && dy == 0.0) {
                continue;
            }
            match s(d, "kind") {
                Some("vector") if !list(d, "shapes").is_empty() => d["shapes"] = Value::Array(list(d, "shapes").iter().map(|sh| map_shape(doc, kinds, sh, &m)).collect()),
                Some("camera") => {
                    d["view"]["x"] = json!(f(&d["view"], "x") + dx);
                    d["view"]["y"] = json!(f(&d["view"], "y") + dy);
                }
                _ => {}
            }
        }
    }
    let mut out = doc.clone();
    out["width"] = json!(w);
    out["height"] = json!(h);
    out["drawings"] = drawings;
    out["layers"] = Value::Array(map_layers(list(doc, "layers"), &m, 1.0));
    if let Some(g) = map_guides(doc.get("guides").and_then(Value::as_array), |x| x + dx, |y| y + dy) {
        out["guides"] = Value::Array(g);
    }
    Resized { doc: out, cropped: w < ow || h < oh }
}

/// The page made `w` x `h` with everything on it scaled to match.
pub fn scale_artwork(doc: &Value, kinds: &ShapeKinds, w: f64, h: f64) -> Resized {
    let (ow, oh) = (f(doc, "width"), f(doc, "height"));
    let kx = clamp_size(w) / ow;
    let ky = clamp_size(h) / oh;
    let (w, h) = (clamp_size(ow * kx), clamp_size(oh * ky));
    let k = (kx * ky).abs().sqrt();
    let m = scale_by(kx, ky);
    let stage = on_stage(doc);
    let mut drawings = doc.get("drawings").cloned().unwrap_or_else(|| json!({}));
    if let Some(map) = drawings.as_object_mut() {
        for (id, d) in map.iter_mut() {
            let Some(&is_stage) = stage.get(id) else { continue };
            if !is_stage {
                continue;
            }
            match s(d, "kind") {
                Some("vector") => {
                    if !list(d, "shapes").is_empty() {
                        d["shapes"] = Value::Array(list(d, "shapes").iter().map(|sh| map_shape(doc, kinds, sh, &m)).collect());
                    }
                    // Poses on bones layers hold moves as well as turns.
                    if let Some(pose) = d.get("pose").and_then(Value::as_object).cloned() {
                        let mut np = Map::new();
                        for (b, p) in pose {
                            let mut q = p.clone();
                            if let Some(x) = p.get("x").and_then(Value::as_f64) {
                                q["x"] = json!(x * kx);
                            }
                            if let Some(y) = p.get("y").and_then(Value::as_f64) {
                                q["y"] = json!(y * ky);
                            }
                            np.insert(b, q);
                        }
                        d["pose"] = Value::Object(np);
                    }
                }
                Some("camera") => {
                    d["view"]["x"] = json!(f(&d["view"], "x") * kx);
                    d["view"]["y"] = json!(f(&d["view"], "y") * ky);
                }
                _ => {}
            }
        }
    }
    let mut out = doc.clone();
    out["width"] = json!(w);
    out["height"] = json!(h);
    out["drawings"] = drawings;
    out["layers"] = Value::Array(map_layers(list(doc, "layers"), &m, k));
    if k != 1.0 {
        if let Some(folders) = doc.get("folders").and_then(Value::as_object) {
            let mut nf = Map::new();
            for (id, fo) in folders {
                let mut o = fo.clone();
                if !list(fo, "effects").is_empty() {
                    o["effects"] = Value::Array(scale_effects(list(fo, "effects"), k));
                }
                nf.insert(id.clone(), o);
            }
            out["folders"] = Value::Object(nf);
        }
    }
    if let Some(g) = map_guides(doc.get("guides").and_then(Value::as_array), |x| x * kx, |y| y * ky) {
        out["guides"] = Value::Array(g);
    }
    Resized { doc: out, cropped: false }
}

/// The notes a size change gets, in plain words.
pub const CROPPED_NOTE: &str = "Part of the drawing is now outside the page. Vector shapes are kept and come back if you make it bigger again; pixels outside are cut.";
