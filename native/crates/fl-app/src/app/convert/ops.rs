//! The Turn into pixels and Turn into shapes operations (`src/convert/ops.ts`, `rasterize.ts`): what a dialog starts on, the work itself, and putting
//! it in the document as one undo step. The window and the commands both come through here. The maths and the document edits are
//! `fl_pixel::convert`, held to today's TypeScript.

use super::source::Source;
use crate::app::draw::dab::pixel_grid;
use crate::app::draw::dab::session::trim_pixels;
use fl_doc::choices::Choices;
use fl_doc::doc::uid;
use fl_doc::jv::{f, f_or, list, s, s_or_empty};
use fl_doc::store::{Store, UiPatch, UpdateOpts};
use fl_format::blobs::Blobs;
use fl_pixel::convert::apply::{apply_to_pixels, apply_to_shapes, Applied, Lands, Pic, ToPixels, ToShapes};
use fl_pixel::convert::raster::{harden_edges, mode_pixels, sub_for};
use fl_pixel::convert::scope::{bakes_for, Bake, FramesWhere};
use fl_pixel::convert::shapes::{pixels_to_shapes, suggest_trace, Layering, Split, TraceOptions, TraceResult, DEFAULT_TRACE};
use fl_pixel::convert::separate::separate_colours;
use fl_pixel::convert::size::{edges_for_pixels, grid_of, usual_pixel_size};
use fl_pixel::convert::Way;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct PixelSettings {
    pub where_: Lands,
    pub frames: FramesWhere,
    pub pixel_size: f64,
    /// "hard" or "smooth", already worked out from the preference and the drawing.
    pub edges: &'static str,
    /// Crush the pixels down to this many colours (bit crushing). None keeps every colour.
    pub colours: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShapeSettings {
    pub where_: Lands,
    pub frames: FramesWhere,
    pub trace: TraceOptions,
}

/// Which frame ranges are open to choose, and the count each would reach.
pub struct Open {
    pub open: bool,
    pub drawings: usize,
    pub why: Option<&'static str>,
}

pub fn frames_open(src: &Source) -> [(FramesWhere, Open); 3] {
    let count = |w: FramesWhere| bakes_for(&src.layer, w, src.frame, src.clip).iter().map(|b| b.key.as_str()).collect::<std::collections::HashSet<_>>().len();
    let pick = src.has_pick();
    let (t, c, a) = (count(FramesWhere::This), count(FramesWhere::Clip), count(FramesWhere::All));
    [
        (FramesWhere::This, Open { open: t > 0, drawings: t, why: (t == 0).then_some("Nothing on this frame.") }),
        (FramesWhere::Clip, Open { open: !pick && src.clip.is_some() && c > 0, drawings: c, why: if pick { Some("Only this drawing, since part of it is picked.") } else if src.clip.is_none() { Some("This frame is not in a clip.") } else { None } }),
        (FramesWhere::All, Open { open: !pick, drawings: a, why: pick.then_some("Only this drawing, since part of it is picked.") }),
    ]
}

/// The frames a window starts on: what was remembered, unless that cannot be used here.
pub fn start_frames(src: &Source, choices: &Choices) -> FramesWhere {
    let want = FramesWhere::of(choices.current_choice("convert.frames").as_deref().unwrap_or("this"));
    let open = frames_open(src);
    let ok = |w: FramesWhere| open.iter().find(|o| o.0 == w).is_some_and(|o| o.1.open);
    if ok(want) {
        want
    } else if ok(FramesWhere::This) {
        FramesWhere::This
    } else {
        FramesWhere::All
    }
}

fn choice(choices: &Choices, id: &str, default: &str) -> String {
    choices.current_choice(id).unwrap_or_else(|| default.to_string())
}

pub fn start_pixels(src: &Source, doc: &Value, choices: &Choices) -> PixelSettings {
    let pixel_size = usual_pixel_size(doc);
    PixelSettings { where_: Lands::of(&choice(choices, "convert.where", "beside")), frames: start_frames(src, choices), pixel_size, edges: edges_for_pixels(doc, pixel_size, &choice(choices, "convert.edges.pixels", "follow")), colours: None }
}

/// The picture the trace reads: the layer's drawing laid out on its whole grid.
pub fn grid_of_drawing(doc: &Value, blobs: &Blobs, layer: &Value, d: &Value) -> (Vec<u8>, usize, usize) {
    let (w, h) = pixel_grid(doc, layer);
    (fl_doc::tiles::edit::grid_pixels(d, blobs, w, h), w, h)
}

pub fn start_shapes(src: &Source, doc: &Value, blobs: &Blobs, choices: &Choices) -> ShapeSettings {
    let layering = if choice(choices, "convert.layering", "stacked") == "pieces" { Layering::Pieces } else { Layering::Stacked };
    let split = if choice(choices, "convert.split", "colour") == "blob" { Split::Blob } else { Split::Colour };
    let base = TraceOptions { layering, split, ..DEFAULT_TRACE };
    let cel = fl_doc::doc::cel_at(&src.layer, src.frame).or(if list(&src.layer, "cels").is_empty() { None } else { Some(0) });
    let d = cel.and_then(|i| list(&src.layer, "cels").get(i)).and_then(|c| fl_format::packed::drawing(doc, s_or_empty(c, "drawingId")));
    let where_ = Lands::of(&choice(choices, "convert.where", "beside"));
    let frames = start_frames(src, choices);
    if let Some(d) = d.as_deref().filter(|d| s(d, "kind") == Some("pixel")) {
        let (px, w, h) = grid_of_drawing(doc, blobs, &src.layer, d);
        let sep = separate_colours(&px, w, h, 64, src.mask.as_ref().map(|m| m.bits.as_slice()));
        let sg = suggest_trace(f_or(&src.layer, "pixelSize", 1.0), w as f64, h as f64, sep.distinct, &choice(choices, "convert.edges.shapes", "follow"));
        return ShapeSettings { where_, frames, trace: TraceOptions { colours: sg.colours, edges: sg.edges, speck: sg.speck, smooth: sg.smooth, ..base } };
    }
    ShapeSettings { where_, frames, trace: base }
}

/// The same layer with nothing that changes how it is drawn but its shapes: opacity, blend, effects and clipping go on the new layer instead.
fn plain(layer: &Value) -> Value {
    let mut l = layer.clone();
    l["opacity"] = json!(1);
    if let Some(o) = l.as_object_mut() {
        for k in ["blend", "effects", "clipToBelow", "mask", "folder"] {
            o.shift_remove(k);
        }
    }
    l
}

/// One frame of a vector layer as pixels on the grid a pixel size makes. With `shape_ids` only those shapes are drawn (the selection). The
/// block is trimmed to the painted part.
pub fn rasterize_frame(doc: &Value, blobs: &Blobs, layer: &Value, frame: f64, pixel_size: f64, hard: bool, shape_ids: &[String]) -> Option<crate::app::draw::dab::session::Placed> {
    let (gw, gh) = grid_of(f(doc, "width"), f(doc, "height"), pixel_size);
    let only = plain(layer);
    let mut temp = doc.clone();
    if !shape_ids.is_empty() {
        let cel = fl_doc::doc::cel_at(layer, frame).and_then(|i| list(layer, "cels").get(i));
        if let Some(c) = cel {
            let id = s_or_empty(c, "drawingId");
            if let Some(d) = fl_format::packed::drawing_mut(&mut temp, id).filter(|d| s(d, "kind") == Some("vector")) {
                let keep: Vec<Value> = list(d, "shapes").iter().filter(|x| s(x, "id").is_some_and(|i| shape_ids.iter().any(|k| k == i))).cloned().collect();
                d["shapes"] = Value::Array(keep);
            }
        }
    }
    temp["layers"] = json!([only]);
    temp["background"] = Value::Null;
    if let Some(o) = temp.as_object_mut() {
        o.shift_remove("folders");
    }
    // Hard chunky pixels are drawn finer and each pixel takes the colour most of it has (see `mode_pixels`).
    let sub = sub_for(hard, pixel_size, gw, gh);
    let (w, h) = (gw as usize * sub, gh as usize * sub);
    let k = sub as f64 / pixel_size;
    let view = fl_render::View { width: w as u32, height: h as u32, transform: [k, 0.0, 0.0, k, 0.0, 0.0] };
    let opts = fl_render::RenderOptions { background: false, include_hidden: true, camera: false, ..Default::default() };
    let scene = fl_render::build_scene_blobs(&temp, blobs, frame, &opts, &view);
    let img = fl_render::render_cpu(&scene, fl_render::CpuOptions { threads: 0, quality: false }).ok()?;
    if img.width as usize != w || img.height as usize != h {
        return None;
    }
    let mut out = if sub > 1 {
        mode_pixels(&img.rgba, w, h, sub)
    } else {
        let mut o = img.rgba;
        if hard {
            harden_edges(&mut o, 128);
        }
        o
    };
    let (gw, gh) = (gw as usize, gh as usize);
    out.truncate(gw * gh * 4);
    Some(trim_pixels(out, gw, gh, 0, 0))
}

/// The pixels for each picture the bakes need.
pub fn make_pictures(doc: &Value, blobs: &Blobs, src: &Source, bakes: &[Bake], s: &PixelSettings) -> HashMap<String, crate::app::draw::dab::session::Placed> {
    let mut out = HashMap::new();
    for b in bakes {
        if out.contains_key(&b.key) {
            continue;
        }
        if let Some(p) = rasterize_frame(doc, blobs, &src.layer, b.frame, s.pixel_size, s.edges == "hard", &src.selection) {
            out.insert(b.key.clone(), p);
        }
    }
    out
}

/// Crushes the pictures to the colours asked for, all sharing one set of colours. Returns how many colours they had before.
pub fn crush_made(made: &mut HashMap<String, crate::app::draw::dab::session::Placed>, colours: Option<usize>) -> usize {
    let mut pics: Vec<&mut [u8]> = made.values_mut().map(|p| p.pixels.as_mut_slice()).collect();
    fl_pixel::quantise::crush_pictures(&mut pics, colours)
}

pub struct Stats {
    pub shapes: usize,
    pub points: usize,
    pub distinct: usize,
    pub exact: bool,
    pub colours: usize,
}

/// The shapes for each picture the bakes need, with how many colours each picture really had.
pub fn make_shapes(doc: &Value, blobs: &Blobs, src: &Source, bakes: &[Bake], o: &TraceOptions) -> (HashMap<String, Vec<Value>>, Stats) {
    let mut traced = HashMap::new();
    let mut stats = Stats { shapes: 0, points: 0, distinct: 0, exact: true, colours: 0 };
    if s(&src.layer, "kind") != Some("pixel") {
        return (traced, stats);
    }
    let ps = f_or(&src.layer, "pixelSize", 1.0);
    for b in bakes {
        if traced.contains_key(&b.key) {
            continue;
        }
        let Some(d) = doc.get("drawings").and_then(|d| d.get(&b.drawing_id)).filter(|d| s(d, "kind") == Some("pixel")) else { continue };
        let (px, w, h) = grid_of_drawing(doc, blobs, &src.layer, d);
        let mut new_id = || uid("sh");
        let r: TraceResult = pixels_to_shapes(&px, w, h, ps, o, &mut new_id, src.mask.as_ref().map(|m| m.bits.as_slice()), None);
        stats.shapes += r.shapes.len();
        stats.points += r.points;
        stats.distinct = stats.distinct.max(r.distinct);
        stats.exact = stats.exact && r.exact;
        stats.colours = stats.colours.max(r.colours);
        traced.insert(b.key.clone(), r.shapes);
    }
    (traced, stats)
}

/// A block as a drawing holds it, with its bytes kept in the blob table under a new key.
fn put_pic(blobs: &mut Blobs, p: crate::app::draw::dab::session::Placed) -> Pic {
    let key = format!("convert:{}", uid("c"));
    blobs.insert(key.clone(), Arc::new(p.pixels));
    Pic { x: p.x as f64, y: p.y as f64, width: p.width as f64, height: p.height as f64, pixels: json!({"$blob": key}) }
}

/// What each pixel drawing of the original becomes when the pixels a mask marks are cleared out of it (and the whole of it when there is no mask).
pub fn cleared_drawings(doc: &Value, blobs: &mut Blobs, src: &Source, bakes: &[Bake]) -> (HashMap<String, Pic>, Pic) {
    let (gw, gh) = pixel_grid(doc, &src.layer);
    let empty = put_pic(blobs, trim_pixels(Vec::new(), 0, 0, 0, 0));
    let mut out = HashMap::new();
    if let Some(m) = &src.mask {
        for b in bakes {
            if out.contains_key(&b.drawing_id) {
                continue;
            }
            let Some(d) = doc.get("drawings").and_then(|d| d.get(&b.drawing_id)).filter(|d| s(d, "kind") == Some("pixel")) else { continue };
            let mut grid = fl_doc::tiles::edit::grid_pixels(d, blobs, gw, gh);
            for (i, bit) in m.bits.iter().enumerate() {
                if *bit != 0 && i * 4 + 4 <= grid.len() {
                    grid[i * 4..i * 4 + 4].fill(0);
                }
            }
            out.insert(b.drawing_id.clone(), put_pic(blobs, trim_pixels(grid, gw, gh, 0, 0)));
        }
    }
    (out, empty)
}

/// Turns the shapes into pixels, as one undo step. None when there was nothing to do.
pub fn turn_into_pixels(store: &mut Store, src: &Source, st: &PixelSettings) -> Option<Applied> {
    let doc = store.doc().clone();
    let bakes = bakes_for(&src.layer, st.frames, src.frame, src.clip);
    let mut made = make_pictures(&doc, &store.blobs, src, &bakes, st);
    crush_made(&mut made, st.colours);
    let pictures: HashMap<String, Pic> = made.into_iter().map(|(k, p)| (k, put_pic(&mut store.blobs, p))).collect();
    let layer_id = s_or_empty(&src.layer, "id").to_string();
    let mut applied = None;
    store.update(Way::Pixels.name(), |d| applied = apply_to_pixels(d.root(), &ToPixels { layer_id: &layer_id, bakes: &bakes, where_: st.where_, pixel_size: st.pixel_size, pictures: &pictures, shape_ids: &src.selection, whole: None }), UpdateOpts::default());
    if let Some(a) = &applied {
        store.set_ui(UiPatch { active_layer_id: Some(Some(a.layer_id.clone())), selection: Some(Vec::new()), ..Default::default() });
    }
    applied
}

/// Turns the pixels into shapes, as one undo step. None when there was nothing to do.
pub fn turn_into_shapes(store: &mut Store, src: &Source, st: &ShapeSettings) -> Option<Applied> {
    let doc = store.doc().clone();
    let bakes = bakes_for(&src.layer, st.frames, src.frame, src.clip);
    let (traced, _) = make_shapes(&doc, &store.blobs, src, &bakes, &st.trace);
    let (cleared, empty) = if st.where_ == Lands::Replace { cleared_drawings(&doc, &mut store.blobs, src, &bakes) } else { (HashMap::new(), Pic { x: 0.0, y: 0.0, width: 0.0, height: 0.0, pixels: Value::Null }) };
    let layer_id = s_or_empty(&src.layer, "id").to_string();
    let mut applied = None;
    let o = ToShapes { layer_id: &layer_id, bakes: &bakes, where_: st.where_, traced: &traced, cleared: &cleared, masked: src.mask.is_some(), empty: &empty, whole: None };
    store.update(Way::Shapes.name(), |d| applied = apply_to_shapes(d.root(), &o), UpdateOpts::default());
    if let Some(a) = &applied {
        store.set_ui(UiPatch { active_layer_id: Some(Some(a.layer_id.clone())), selection: Some(a.shape_ids.clone()), ..Default::default() });
    }
    applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::convert::source::source_now;

    fn doc() -> Value {
        json!({"format": "frameling", "version": 5, "id": "d1", "name": "t", "width": 64, "height": 64, "fps": 12, "length": 2, "background": "#ffffff",
            "layers": [{"id": "v1", "name": "Shapes", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 2, "drawingId": "dv"}]}],
            "drawings": {"dv": {"id": "dv", "kind": "vector", "shapes": [{"id": "r", "type": "fill", "paths": [{"closed": true, "points": [{"x": 8, "y": 8}, {"x": 40, "y": 8}, {"x": 40, "y": 40}, {"x": 8, "y": 40}]}], "color": "#ff0000", "opacity": 1}]}},
            "clips": [], "markers": [], "swatches": []})
    }

    fn pixel_at(store: &Store, layer_id: &str, x: usize, y: usize) -> [u8; 4] {
        let doc = store.doc();
        let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(layer_id)).unwrap();
        let d = doc["drawings"].get(s_or_empty(&list(layer, "cels")[0], "drawingId")).unwrap();
        let (gw, gh) = pixel_grid(doc, layer);
        let grid = fl_doc::tiles::edit::grid_pixels(d, &store.blobs, gw, gh);
        let i = (y * gw + x) * 4;
        [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
    }

    #[test]
    fn shapes_become_pixels_on_a_new_layer_and_one_undo_takes_it_back() {
        let mut store = Store::new(doc());
        let src = source_now(Way::Pixels, &store, None, None).expect("a vector layer with shapes can be turned");
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        let st = PixelSettings { pixel_size: 4.0, edges: "hard", ..start_pixels(&src, store.doc(), &choices) };
        let a = turn_into_pixels(&mut store, &src, &st).expect("it turned");
        assert_eq!(list(store.doc(), "layers").len(), 2);
        assert_eq!(store.ui().active_layer_id.as_deref(), Some(a.layer_id.as_str()));
        let made = &list(store.doc(), "layers")[1];
        assert_eq!((s(made, "kind"), s(made, "name"), f(made, "pixelSize")), (Some("pixel"), Some("Shapes (pixels)"), 4.0));
        assert_eq!(list(store.doc(), "layers")[0]["visible"], json!(false), "the original is hidden when all of it was turned");
        assert_eq!(pixel_at(&store, &a.layer_id, 4, 4), [255, 0, 0, 255], "inside the square is red, and whole");
        assert_eq!(pixel_at(&store, &a.layer_id, 14, 14)[3], 0, "outside is clear");
        assert_eq!(store.undo_label(), Some("Turn into pixels"));
        store.undo();
        assert_eq!(list(store.doc(), "layers").len(), 1);
        assert_eq!(list(store.doc(), "layers")[0]["visible"], json!(true));
    }

    #[test]
    fn pixels_become_shapes_that_keep_their_colour_and_replace_takes_the_originals_place() {
        let mut store = Store::new(doc());
        let src = source_now(Way::Pixels, &store, None, None).unwrap();
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        let px = PixelSettings { pixel_size: 4.0, edges: "hard", ..start_pixels(&src, store.doc(), &choices) };
        let a = turn_into_pixels(&mut store, &src, &px).unwrap();
        let src = source_now(Way::Shapes, &store, None, None).expect("the pixel layer can be traced");
        assert_eq!(s_or_empty(&src.layer, "id"), a.layer_id);
        let sh = ShapeSettings { where_: Lands::Replace, ..start_shapes(&src, store.doc(), &store.blobs, &choices) };
        let b = turn_into_shapes(&mut store, &src, &sh).expect("it traced");
        let layers = list(store.doc(), "layers");
        assert_eq!(layers.len(), 2, "the shapes took the pixel layer's place");
        let made = layers.iter().find(|l| s(l, "id") == Some(b.layer_id.as_str())).unwrap();
        assert_eq!((s(made, "kind"), s(made, "name")), (Some("vector"), Some("Shapes (pixels)")));
        let d = store.doc()["drawings"].get(s_or_empty(&list(made, "cels")[0], "drawingId")).unwrap();
        let shape = &list(d, "shapes")[0];
        assert_eq!(s(shape, "color"), Some("#ff0000"));
        assert_eq!(b.shape_ids.len(), list(d, "shapes").len());
    }

    #[test]
    fn a_picked_shape_alone_is_turned_and_comes_out_of_the_original_when_replacing() {
        let mut d = doc();
        d["drawings"]["dv"]["shapes"].as_array_mut().unwrap().push(json!({"id": "r2", "type": "fill", "paths": [{"closed": true, "points": [{"x": 44, "y": 44}, {"x": 60, "y": 44}, {"x": 60, "y": 60}, {"x": 44, "y": 60}]}], "color": "#0000ff", "opacity": 1}));
        let mut store = Store::new(d);
        store.set_ui(UiPatch { selection: Some(vec!["r2".into()]), ..Default::default() });
        let src = source_now(Way::Pixels, &store, None, None).unwrap();
        assert_eq!(src.selection, vec!["r2".to_string()]);
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        let st = PixelSettings { pixel_size: 4.0, edges: "hard", where_: Lands::Replace, ..start_pixels(&src, store.doc(), &choices) };
        let a = turn_into_pixels(&mut store, &src, &st).unwrap();
        assert_eq!(a.original.id(), "emptied", "part of the layer is left, so the pixels come out of it");
        let left = &store.doc()["drawings"]["dv"]["shapes"];
        assert_eq!(left.as_array().unwrap().len(), 1);
        assert_eq!(left[0]["id"], "r");
        assert_eq!(pixel_at(&store, &a.layer_id, 13, 13), [0, 0, 255, 255], "the picked square became pixels");
        assert_eq!(pixel_at(&store, &a.layer_id, 4, 4)[3], 0, "the other one did not");
    }

    #[test]
    fn a_layer_with_nothing_on_it_says_why_it_cannot_be_turned() {
        let mut d = doc();
        d["drawings"]["dv"]["shapes"] = json!([]);
        let store = Store::new(d);
        assert_eq!(source_now(Way::Pixels, &store, None, None).err().as_deref(), Some("There are no shapes on this layer yet."));
        assert_eq!(source_now(Way::Shapes, &store, None, None).err().as_deref(), Some("Pick a pixel layer first."));
    }

    #[test]
    fn the_clip_you_clicked_is_the_one_this_clip_means() {
        let mut d = doc();
        d["clips"] = json!([{"id": "c-a", "name": "A", "start": 0, "end": 1}, {"id": "c-b", "name": "B", "start": 1, "end": 1}]);
        let mut store = Store::new(d);
        store.set_ui(UiPatch { frame: Some(1.0), ..Default::default() });
        assert_eq!(source_now(Way::Pixels, &store, None, None).unwrap().clip, Some((0.0, 1.0)), "with none clicked, the first clip the frame is in");
        assert_eq!(source_now(Way::Pixels, &store, None, Some("c-b")).unwrap().clip, Some((1.0, 1.0)), "the clicked one holds the frame, so it is the one");
        store.set_ui(UiPatch { frame: Some(0.0), ..Default::default() });
        assert_eq!(source_now(Way::Pixels, &store, None, Some("c-b")).unwrap().clip, Some((0.0, 1.0)), "a clicked clip that does not hold the frame is left alone");
    }

    #[test]
    fn turning_the_open_board_leaves_the_drawings_of_the_boards_that_are_not_open() {
        let mut d = doc();
        d["artboards"] = json!([
            {"id": "b1", "name": "Board 1", "x": 0, "y": 0},
            {"id": "b2", "name": "Board 2", "x": 100, "y": 0, "content": {"layers": [{"id": "v9", "name": "Other", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c9", "start": 0, "length": 1, "drawingId": "d9"}]}]}}
        ]);
        d["activeArtboard"] = json!("b1");
        d["drawings"]["d9"] = json!({"id": "d9", "kind": "vector", "shapes": []});
        let mut store = Store::new(d);
        let src = source_now(Way::Pixels, &store, None, None).unwrap();
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        let st = PixelSettings { pixel_size: 4.0, edges: "hard", where_: Lands::Replace, ..start_pixels(&src, store.doc(), &choices) };
        turn_into_pixels(&mut store, &src, &st).expect("it turned");
        assert!(store.doc()["drawings"].get("d9").is_some(), "the board that is not open keeps its drawing");
        assert!(store.doc()["drawings"].get("dv").is_none(), "the one that was turned in its place is tidied away");
        assert_eq!(list(&store.doc()["artboards"][1]["content"], "layers").len(), 1);
    }

    /// The test drawing with a blue square and a green one beside the red.
    fn busy_doc() -> Value {
        let mut d = doc();
        let sq = |id: &str, x: f64, colour: &str| json!({"id": id, "type": "fill", "paths": [{"closed": true, "points": [{"x": x, "y": 44}, {"x": x + 8.0, "y": 44}, {"x": x + 8.0, "y": 52}, {"x": x, "y": 52}]}], "color": colour, "opacity": 1});
        let shapes = d["drawings"]["dv"]["shapes"].as_array_mut().unwrap();
        shapes.push(sq("b", 8.0, "#0000ff"));
        shapes.push(sq("g", 24.0, "#00ff00"));
        d
    }

    fn solid_colours_of(store: &Store, layer_id: &str) -> std::collections::HashSet<[u8; 3]> {
        let doc = store.doc();
        let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(layer_id)).unwrap();
        let d = doc["drawings"].get(s_or_empty(&list(layer, "cels")[0], "drawingId")).unwrap();
        let (gw, gh) = pixel_grid(doc, layer);
        fl_doc::tiles::edit::grid_pixels(d, &store.blobs, gw, gh).chunks_exact(4).filter(|c| c[3] > 0).map(|c| [c[0], c[1], c[2]]).collect()
    }

    #[test]
    fn crushing_the_colours_applies_as_one_undo_step() {
        let choices = Choices::new(fl_doc::owners::Owners::new(), None);
        for (colours, want) in [(None, 3usize), (Some(3), 3), (Some(2), 2), (Some(1), 1)] {
            let mut store = Store::new(busy_doc());
            let src = source_now(Way::Pixels, &store, None, None).unwrap();
            let st = PixelSettings { pixel_size: 4.0, edges: "hard", colours, ..start_pixels(&src, store.doc(), &choices) };
            let a = turn_into_pixels(&mut store, &src, &st).expect("it turned");
            let got = solid_colours_of(&store, &a.layer_id);
            assert_eq!(got.len(), want, "{colours:?}");
            if colours == Some(1) {
                assert!(got.contains(&[0, 0, 0]), "one colour is black");
            }
            assert_eq!(pixel_at(&store, &a.layer_id, 14, 14)[3], 0, "outside is still clear");
            assert_eq!(store.undo_label(), Some("Turn into pixels"));
            store.undo();
            assert_eq!(list(store.doc(), "layers").len(), 1, "one undo puts it all back");
        }
    }

    #[test]
    fn the_colours_slider_says_what_it_means() {
        use crate::app::convert::colours_words;
        assert_eq!(colours_words(None, 12), "All 12 colours");
        assert_eq!(colours_words(Some(12), 12), "All 12 colours");
        assert_eq!(colours_words(Some(5), 12), "5 colours");
        assert_eq!(colours_words(Some(1), 12), "1 colour (black)");
    }
}
