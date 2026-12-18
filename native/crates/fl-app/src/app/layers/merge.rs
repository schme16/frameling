//! Merging layers: Merge down (the layer you draw on into the one below it) and Merge layers (every layer picked together), each one undo step.
//!
//! Plain vector layers merge into one vector layer: each frame's shapes are laid one layer over the next, bottom first, so they stay
//! editable, with each layer's see-through baked into its shapes. Anything a pile of shapes can't carry (a pixel layer, a blend, effects,
//! a clip, an offset or an in-between) merges into pixels instead, drawn by the renderer exactly as you see it, frame by frame. Hidden
//! layers don't show, so they are left alone; tile maps, cameras and masks can't merge, and locked layers say so.
//!
//! The planning is pure (`plan`, `segments`), so the tests need no window; the drawing of pixels goes through `fl_render`.

use crate::app::draw::dab::session::{trim_pixels, Placed};
use fl_doc::doc::{layers, uid};
use fl_doc::jv::{f, f_or, has, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_format::blobs::Blobs;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::Arc;

/// What the merged layer is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Shapes,
    Pixels,
}

/// A merge worked out before anything changes.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The layers that merge, bottom first; the bottom one's place, id and folder are the merged layer's.
    pub layers: Vec<Value>,
    pub way: Way,
    pub name: String,
    /// Hidden picked layers, left as they are.
    pub left_hidden: Vec<String>,
}

fn name_of(l: &Value) -> String {
    s_or_empty(l, "name").to_string()
}

/// Does this vector layer carry something a pile of shapes can't (a blend, effects, a clip, an offset or an in-between on a cel)?
fn needs_pixels(l: &Value, bottom: bool) -> bool {
    let blend = s(l, "blend").is_some_and(|b| b != "normal");
    let fx = list(l, "effects").iter().any(|e| e.get("enabled").and_then(Value::as_bool) != Some(false));
    // The bottom layer's own blend, effects and clip stay on the merged layer, so only the ones above count.
    let looks = !bottom && (blend || fx || has(l, "clipToBelow"));
    let cels = list(l, "cels").iter().any(|c| c.get("tween").is_some_and(|t| !t.is_null()) || c.get("offset").is_some_and(|o| !o.is_null() && (f(o, "x") != 0.0 || f(o, "y") != 0.0)));
    looks || cels
}

/// The layer under this one in the stack (Merge down's target), when there is one.
pub fn below(doc: &Value, id: &str) -> Option<String> {
    let ls = layers(doc);
    let i = ls.iter().position(|l| s(l, "id") == Some(id))?;
    (i > 0).then(|| s_or_empty(&ls[i - 1], "id").to_string())
}

/// Works out a merge of these layers (`down`: Merge down, which keeps the lower layer's name; else the top layer's, as Photoshop does), or
/// says in plain words why it can't.
pub fn plan(doc: &Value, ids: &[String], down: bool) -> Result<Plan, String> {
    let picked: Vec<&Value> = layers(doc).iter().filter(|l| s(l, "id").is_some_and(|i| ids.iter().any(|x| x == i))).collect();
    if down && picked.len() == 2 && !has(picked[0], "visible") {
        return Err(format!("\"{}\" is hidden. Show it to merge into it.", name_of(picked[0])));
    }
    let mut left_hidden = Vec::new();
    let mut keep: Vec<Value> = Vec::new();
    for l in picked {
        let kind = s(l, "kind").unwrap_or("vector");
        if !matches!(kind, "vector" | "pixel") {
            let what = if kind == "tilemap" { "a tile map" } else { "a camera layer" };
            return Err(format!("\"{}\" is {what}, which can't be merged.", name_of(l)));
        }
        if has(l, "mask") {
            return Err(format!("\"{}\" is a mask. Take the mask off first, then merge.", name_of(l)));
        }
        if has(l, "locked") {
            return Err(format!("\"{}\" is locked. Unlock it to merge.", name_of(l)));
        }
        if !has(l, "visible") {
            left_hidden.push(name_of(l));
            continue;
        }
        keep.push(l.clone());
    }
    if keep.len() < 2 {
        return Err(if down { "There is no layer below this one to merge into.".into() } else { "Pick two or more layers you can see to merge them.".into() });
    }
    let all_vector = keep.iter().all(|l| s(l, "kind").unwrap_or("vector") == "vector");
    let way = if all_vector && !keep.iter().enumerate().any(|(i, l)| needs_pixels(l, i == 0)) { Way::Shapes } else { Way::Pixels };
    let name = if down { name_of(&keep[0]) } else { name_of(keep.last().expect("two or more")) };
    Ok(Plan { layers: keep, way, name, left_hidden })
}

