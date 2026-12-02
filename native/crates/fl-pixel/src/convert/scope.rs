//! How many frames a conversion reaches, and which drawings that means (`src/convert/scope.ts`). Layers and frame numbers in, a list out.

use fl_doc::jv::{f, f_or, has, list, s, s_or_empty};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FramesWhere {
    This,
    Clip,
    All,
}

impl FramesWhere {
    pub fn id(self) -> &'static str {
        match self {
            FramesWhere::This => "this",
            FramesWhere::Clip => "clip",
            FramesWhere::All => "all",
        }
    }

    pub fn of(id: &str) -> FramesWhere {
        match id {
            "clip" => FramesWhere::Clip,
            "all" => FramesWhere::All,
            _ => FramesWhere::This,
        }
    }
}

/// One drawing to convert: the stretch of frames it will hold on the new layer, and the frame to look at it on.
#[derive(Clone, Debug, PartialEq)]
pub struct Bake {
    /// The first frame it holds on the new layer.
    pub start: f64,
    pub length: f64,
    /// The frame the picture is taken at (the key itself, or the frame of an in-between).
    pub frame: f64,
    /// The drawing it comes from.
    pub drawing_id: String,
    /// Bakes with the same key give the same picture, so it is worked out once (a drawing held on two keys, say).
    pub key: String,
    /// Pixels into shapes: where the key was moved to, which the new key keeps. Shapes into pixels draw it into the picture instead.
    pub offset: Option<Value>,
}

/// A JavaScript number as text (a whole number has no point).
fn js(n: f64) -> String {
    if n == n.trunc() && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}

/// The drawings a conversion makes, per key of the layer. A vector key that tweens into the next one is baked frame by frame, since each
/// in-between is a different picture. `clip` (first and last frame) limits it to the frames of a clip.
pub fn bakes_for(layer: &Value, where_: FramesWhere, frame: f64, clip: Option<(f64, f64)>) -> Vec<Bake> {
    let vector = s(layer, "kind") == Some("vector");
    let pixel = s(layer, "kind") == Some("pixel");
    let per_frame = |c: &Value| vector && c.get("tween").is_some_and(|t| !t.is_null() && *t != Value::Bool(false));
    let mut out = Vec::new();
    // `from` to `to` are the frames of this key to bake, inclusive.
    let mut push = |c: &Value, from: f64, to: f64| {
        let id = s_or_empty(c, "drawingId");
        let offset = c.get("offset").filter(|o| !o.is_null());
        if per_frame(c) {
            let mut fr = from;
            while fr <= to {
                out.push(Bake { start: fr, length: 1.0, frame: fr, drawing_id: id.to_string(), key: format!("{id}@{}", js(fr)), offset: None });
                fr += 1.0;
            }
        } else {
            let key = match (offset, vector) {
                (Some(o), true) => format!("{id}~{},{}", js(f(o, "x")), js(f(o, "y"))),
                _ => id.to_string(),
            };
            out.push(Bake { start: from, length: to - from + 1.0, frame: f(c, "start"), drawing_id: id.to_string(), key, offset: if pixel { offset.cloned() } else { None } });
        }
    };
    let cels = list(layer, "cels");
    if where_ == FramesWhere::This {
        let Some(c) = cels.iter().find(|x| frame >= f(x, "start") && frame < f(x, "start") + f(x, "length")) else { return Vec::new() };
        if per_frame(c) {
            push(c, frame, frame);
        } else {
            push(c, f(c, "start"), f(c, "start") + f(c, "length") - 1.0);
        }
        return out;
    }
    for c in cels {
        let (cs, ce) = (f(c, "start"), f(c, "start") + f(c, "length") - 1.0);
        let a = if where_ == FramesWhere::Clip { cs.max(clip.map_or(0.0, |c| c.0)) } else { cs };
        let b = if where_ == FramesWhere::Clip { ce.min(clip.map_or(-1.0, |c| c.1)) } else { ce };
        if b >= a {
            push(c, a, b);
        }
    }
    out
}

/// The clip a frame is in (the clicked one when it holds the frame): its first and last frame, or none.
pub fn clip_around(clips: &[Value], frame: f64, clicked_id: Option<&str>) -> Option<(f64, f64)> {
    let clicked = clicked_id.and_then(|id| clips.iter().find(|c| s(c, "id") == Some(id)));
    if let Some(c) = clicked.filter(|c| frame >= f(c, "start") && frame <= f(c, "end")) {
        return Some((f(c, "start"), f(c, "end")));
    }
    clips.iter().find(|c| frame >= f(c, "start") && frame <= f(c, "end")).map(|c| (f(c, "start"), f(c, "end")))
}

/// How many different pictures a list of bakes makes.
pub fn picture_count(bakes: &[Bake]) -> usize {
    bakes.iter().map(|b| b.key.as_str()).collect::<std::collections::HashSet<_>>().len()
}

/// Every key of the layer is in the bakes, whole. When it is, the layer is wholly converted.
pub fn covers_layer(layer: &Value, bakes: &[Bake]) -> bool {
    let total: f64 = list(layer, "cels").iter().map(|c| f_or(c, "length", 0.0)).sum();
    total > 0.0 && bakes.iter().map(|b| b.length).sum::<f64>() >= total
}

/// Does this layer have anything to turn on any of its frames? (`hasArt`)
pub fn has_art(doc: &Value, layer: &Value) -> bool {
    let kind = s(layer, "kind");
    for c in list(layer, "cels") {
        let d = fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"));
        let Some(d) = d else { continue };
        let d = &*d;
        if kind == Some("vector") && s(d, "kind") == Some("vector") && !list(d, "shapes").is_empty() {
            return true;
        }
        if kind == Some("pixel") && s(d, "kind") == Some("pixel") && f(d, "width") > 0.0 && f(d, "height") > 0.0 {
            return true;
        }
    }
    false
}

/// Which way the layer can be turned: shapes into pixels, pixels into shapes, or neither (`wayFor`).
pub fn way_for(doc: &Value, layer: Option<&Value>) -> Option<super::Way> {
    let layer = layer?;
    let kind = s(layer, "kind")?;
    if (kind != "vector" && kind != "pixel") || !has_art(doc, layer) {
        return None;
    }
    let _ = has(layer, "id");
    Some(if kind == "vector" { super::Way::Pixels } else { super::Way::Shapes })
}
