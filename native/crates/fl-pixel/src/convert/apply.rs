//! Putting a conversion into the document (`src/convert/apply.ts`). Both directions are one function of a document, so the whole thing is one undo
//! step when it runs inside the store's update, and so it can be held to today's TypeScript on plain documents.

use super::scope::{covers_layer, Bake};
use fl_doc::boards::prune_drawings;
use fl_doc::doc::{new_pixel_layer, new_vector_layer, uid};
use fl_doc::jv::{f, list, s, s_or_empty};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lands {
    /// A new layer beside the original.
    Beside,
    /// In its place.
    Replace,
}

impl Lands {
    pub fn of(id: &str) -> Lands {
        if id == "replace" { Lands::Replace } else { Lands::Beside }
    }

    pub fn id(self) -> &'static str {
        match self {
            Lands::Beside => "beside",
            Lands::Replace => "replace",
        }
    }
}

/// What happened to the original, in plain words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Original {
    Hidden,
    Kept,
    Replaced,
    Emptied,
}

impl Original {
    pub fn id(self) -> &'static str {
        match self {
            Original::Hidden => "hidden",
            Original::Kept => "kept",
            Original::Replaced => "replaced",
            Original::Emptied => "emptied",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Applied {
    /// The layer the result is on.
    pub layer_id: String,
    /// The new shapes (when turning pixels into shapes), so they can be selected.
    pub shape_ids: Vec<String>,
    pub original: Original,
    /// The new layer's drawings, one per distinct picture.
    pub drawings: usize,
}

/// A block of pixels placed on the art grid, as a drawing holds it: where, how big, and what to store as its bytes (a blob reference in the app).
#[derive(Clone, Debug, PartialEq)]
pub struct Pic {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub pixels: Value,
}

/// `setPlaced`: writes a block into a drawing's fields (`x` and `y` are left out when 0, so a drawing at the corner stays as it was).
pub fn set_placed(d: &mut Value, p: &Pic) {
    let o = d.as_object_mut().expect("a drawing is an object");
    o.insert("width".into(), num(p.width));
    o.insert("height".into(), num(p.height));
    o.insert("pixels".into(), p.pixels.clone());
    for (k, v) in [("x", p.x), ("y", p.y)] {
        if v != 0.0 {
            o.insert(k.into(), num(v));
        } else {
            o.shift_remove(k);
        }
    }
}

/// A JSON number the way a JavaScript one would write (a whole number has no point).
fn num(n: f64) -> Value {
    if n == n.trunc() && n.abs() < 9e15 { json!(n as i64) } else { json!(n) }
}

/// The layer the result goes on: it behaves like the original (opacity, blend, effects, clipping, folder).
fn result_layer(src: &Value, kind: &str, pixel_size: f64, name: &str) -> Value {
    let mut l = if kind == "pixel" { new_pixel_layer(name, pixel_size) } else { new_vector_layer(name) };
    if f(src, "opacity") != 1.0 {
        l["opacity"] = src["opacity"].clone();
    }
    for k in ["blend", "effects", "clipToBelow", "mask", "folder", "depth", "label", "onion", "reference"] {
        if let Some(v) = src.get(k).filter(|v| !v.is_null()) {
            l[k] = v.clone();
        }
    }
    l
}

fn cels_for(bakes: &[Bake], id_for: &dyn Fn(&Bake) -> Option<String>) -> Vec<Value> {
    let mut out = Vec::new();
    for b in bakes {
        if let Some(drawing_id) = id_for(b) {
            let mut c = json!({"id": uid("c"), "start": num(b.start), "length": num(b.length), "drawingId": drawing_id});
            if let Some(o) = &b.offset {
                c["offset"] = o.clone();
            }
            out.push(c);
        }
    }
    out
}

/// `normaliseCels`: in order of where they start, with no empty ones.
fn normalise_cels(layer: &mut Value) {
    let mut cels: Vec<Value> = list(layer, "cels").to_vec();
    cels.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    cels.retain(|c| f(c, "length") > 0.0);
    layer["cels"] = Value::Array(cels);
}

/// Where a new layer goes, and what happens to the original afterwards.
fn place(doc: &mut Value, src_id: &str, made: Value, where_: Lands, emptied: bool, whole: bool, keep_name: &str) -> Original {
    let layers = doc["layers"].as_array_mut().expect("a document has layers");
    let i = layers.iter().position(|l| s(l, "id") == Some(src_id)).expect("the original is there");
    if where_ == Lands::Replace && emptied {
        let mut made = made;
        made["name"] = json!(keep_name);
        layers[i] = made;
        prune_drawings(doc);
        return Original::Replaced;
    }
    layers.insert(i + 1, made);
    if where_ == Lands::Replace {
        return Original::Emptied;
    }
    if whole {
        layers[i]["visible"] = json!(false);
        return Original::Hidden;
    }
    Original::Kept
}

pub struct ToPixels<'a> {
    pub layer_id: &'a str,
    pub bakes: &'a [Bake],
    pub where_: Lands,
    pub pixel_size: f64,
    /// The picture for each bake key.
    pub pictures: &'a HashMap<String, Pic>,
    /// Only these shapes were turned (the selection): they are the ones taken off the original when replacing.
    pub shape_ids: &'a [String],
    /// All of the layer is being turned, even though `bakes` is only a sample of it (a preview). Worked out from the bakes when missing.
    pub whole: Option<bool>,
}

/// Shapes into pixels: a new pixel layer with a drawing per picture, and the original hidden, kept or emptied. None when there is nothing to do.
pub fn apply_to_pixels(doc: &mut Value, o: &ToPixels) -> Option<Applied> {
    let src = list(doc, "layers").iter().find(|l| s(l, "id") == Some(o.layer_id))?.clone();
    if s(&src, "kind") != Some("vector") || o.bakes.is_empty() {
        return None;
    }
    let mut made = result_layer(&src, "pixel", o.pixel_size, &format!("{} (pixels)", s_or_empty(&src, "name")));
    let mut by_key: HashMap<String, String> = HashMap::new();
    for b in o.bakes {
        let Some(pic) = o.pictures.get(&b.key) else { continue };
        if by_key.contains_key(&b.key) {
            continue;
        }
        let mut d = json!({"id": uid("p"), "kind": "pixel", "width": 0, "height": 0, "pixels": Value::Null});
        set_placed(&mut d, pic);
        let id = s_or_empty(&d, "id").to_string();
        doc["drawings"][&id] = d;
        by_key.insert(b.key.clone(), id);
    }
    made["cels"] = Value::Array(cels_for(o.bakes, &|b| by_key.get(&b.key).cloned()));
    normalise_cels(&mut made);
    let picked: Option<std::collections::HashSet<&str>> = (!o.shape_ids.is_empty()).then(|| o.shape_ids.iter().map(String::as_str).collect());
    let mut emptied = false;
    if o.where_ == Lands::Replace {
        for id in unique_in_order(o.bakes.iter().map(|b| b.drawing_id.as_str())) {
            let Some(d) = fl_format::packed::drawing_mut(doc, id) else { continue };
            if s(d, "kind") != Some("vector") {
                continue;
            }
            let shapes: Vec<Value> = match &picked {
                Some(p) => list(d, "shapes").iter().filter(|x| !s(x, "id").is_some_and(|i| p.contains(i))).cloned().collect(),
                None => Vec::new(),
            };
            d["shapes"] = Value::Array(shapes);
        }
        emptied = list(&src, "cels").iter().all(|c| {
            let d = fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"));
            // The cels are read from the original layer as it was, but the drawings as they are now.
            d.as_deref().is_none_or(|d| s(d, "kind") != Some("vector") || (list(d, "shapes").is_empty() && list(d, "kept").is_empty()))
        });
    }
    let whole = picked.is_none() && o.whole.unwrap_or_else(|| covers_layer(&src, o.bakes));
    let original = place(doc, o.layer_id, made.clone(), o.where_, emptied, whole, s_or_empty(&src, "name"));
    Some(Applied { layer_id: s_or_empty(&made, "id").to_string(), shape_ids: Vec::new(), original, drawings: by_key.len() })
}

fn unique_in_order<'a>(it: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut seen = std::collections::HashSet::new();
    it.filter(|x| seen.insert(*x)).collect()
}