/// Where the merged layer's drawings change: every cel edge of every layer, as frame spans [start, end) that some layer has a drawing in.
pub fn segments(layers: &[Value]) -> Vec<(f64, f64)> {
    let cels: Vec<(f64, f64)> = layers.iter().flat_map(|l| list(l, "cels").iter().map(|c| (f(c, "start"), f(c, "start") + f_or(c, "length", 1.0).max(0.0)))).filter(|(a, b)| b > a).collect();
    let mut edges: Vec<f64> = cels.iter().flat_map(|(a, b)| [*a, *b]).collect();
    edges.sort_by(|a, b| a.total_cmp(b));
    edges.dedup();
    edges.windows(2).map(|w| (w[0], w[1])).filter(|(a, _)| cels.iter().any(|(s0, e0)| s0 <= a && a < e0)).collect()
}

/// The drawing a layer shows at a frame (unpacked when the file keeps it packed).
fn drawing_at<'a>(doc: &'a Value, l: &Value, frame: f64) -> Option<fl_format::packed::Drawing<'a>> {
    let c = fl_doc::doc::cel_at(l, frame).and_then(|i| list(l, "cels").get(i))?;
    fl_format::packed::drawing(doc, s(c, "drawingId")?)
}

/// One frame's shapes, layer over layer (bottom first), each layer's see-through baked in and clashing ids made new.
pub fn merged_shapes(doc: &Value, layers: &[Value], frame: f64) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for l in layers {
        let Some(d) = drawing_at(doc, l, frame).filter(|d| s(d, "kind") == Some("vector")) else { continue };
        let k = f_or(l, "opacity", 1.0);
        for sh in list(&d, "shapes") {
            let mut sh = sh.clone();
            if k != 1.0 {
                sh["opacity"] = json!(f_or(&sh, "opacity", 1.0) * k);
            }
            let id = s_or_empty(&sh, "id").to_string();
            if !seen.insert(id) {
                let fresh = uid("s");
                seen.insert(fresh.clone());
                sh["id"] = json!(fresh);
            }
            out.push(sh);
        }
    }
    out
}

/// One frame of the merging layers as pixels on the grid of `pixel_size`, drawn as you see them. None when nothing shows.
fn render_frame(doc: &Value, blobs: &Blobs, layers: &[Value], frame: f64, pixel_size: f64) -> Option<Placed> {
    let (gw, gh) = fl_pixel::convert::size::grid_of(f(doc, "width"), f(doc, "height"), pixel_size);
    let (w, h) = (gw as usize, gh as usize);
    let mut temp = doc.clone();
    temp["layers"] = Value::Array(
        layers
            .iter()
            .map(|l| {
                let mut l = l.clone();
                if let Some(o) = l.as_object_mut() {
                    o.shift_remove("folder");
                }
                l
            })
            .collect(),
    );
    temp["background"] = Value::Null;
    if let Some(o) = temp.as_object_mut() {
        o.shift_remove("folders");
    }
    let k = 1.0 / pixel_size;
    let view = fl_render::View { width: w as u32, height: h as u32, transform: [k, 0.0, 0.0, k, 0.0, 0.0] };
    let opts = fl_render::RenderOptions { background: false, include_hidden: false, camera: false, ..Default::default() };
    let scene = fl_render::build_scene_blobs(&temp, blobs, frame, &opts, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: true }).ok()?;
    if img.width as usize != w || img.height as usize != h || !img.rgba.chunks(4).any(|p| p[3] != 0) {
        return None;
    }
    Some(trim_pixels(img.rgba, w, h, 0, 0))
}