pub struct ToShapes<'a> {
    pub layer_id: &'a str,
    pub bakes: &'a [Bake],
    pub where_: Lands,
    /// The shapes for each bake key.
    pub traced: &'a HashMap<String, Vec<Value>>,
    /// With part of the picture turned (a mask), what each original drawing becomes when it is cleared (so the pixels that were turned are gone);
    /// without one, every original drawing is emptied. Keyed by drawing id.
    pub cleared: &'a HashMap<String, Pic>,
    /// Only part of the picture was turned.
    pub masked: bool,
    /// What an emptied drawing is (no pixels at all).
    pub empty: &'a Pic,
    pub whole: Option<bool>,
}

/// Pixels into shapes: a new vector layer with a drawing per picture, and the original hidden, kept or emptied. None when there is nothing to do.
pub fn apply_to_shapes(doc: &mut Value, o: &ToShapes) -> Option<Applied> {
    let src = list(doc, "layers").iter().find(|l| s(l, "id") == Some(o.layer_id))?.clone();
    if s(&src, "kind") != Some("pixel") || o.bakes.is_empty() {
        return None;
    }
    let mut made = result_layer(&src, "vector", 1.0, &format!("{} (shapes)", s_or_empty(&src, "name")));
    let mut by_key: HashMap<String, String> = HashMap::new();
    let mut shape_ids: Vec<String> = Vec::new();
    for b in o.bakes {
        let Some(shapes) = o.traced.get(&b.key) else { continue };
        if by_key.contains_key(&b.key) {
            continue;
        }
        let d = json!({"id": uid("v"), "kind": "vector", "shapes": shapes});
        let id = s_or_empty(&d, "id").to_string();
        doc["drawings"][&id] = d;
        by_key.insert(b.key.clone(), id);
        // The shapes of the first picture are the ones to select.
        if shape_ids.is_empty() {
            shape_ids.extend(shapes.iter().map(|x| s_or_empty(x, "id").to_string()));
        }
    }
    made["cels"] = Value::Array(cels_for(o.bakes, &|b| by_key.get(&b.key).cloned()));
    normalise_cels(&mut made);
    let mut emptied = false;
    if o.where_ == Lands::Replace {
        for id in unique_in_order(o.bakes.iter().map(|b| b.drawing_id.as_str())) {
            let Some(d) = doc["drawings"].get_mut(id) else { continue }; // a pixel drawing: never packed
            if s(d, "kind") != Some("pixel") {
                continue;
            }
            let pic = if o.masked { o.cleared.get(id).unwrap_or(o.empty) } else { o.empty };
            set_placed(d, pic);
        }
        emptied = list(&src, "cels").iter().all(|c| {
            let d = fl_format::packed::drawing(doc, s_or_empty(c, "drawingId"));
            d.as_deref().is_none_or(|d| s(d, "kind") != Some("pixel") || f(d, "width") == 0.0 || f(d, "height") == 0.0)
        });
    }
    let whole = !o.masked && o.whole.unwrap_or_else(|| covers_layer(&src, o.bakes));
    let original = place(doc, o.layer_id, made.clone(), o.where_, emptied, whole, s_or_empty(&src, "name"));
    Some(Applied { layer_id: s_or_empty(&made, "id").to_string(), shape_ids, original, drawings: by_key.len() })
}

/// What the person is told once it is done, in plain words.
pub fn done_words(way: super::Way, a: &Applied) -> String {
    let what = if way == super::Way::Pixels { "pixels" } else { "shapes" };
    let where_ = match a.original {
        Original::Hidden => "The original is hidden, not gone.",
        Original::Kept => "The original is still there underneath.",
        Original::Replaced => "It took the original’s place.",
        Original::Emptied => "It came out of the original.",
    };
    format!("Turned into {what}. {where_} Undo puts it all back.")
}