/// Merges as planned, as one undo step labelled `label`. Returns the merged layer's id.
pub fn merge(store: &mut Store, p: &Plan, label: &str) -> Option<String> {
    let doc = store.doc().clone();
    let bottom = &p.layers[0];
    let bottom_id = s_or_empty(bottom, "id").to_string();
    let spans = segments(&p.layers);
    // The merged layer: the bottom one, renamed, with new cels.
    let mut made = bottom.clone();
    made["name"] = json!(p.name);
    let mut drawings: Vec<Value> = Vec::new();
    let mut cels: Vec<Value> = Vec::new();
    match p.way {
        Way::Shapes => {
            made["opacity"] = json!(1);
            for (a, b) in &spans {
                let shapes = merged_shapes(&doc, &p.layers, *a);
                let id = uid("v");
                drawings.push(json!({"id": id, "kind": "vector", "shapes": shapes}));
                cels.push(json!({"id": uid("c"), "start": a, "length": b - a, "drawingId": id}));
            }
        }
        Way::Pixels => {
            let size = p.layers.iter().filter(|l| s(l, "kind") == Some("pixel")).map(|l| f_or(l, "pixelSize", 1.0).max(1.0)).fold(f64::INFINITY, f64::min);
            let size = if size.is_finite() { size } else { 1.0 };
            let mut fresh = fl_doc::doc::new_pixel_layer(&p.name, size);
            for k in ["id", "folder", "depth", "label", "onion", "reference"] {
                if let Some(v) = bottom.get(k).filter(|v| !v.is_null()) {
                    fresh[k] = v.clone();
                }
            }
            fresh["visible"] = json!(true);
            made = fresh;
            for (a, b) in &spans {
                let Some(px) = render_frame(&doc, &store.blobs, &p.layers, *a, size) else { continue };
                let key = format!("merge:{}", uid("m"));
                store.blobs.insert(key.clone(), Arc::new(px.pixels));
                let id = uid("p");
                let mut d = json!({"id": id, "kind": "pixel", "width": px.width, "height": px.height, "pixels": {"$blob": key}});
                if px.x != 0 {
                    d["x"] = json!(px.x);
                }
                if px.y != 0 {
                    d["y"] = json!(px.y);
                }
                drawings.push(d);
                cels.push(json!({"id": uid("c"), "start": a, "length": b - a, "drawingId": id}));
            }
        }
    }
    made["cels"] = Value::Array(cels);
    let gone: HashSet<String> = p.layers[1..].iter().map(|l| s_or_empty(l, "id").to_string()).collect();
    let mut done = false;
    store.update(
        label,
        |d| {
            for dr in &drawings {
                fl_doc::tl::add_drawing(d, dr.clone());
            }
            let root = d.root();
            if let Some(ls) = root.get_mut("layers").and_then(Value::as_array_mut) {
                // A pair's other half is a layer on its own again once its partner merges away.
                for l in ls.iter_mut() {
                    if l.get("pair").and_then(Value::as_str).is_some_and(|x| gone.contains(x) || x == bottom_id) {
                        if let Some(o) = l.as_object_mut() {
                            o.shift_remove("pair");
                        }
                    }
                }
                ls.retain(|l| !gone.contains(s_or_empty(l, "id")));
                if let Some(slot) = ls.iter_mut().find(|l| s(l, "id") == Some(bottom_id.as_str())) {
                    if let Some(o) = made.as_object_mut() {
                        o.shift_remove("pair");
                    }
                    *slot = made.clone();
                    done = true;
                }
            }
            fl_doc::tl::prune_drawings(d);
        },
        UpdateOpts::default(),
    );
    if !done {
        return None;
    }
    store.set_ui(UiPatch { active_layer_id: Some(Some(bottom_id.clone())), layer_picks: Some(Vec::new()), selection: Some(Vec::new()), ..Default::default() });
    Some(bottom_id)
}

/// What a finished merge says: how many merged, into what, and any hidden ones left alone.
pub fn done_words(p: &Plan) -> String {
    let what = if p.way == Way::Pixels && p.layers.iter().any(|l| s(l, "kind").unwrap_or("vector") == "vector") { " (as pixels, so it looks the same)" } else { "" };
    let mut out = format!("Merged {} layers into \"{}\"{what}.", p.layers.len(), p.name);
    if !p.left_hidden.is_empty() {
        out.push_str(&format!(" Hidden ones were left as they are: {}.", p.left_hidden.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(id: &str, kind: &str, cels: &[(f64, f64, &str)]) -> Value {
        let cels: Vec<Value> = cels.iter().map(|(a, n, d)| json!({"id": format!("c{id}{a}"), "start": a, "length": n, "drawingId": d})).collect();
        json!({"id": id, "name": id.to_uppercase(), "kind": kind, "visible": true, "locked": false, "opacity": 1, "cels": cels})
    }

    fn rect(id: &str) -> Value {
        json!({"id": id, "type": "path", "paths": [{"closed": true, "points": [{"x": 0, "y": 0}, {"x": 10, "y": 0}, {"x": 10, "y": 10}]}], "fill": "#ff0000", "opacity": 1})
    }

    /// Bottom first: a (frames 0 to 4, then 4 to 8), b (2 to 6) and c, all vector.
    fn doc() -> Value {
        json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": 40, "height": 30, "fps": 12, "length": 8, "background": "#ffffff",
            "layers": [layer("a", "vector", &[(0.0, 4.0, "da1"), (4.0, 4.0, "da2")]), layer("b", "vector", &[(2.0, 4.0, "db")]), layer("c", "vector", &[(0.0, 8.0, "dc")])],
            "drawings": {
                "da1": {"id": "da1", "kind": "vector", "shapes": [rect("s1")]},
                "da2": {"id": "da2", "kind": "vector", "shapes": [rect("s2")]},
                "db": {"id": "db", "kind": "vector", "shapes": [rect("s1")]},
                "dc": {"id": "dc", "kind": "vector", "shapes": [rect("s3")]}
            },
            "clips": [], "markers": [], "swatches": []})
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn the_spans_follow_every_cel_edge() {
        let d = doc();
        let ls = layers(&d)[..2].to_vec();
        assert_eq!(segments(&ls), vec![(0.0, 2.0), (2.0, 4.0), (4.0, 6.0), (6.0, 8.0)]);
        // A gap where no layer has a drawing is left out.
        let gap = vec![layer("x", "vector", &[(0.0, 2.0, "d")]), layer("y", "vector", &[(5.0, 1.0, "d")])];
        assert_eq!(segments(&gap), vec![(0.0, 2.0), (5.0, 6.0)]);
    }

    #[test]
    fn plain_vector_layers_merge_as_shapes_and_keep_the_right_name() {
        let d = doc();
        let p = plan(&d, &ids(&["a", "b"]), true).unwrap();
        assert_eq!((p.way, p.name.as_str()), (Way::Shapes, "A"));
        assert_eq!(plan(&d, &ids(&["a", "b", "c"]), false).unwrap().name, "C");
    }

    #[test]
    fn shapes_stack_bottom_first_with_clashing_ids_made_new_and_see_through_baked() {
        let mut d = doc();
        d["layers"][1]["opacity"] = json!(0.5);
        let ls = layers(&d)[..2].to_vec();
        let shapes = merged_shapes(&d, &ls, 2.0);
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes[0]["id"], "s1");
        assert_ne!(shapes[1]["id"], "s1", "b's s1 clashes with a's and gets a new id");
        assert_eq!(shapes[1]["opacity"], json!(0.5));
        assert_eq!(merged_shapes(&d, &ls, 6.0).len(), 1, "only a has a drawing at frame 6");
    }

    #[test]
    fn anything_shapes_cannot_carry_merges_as_pixels() {
        let mut d = doc();
        d["layers"][1]["blend"] = json!("multiply");
        assert_eq!(plan(&d, &ids(&["a", "b"]), true).unwrap().way, Way::Pixels);
        // The bottom layer's own blend stays on the merged layer, so it doesn't count.
        let mut d = doc();
        d["layers"][0]["blend"] = json!("multiply");
        assert_eq!(plan(&d, &ids(&["a", "b"]), true).unwrap().way, Way::Shapes);
        let mut d = doc();
        d["layers"][1]["kind"] = json!("pixel");
        assert_eq!(plan(&d, &ids(&["a", "b"]), true).unwrap().way, Way::Pixels);
    }

    #[test]
    fn what_cannot_merge_says_why() {
        let mut d = doc();
        d["layers"][1]["locked"] = json!(true);
        assert!(plan(&d, &ids(&["a", "b"]), true).unwrap_err().contains("locked"));
        let mut d = doc();
        d["layers"][1]["kind"] = json!("tilemap");
        assert!(plan(&d, &ids(&["a", "b"]), true).unwrap_err().contains("tile map"));
        let mut d = doc();
        d["layers"][0]["visible"] = json!(false);
        assert!(plan(&d, &ids(&["a", "b"]), true).unwrap_err().contains("hidden"));
        // Merging picked layers leaves a hidden one alone, and needs two that show.
        let p = plan(&d, &ids(&["a", "b", "c"]), false).unwrap();
        assert_eq!((p.layers.len(), p.left_hidden.clone()), (2, ids(&["A"])));
        assert!(plan(&d, &ids(&["a", "b"]), false).is_err());
        assert_eq!(below(&d, "b").as_deref(), Some("a"));
        assert_eq!(below(&d, "a"), None);
    }

    #[test]
    fn merging_shapes_is_one_undo_step_and_leaves_one_layer() {
        let mut store = Store::new(doc());
        let p = plan(store.doc(), &ids(&["a", "b"]), true).unwrap();
        assert_eq!(merge(&mut store, &p, "Merge down").as_deref(), Some("a"));
        let ls = layers(store.doc()).to_vec();
        assert_eq!(ls.iter().map(|l| s_or_empty(l, "id")).collect::<Vec<_>>(), vec!["a", "c"]);
        assert_eq!(list(&ls[0], "cels").len(), 4);
        assert_eq!(store.undo_label(), Some("Merge down"));
        store.undo();
        assert_eq!(layers(store.doc()).len(), 3);
    }

    #[test]
    fn packed_drawings_merge_too() {
        // Saved files keep big vector drawings packed: merging reads them through the packed module, never as plain JSON.
        let mut d = doc();
        for id in ["da1", "db"] {
            let packed = fl_format::packed::pack_if(&d["drawings"][id], 0).expect("it packs");
            d["drawings"][id] = packed;
        }
        let mut store = Store::new(d);
        let p = plan(store.doc(), &ids(&["a", "b"]), true).unwrap();
        assert_eq!(merged_shapes(store.doc(), &p.layers, 2.0).len(), 2);
        assert!(merge(&mut store, &p, "Merge down").is_some());
    }

    #[test]
    fn merging_into_pixels_draws_what_shows() {
        let mut d = doc();
        d["layers"][1]["kind"] = json!("pixel");
        d["layers"][1]["pixelSize"] = json!(1);
        d["drawings"]["db"] = json!({"id": "db", "kind": "pixel", "width": 0, "height": 0, "pixels": null});
        let mut store = Store::new(d);
        let p = plan(store.doc(), &ids(&["a", "b"]), true).unwrap();
        assert_eq!(p.way, Way::Pixels);
        merge(&mut store, &p, "Merge down").unwrap();
        let l = layers(store.doc())[0].clone();
        assert_eq!(s(&l, "kind"), Some("pixel"));
        let c = &list(&l, "cels")[0];
        let dr = fl_format::packed::drawing_plain(store.doc(), s(c, "drawingId").unwrap()).unwrap();
        assert!(f(dr, "width") > 0.0, "the red triangle was drawn");
    }
}
