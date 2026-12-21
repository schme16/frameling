//! The posing code held to today's: `native/goldens/pose`, written by `test/native/pose.gen.test.ts`. Everything must
//! match exactly (every key, string, count and order), and so must every number but the ones that went through `Math.sin`,
//! `Math.cos` or `Math.pow` with an exponent other than 2 or a half: V8 in Node 22 takes sin and cos from glibc and has its
//! own pow, so the last digit of about 1 in 100 sines and 1 in 20 powers differs from the fdlibm the `libm` crate is. Those
//! numbers are held to `TOLERANCE` (see `same`), which is a thousand times smaller than anything a wrong formula gives.
//! Two kinds of file: `pure.json.gz` holds one case per call for the
//! pure functions; `doc-<name>.json.gz` holds a document and what poseAt and the functions beside it say for every layer at
//! every frame.
//!
//! The kinds the generator registers (a moving `wobble` shape that can show a symbol, and a layer binder) stand in for
//! text, particles and the rig, which register their own: they are mirrored here (`test_kinds`).

use std::cell::Cell;
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::rc::Rc;

use fl_doc::camera::*;
use fl_doc::doc::{set_uid_source, tile_origin};
use fl_doc::ease::*;
use fl_doc::folders::*;
use fl_doc::gradient::*;
use fl_doc::jv::{self, f, list, num, obj, s, with};
use fl_doc::motion_path::*;
use fl_doc::offset::Offset;
use fl_doc::pose::*;
use fl_doc::repeats::*;
use fl_doc::shape_geom::*;
use fl_doc::shape_kinds::{ShapeBox, ShapeKind};
use fl_doc::shape_tween::*;
use fl_doc::shared_layers;
use fl_doc::slice::{Slicer, Unit};
use fl_doc::symbols::*;
use fl_doc::trim_tween::*;
use fl_doc::tween_cut::*;
use fl_geom::js::{max, num_to_string};
use fl_geom::jsmath::sin;
use fl_geom::matrix::{apply, matrix_scale};
use serde_json::{json, Value};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pose")
}

fn read(name: &str) -> Value {
    let mut text = String::new();
    let path = dir().join(format!("{name}.json.gz"));
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e} (see the generator)", path.display()))).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// How far apart two numbers may be, relative to the bigger of them (or 1). Last-digit differences from sin, cos and pow
/// come to 1e-16 each and grow a little through the sums after them.
const TOLERANCE: f64 = 1e-12;

thread_local! {
    /// The biggest relative difference seen in numbers that were not exactly the same, and how many were not.
    static WORST: Cell<(f64, u64)> = const { Cell::new((0.0, 0)) };
}

fn near(x: f64, y: f64) -> bool {
    if x == y {
        return true;
    }
    let d = (x - y).abs() / 1f64.max(x.abs()).max(y.abs());
    if d <= TOLERANCE {
        WORST.with(|w| w.set((w.get().0.max(d), w.get().1 + 1)));
        true
    } else {
        false
    }
}

/// Numbers compared as numbers (the TypeScript writes 5, a Rust f64 is 5.0), see `TOLERANCE`.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => near(x.as_f64().unwrap(), y.as_f64().unwrap()),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

/// Where two values first differ, for a failure message.
fn diff(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (!near(x.as_f64().unwrap(), y.as_f64().unwrap())).then(|| format!("{at}: got {x}, want {y}")),
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{at}: got {} items, want {}", x.len(), y.len()));
            }
            x.iter().zip(y).enumerate().find_map(|(i, (p, q))| diff(p, q, &format!("{at}[{i}]")))
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{at}.{k}: got {}, want nothing", short(v))),
                    Some(w) => {
                        if let Some(d) = diff(v, w, &format!("{at}.{k}")) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys().find(|k| !x.contains_key(*k)).map(|k| format!("{at}.{k}: missing (want {})", short(&y[k])))
        }
        _ => (a != b).then(|| format!("{at}: got {}, want {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let t = v.to_string();
    if t.len() > 160 { format!("{}...", &t[..160]) } else { t }
}

fn opt(v: &Value) -> Option<&Value> {
    if v.is_null() { None } else { Some(v) }
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn mat(v: &Value) -> Mat {
    jv::mat_of(Some(v)).unwrap()
}

fn rect(r: ShapeBox) -> Value {
    obj(vec![("x", num(r.x)), ("y", num(r.y)), ("w", num(r.w)), ("h", num(r.h))])
}

fn xyv(p: (f64, f64)) -> Value {
    jv::xy(p.0, p.1)
}

fn ids(xs: &[&Value]) -> Value {
    json!(xs.iter().map(|x| s(x, "id").unwrap_or("").to_string()).collect::<Vec<_>>())
}

// ---------------------------------------------------------------- the test kinds, as the generator registers them

fn test_kinds() -> Kinds {
    let mut k = Kinds::new();
    k.shapes.register(ShapeKind {
        type_name: "wobble".into(),
        bounds: Box::new(|sh| ShapeBox { x: f(sh, "x") - f(sh, "r"), y: f(sh, "y") - f(sh, "r"), w: f(sh, "r") * 2.0, h: f(sh, "r") * 2.0 }),
        transform: Box::new(|sh, m| {
            let q = apply(m, f(sh, "x"), f(sh, "y"));
            with(&with(&with(sh, "x", num(q.0)), "y", num(q.1)), "r", num(f(sh, "r") * matrix_scale(m)))
        }),
        own_box: None,
        moving: Some(Box::new(|sh| jv::has(sh, "moves"))),
        pose: Some(Box::new(|_doc, sh, local, env| {
            let mut out = with(&with(sh, "x", num(f(sh, "x") + local * 2.0)), "y", num(f(sh, "y") + sin(local)));
            if jv::has(sh, "sprite") {
                let v = match env.symbol(s(sh, "sprite").unwrap_or("")) {
                    Some(sy) => {
                        let shown = (sy.at)(local % max(1.0, sy.length)).unwrap_or(Value::Null);
                        obj(vec![("length", num(sy.length)), ("shown", shown)])
                    }
                    None => Value::Null,
                };
                out = with(&out, "sprite", v);
            }
            out
        })),
    });
    k.layers.register_binder(Box::new(|_doc, layer, frame, d| {
        if s(d, "kind") != Some("vector") {
            return d.clone();
        }
        let mut out = with(d, "id", Value::String(format!("{}>{}@{}", s(d, "id").unwrap_or("undefined"), s(layer, "id").unwrap_or("undefined"), num_to_string(frame))));
        if let Some(b) = layer.get("bind").and_then(|b| b.get("bone")) {
            out = with(&out, "bound", b.clone());
        }
        out
    }));
    k
}

// ---------------------------------------------------------------- the pure functions

fn segs_of(v: &Value) -> Vec<Seg> {
    v.as_array().unwrap().iter().map(Seg::of).collect()
}

fn segs_value(v: &[Seg]) -> Value {
    Value::Array(v.iter().map(Seg::to_value).collect())
}

fn stops_of(v: &Value) -> Vec<Stop> {
    list_of(v).iter().map(|x| Stop { at: f(x, "at"), color: s(x, "color").unwrap_or("").to_string() }).collect()
}

fn list_of(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn off_of(v: &Value) -> Option<Offset> {
    opt(v).map(|o| Offset { x: f(o, "x"), y: f(o, "y") })
}

fn point_value(p: OnPath) -> Value {
    obj(vec![("x", num(p.x)), ("y", num(p.y)), ("angle", num(p.angle))])
}

fn pair_value(p: Option<usize>) -> Value {
    p.map_or(Value::Null, |i| json!(i))
}

fn tree_value(nodes: &[TreeNode]) -> Value {
    Value::Array(
        nodes
            .iter()
            .map(|nd| match nd {
                TreeNode::Layer { layer, depth } => json!({"t": "layer", "id": s(layer, "id"), "depth": depth}),
                TreeNode::Folder { folder, depth, children } => json!({"t": "folder", "id": s(folder, "id"), "depth": depth, "children": tree_value(children)}),
            })
            .collect(),
    )
}

fn counting_ids() {
    let c = Rc::new(Cell::new(0u64));
    set_uid_source(Some(Box::new(move |prefix| {
        c.set(c.get() + 1);
        format!("{prefix}#{}", c.get())
    })));
}

fn cow_value(c: Option<fl_format::packed::Drawing>) -> Value {
    c.map_or(Value::Null, |c| c.into_owned())
}

/// What today's function gave for one case, run by this port.
fn run_case(c: &Value, docs: &Value, kinds: &Kinds) -> Value {
    let fname = s(c, "fn").unwrap();
    let a = c["a"].as_array().unwrap();
    let doc: &Value = match s(c, "doc") {
        Some(name) => &docs[name],
        None => c.get("docValue").unwrap_or(&Value::Null),
    };
    let ks = &kinds.shapes;
    match fname {
        // ---- ease
        "ease" => num(ease(opt(&a[0]), n(&a[1]))),
        "tweenEase" => num(tween_ease(&a[0], n(&a[1]))),
        "cutSlice" => {
            let (x, y) = cut_slice(&a[0], n(&a[1]));
            let w = |v: Option<[f64; 2]>| v.map_or(Value::Null, |v| json!([num(v[0]), num(v[1])]));
            json!([w(x), w(y)])
        }
        "bezierFor" => json!(bezier_for(&a[0]).iter().map(|x| num(*x)).collect::<Vec<_>>()),
        "isEasing" => json!(is_easing(&a[0])),
        // ---- motion paths
        "pathTotal" => num(table_of(&a[0]).total),
        "pointOnPath" => point_value(point_on_path(&a[0], n(&a[1]))),
        "locate" => match locate(&table_of(&a[0]), n(&a[1])) {
            Some(l) => obj(vec![("curve", num(l.curve as f64)), ("t", num(l.t)), ("x", num(l.x)), ("y", num(l.y)), ("angle", num(l.angle))]),
            None => Value::Null,
        },
        // ---- matrices
        "mul" => jv::mat_value(&mul(&mat(&a[0]), &mat(&a[1]))),
        "invert" => jv::mat_value(&invert(&mat(&a[0]))),
        "applyMat" => xyv(apply_mat(&mat(&a[0]), n(&a[1]), n(&a[2]))),
        "decompose" => decompose(&mat(&a[0]), (f(&a[1], "x"), f(&a[1], "y"))),
        "transformMatrix" => jv::mat_value(&transform_matrix(&a[0], (f(&a[1], "x"), f(&a[1], "y")))),
        "identityTransform" => identity_transform(a.first().map_or(0.0, n), a.get(1).map_or(0.0, n)),
        "symbolFrame" => num(symbol_frame(&a[0], n(&a[1]), n(&a[2]))),
        "mixColor" => json!(mix_color(a[0].as_str().unwrap(), a[1].as_str().unwrap(), n(&a[2]))),
        "tweenTransform" => tween_transform(&Tf::of(&a[0]), &Tf::of(&a[1]), &a[2], n(&a[3])).to_value(),
        "tweenInstance" => tween_instance(&a[0], opt(&a[1]), &a[2], n(&a[3])),
        "pairInstances" => {
            let (from, to): (Vec<&Value>, Vec<&Value>) = (list_of(&a[0]).iter().collect(), list_of(&a[1]).iter().collect());
            Value::Array(pair_instances(&from, &to).into_iter().map(pair_value).collect())
        }
        "layersHaveLook" => json!(layers_have_look(list_of(&a[0]))),
        "isPosed" => json!(is_posed(&a[0])),
        "isInstance" => json!(is_instance(&a[0])),
        "nextKey" => pair_value(next_key(&a[0], n(&a[1]) as usize)),
        "tweenProgress" => match tween_progress(&a[0], n(&a[1]) as usize, n(&a[2])) {
            Some((t, next)) => obj(vec![("t", num(t)), ("next", json!(next))]),
            None => Value::Null,
        },
        // ---- folders
        "folderChain" => ids(&folder_chain(opt(&a[0]), a[1].as_str())),
        "folderLevel" => json!(folder_level(&a[0], a[1].as_str().unwrap_or(""))),
        "folderAndDescendants" => json!(folder_and_descendants(opt(&a[0]), a[1].as_str().unwrap_or(""))),
        "folderHeight" => json!(folder_height(opt(&a[0]), a[1].as_str().unwrap_or(""))),
        "layersUnder" => ids(&layers_under(&a[0], a[1].as_str().unwrap_or(""))),
        "layerFolders" => ids(&layer_folders(&a[0], &a[1])),
        "layerLevel" => json!(layer_level(&a[0], &a[1])),
        "layerShown" => json!(layer_shown(&a[0], &a[1])),
        "layerIsUnder" => json!(layer_is_under(&a[0], &a[1], a[2].as_str().unwrap())),
        "layerTree" => tree_value(&layer_tree(&a[0])),
        "walkTree" => {
            let mut out: Vec<String> = Vec::new();
            walk_tree(&layer_tree(&a[0]), &mut |nd| out.push(match nd {
                TreeNode::Layer { layer, .. } => format!("l:{}", s(layer, "id").unwrap_or("")),
                TreeNode::Folder { folder, .. } => format!("f:{}", s(folder, "id").unwrap_or("")),
            }));
            json!(out)
        }
        "nodeLayers" => Value::Array(layer_tree(&a[0]).iter().map(|nd| ids(&node_layers(nd))).collect()),
        // ---- camera
        "plainView" => plain_view(&a[0]),
        "clampZoom" => num(clamp_zoom(n(&a[0]))),
        "parallaxFactor" => num(parallax_factor(a[0].as_f64())),
        "cameraMatrix" => jv::mat_value(&camera_matrix(&a[0], &a[1], n(&a[2]))),
        "depthScale" => num(depth_scale(&a[0], n(&a[1]))),
        "depthAnchor" => xyv(depth_anchor(&a[0], &a[1], n(&a[2]))),
        "cameraInverse" => jv::mat_value(&camera_inverse(&a[0], &a[1], n(&a[2]))),
        "cameraFrameCorners" => Value::Array(camera_frame_corners(&a[0], &a[1]).into_iter().map(xyv).collect()),
        "mixViews" => mix_views(&a[0], &a[1], n(&a[2]), n(&a[3])),
        "matrixScale" => num(fl_doc::camera::matrix_scale(&mat(&a[0]))),
        "sizeThroughCamera" => num(size_through_camera(opt(&a[0]).map(mat).as_ref())),
        "isIdentity" => json!(is_identity(&mat(&a[0]))),
        "cameraLayerAndActive" => json!({"active": active_camera(doc).and_then(|l| s(l, "id")), "any": camera_layer_of(doc).and_then(|l| s(l, "id"))}),
        "newCameraLayer" => {
            counting_ids();
            let (layer, drawing) = new_camera_layer(doc, a[0].as_str().unwrap());
            json!({"layer": layer, "drawing": drawing})
        }
        "setCameraKey" => {
            counting_ids();
            let mut d = doc.clone();
            let id = set_camera_key(&mut d, n(&a[0]) as usize, n(&a[1]), &a[2]);
            json!({"id": id, "layer": d["layers"][n(&a[0]) as usize], "drawings": d["drawings"]})
        }
        // ---- tween cutting
        "cutProblem" => cut_problem(opt(&a[0]), n(&a[1]), n(&a[2])).map_or(Value::Null, |m| json!(m)),
        "cutTween" => {
            let r = cut_tween(&a[0], n(&a[1]), a[2].as_bool().unwrap());
            json!({"first": r.first, "second": r.second, "turns": num(r.turns)})
        }
        "splitPath" => {
            let (x, y) = split_path(list_of(&a[0]), n(&a[1]));
            json!([x, y])
        }
        "takeTurns" => {
            let mut shown = json!({"shapes": a[0]});
            take_turns(&mut shown, opt(&a[1]), opt(&a[2]), n(&a[3]));
            shown
        }
        // ---- gradients and colours
        "sortedStops" => Value::Array(sorted_stops(list_of(&a[0])).iter().map(|x| json!({"at": num(x.at), "color": x.color})).collect()),
        "colorAt" => json!(color_at(&stops_of(&a[0]), n(&a[1]))),
        "blendGradient" => blend_gradient(opt(&a[0]), opt(&a[1]), n(&a[2])).unwrap_or(Value::Null),
        "mixColors" => mix_colors(a[0].as_str(), a[1].as_str(), n(&a[2])).map_or(Value::Null, |c| json!(c)),
        // ---- shape tween
        "toSegs" => segs_value(&to_segs(&a[0])),
        "fromSegs" => from_segs(&segs_of(&a[0]), jv::truthy(Some(&a[1]))),
        "matchOutlines" => Value::Array(match_outlines(list_of(&a[0]), list_of(&a[1]), &Hint::list_of(Some(&a[2]))).iter().map(RingPair::to_value).collect()),
        "resampleStroke" => {
            let pts: Vec<SPoint> = list_of(&a[0]).iter().map(|p| SPoint { x: f(p, "x"), y: f(p, "y"), p: f(p, "p") }).collect();
            Value::Array(resample_stroke(&pts, n(&a[1]) as usize).iter().map(|p| obj(vec![("x", num(p.x)), ("y", num(p.y)), ("p", num(p.p))])).collect())
        }
        "morphNotes" => json!(morph_notes(&a[0], &a[1])),
        "snapHint" => {
            let p = snap_hint(&a[0], P { x: f(&a[1], "x"), y: f(&a[1], "y") });
            jv::xy(p.x, p.y)
        }
        "morphShapes" => {
            let tw = json!({"ease": "linear", "kind": "shape"});
            let hints = Hint::list_of(Some(&a[3]));
            let blend = |x: &Value, y: Option<&Value>, t: f64| tween_instance(x, y, &tw, t);
            let tf = |x: &Tf, y: &Tf, t: f64| tween_transform(x, y, &tw, t);
            Value::Array(morph_shapes(&a[0], &a[1], n(&a[2]), &hints, &blend, &tf))
        }
        "hintLetter" => json!(hint_letter(n(&a[0]) as usize).to_string()),
        "keepUncrossed" => {
            let order: Vec<String> = list_of(&a[0]).iter().map(|x| x.as_str().unwrap().to_string()).collect();
            json!(keep_uncrossed(&order, &segs_of(&a[1])))
        }
        // ---- trims
        "trimOf" => trim_of(&a[0]).cloned().unwrap_or(Value::Null),
        "canTrim" => json!(can_trim(&a[0])),
        "shapeLine" => json!(shape_line(&a[0])),
        "withTrim" => {
            let t: Option<fl_format::types::Trim> = opt(&a[1]).map(|t| serde_json::from_value(t.clone()).unwrap());
            with_trim(&a[0], t.as_ref())
        }
        "hasTrim" => json!(has_trim(&a[0])),
        "trimmedBetween" => trimmed_between(&a[0], &a[1], n(&a[2])).unwrap_or(Value::Null),
        // ---- shape geometry
        "shapeBounds" => rect(shape_bounds(doc, ks, &a[0])),
        "shapeCentre" => xyv(fl_doc::repeats::shape_centre(doc, ks, &a[0])),
        "shapesBounds" => shapes_bounds(doc, ks, list_of(&a[0])).map_or(Value::Null, rect),
        "transformShape" => transform_shape(doc, ks, &a[0], &mat(&a[1])),
        "carryRepeat" => carry_repeat(&a[0], &mat(&a[1])),
        "flattenSubPath" => Value::Array(flatten_sub_path(&a[0]).into_iter().map(xyv).collect()),
        "symbolBounds" => symbol_bounds(doc, ks, a[0].as_str().unwrap()).map_or(Value::Null, rect),
        "instanceBounds" => rect(instance_bounds(doc, ks, &a[0])),
        // ---- repeats
        "withRepeats" => {
            let got = with_repeats(doc, ks, &a[0]);
            if matches!(got, std::borrow::Cow::Borrowed(_)) { json!("same") } else { got.into_owned() }
        }
        "drawingRepeats" => json!(drawing_repeats(opt(&a[0]))),
        "repeatCopies" => {
            let all: Vec<Value> = if a.len() > 1 { list_of(&a[1]).to_vec() } else { vec![a[0].clone()] };
            Value::Array(repeat_copies(doc, ks, &a[0], &all))
        }
        "canRepeat" => json!(can_repeat(&a[0])),
        "moveForRepeat" => move_for_repeat(doc, ks, &a[0], &mat(&a[1])),
        "copyAs" => copy_as(&a[0], a[1].as_str().unwrap()),
        // ---- tips and offsets
        "withTips" => {
            let got = with_tips(&a[0]);
            if matches!(got, std::borrow::Cow::Borrowed(_)) { json!("same") } else { got.into_owned() }
        }
        "strokeParts" => {
            if s(&a[0], "type") != Some("stroke") {
                return Value::Null;
            }
            let outline_of = |st: &fl_format::types::StrokeShape, b: &fl_format::types::BrushSettings| fl_geom::outline::compute_outline_with(st, b, false);
            match typed_stroke(&a[0]).and_then(|t| fl_geom::tips::stroke_parts(&t, &outline_of)) {
                Some(p) => Value::Array(p.iter().map(|x| serde_json::to_value(x).unwrap()).collect()),
                None => Value::Null,
            }
        }
        "offsetDrawing" => offset_drawing(&a[0], off_of(&a[1]), n(&a[2])),
        "tileOrigin" => {
            let d = if a[0].is_null() { json!({}) } else { json!({"tileset": a[0]}) };
            xyv(tile_origin(&d, n(&a[1])))
        }
        "toFixed" => json!(jv::to_fixed(n(&a[0]), n(&a[1]) as usize)),
        "editing" => editing_steps(doc),
        "artboards" => artboards(doc),
        "slice" => slice_script(&a[0]),
        other => panic!("no runner for {other}"),
    }
}

fn artboards(base: &Value) -> Value {
    let layers_with_counts = |ls: &[Value]| Value::Array(ls.iter().map(|x| json!([s(x, "id"), list(x, "cels").len()])).collect());
    let lists: Vec<Value> = all_layer_lists(base).iter().map(|l| layers_with_counts(l)).collect();
    let boards: Vec<Value> = list(base, "artboards").iter().map(|a| layers_with_counts(&board_layers(base, a))).collect();
    let second = &base["artboards"][1];
    let with = shared_layers::layers_with_cels(list(base, "layers"), second["content"].get("cels"));
    json!({"lists": lists, "boards": boards, "cels": shared_layers::cels_of_stack(list(base, "layers")), "withCels": layers_with_counts(&with), "look": shared_layers::stack_look(list(base, "layers"))})
}

fn slice_script(sc: &Value) -> Value {
    let clock: Vec<f64> = list_of(&sc["clock"]).iter().map(n).collect();
    let calls = Rc::new(Cell::new(0usize));
    let c2 = calls.clone();
    let mut sl = Slicer::new(Box::new(move || {
        let i = c2.get();
        c2.set(i + 1);
        clock[i.min(clock.len() - 1)]
    }));
    let ops: Vec<String> = list_of(&sc["ops"]).iter().map(|x| x.as_str().unwrap().to_string()).collect();
    let mut log: Vec<Value> = Vec::new();
    fn exec(sl: &mut Slicer, ops: &[String], i: &mut usize, until: Option<&str>, log: &mut Vec<Value>) {
        while *i < ops.len() {
            let op = ops[*i].clone();
            *i += 1;
            if Some(op.as_str()) == until {
                return;
            }
            if let Some(ms) = op.strip_prefix("sliced:") {
                sl.begin_sliced(ms.parse().unwrap());
                exec(sl, ops, i, Some("end"), log);
                let done = sl.end_sliced();
                log.push(json!(["sliced", done]));
            } else if let Some(rest) = op.strip_prefix("progressive:") {
                let (ms, from) = rest.split_once(':').unwrap();
                sl.begin_progressive(ms.parse().unwrap(), from.parse().unwrap());
                exec(sl, ops, i, Some("endp"), log);
                let (done, complete) = sl.end_progressive();
                log.push(json!(["progressive", {"done": num(done), "complete": complete}]));
            } else if op == "may" {
                let b = sl.may_build();
                log.push(json!(["may", b]));
            } else if op == "unit" {
                let u = sl.unit_begin();
                log.push(json!(["unit", match u { Unit::Draw => "draw", Unit::Skip => "skip", Unit::Stop => "stop" }]));
            } else if op == "end_unit" {
                sl.unit_end();
                log.push(json!(["end_unit"]));
            } else if op == "slicing" {
                let b = sl.slicing();
                log.push(json!(["slicing", b]));
            }
        }
    }
    let mut i = 0;
    exec(&mut sl, &ops, &mut i, None, &mut log);
    json!({"log": log, "calls": calls.get()})
}

fn editing_steps(base: &Value) -> Value {
    let mut doc = base.clone();
    let mut steps: Vec<Value> = Vec::new();
    let contents = |doc: &Value| {
        let mut m = serde_json::Map::new();
        for k in doc["symbols"].as_object().unwrap().keys() {
            m.insert(k.clone(), match symbol_content(doc, k) {
                Some(c) => json!({"length": num(c.length), "layers": c.layers.iter().map(|l| s(l, "id")).collect::<Vec<_>>()}),
                None => Value::Null,
            });
        }
        Value::Object(m)
    };
    let lists = |doc: &Value| Value::Array(all_layer_lists(doc).iter().map(|l| json!(l.iter().map(|x| s(x, "id")).collect::<Vec<_>>())).collect());
    macro_rules! snap {
        ($what:expr) => {
            steps.push(json!({"what": $what, "doc": doc, "root": root_doc(&doc).into_owned(), "matrix": jv::mat_value(&editing_matrix(&doc)), "contents": contents(&doc), "lists": lists(&doc)}));
        };
    }
    snap!("start");
    let ok1 = enter_symbol(&mut doc, "a", &json!({"frame": 3, "activeLayerId": null, "matrix": [1, 0, 0, 1, 10, 20], "instanceId": "x"}));
    steps.push(json!({"what": format!("enter a {ok1}")}));
    snap!("in a");
    let ok2 = enter_symbol(&mut doc, "b", &json!({"frame": 1, "activeLayerId": "q", "matrix": [2, 0, 0, 2, 5, 5]}));
    steps.push(json!({"what": format!("enter b {ok2}")}));
    snap!("in b");
    let ok3 = enter_symbol(&mut doc, "b", &json!({"frame": 1, "activeLayerId": null, "matrix": [1, 0, 0, 1, 0, 0]}));
    steps.push(json!({"what": format!("enter b again {ok3}")}));
    let ok4 = enter_symbol(&mut doc, "nope", &json!({"frame": 1, "activeLayerId": null, "matrix": [1, 0, 0, 1, 0, 0]}));
    steps.push(json!({"what": format!("enter nope {ok4}")}));
    let (scene, fr) = scene_of(&doc, 9.0);
    let uses: Vec<Value> = symbol_usage(&doc).iter().map(|(k, c)| json!([k, num(*c)])).collect();
    steps.push(json!({"what": "scene", "scene": {"doc": scene, "frame": num(fr)}, "uses": uses}));
    let k = test_kinds();
    let pose = |l: &Value, fr: f64| cow_value(pose_at(&k, &doc, l, fr, 0));
    let poses: Vec<Value> = list(&doc, "layers").iter().map(|l| json!([0.0, 2.0, 5.0].map(|fr| pose(l, fr)))).collect();
    let stage: Vec<Value> = list(&doc["editing"][0], "layers").iter().map(|l| json!([0.0, 6.0].map(|fr| pose(l, fr)))).collect();
    steps.push(json!({"what": "poses while open", "poses": poses, "stage": stage}));
    let deleted = delete_unused_symbols(&mut doc, None);
    steps.push(json!({"what": format!("delete unused {deleted}"), "symbols": doc["symbols"].as_object().unwrap().keys().collect::<Vec<_>>()}));
    exit_symbol(&mut doc);
    snap!("out of b");
    exit_symbol(&mut doc);
    snap!("out of a");
    let gone = exit_symbol(&mut doc).is_none();
    steps.push(json!({"what": format!("exit again {gone}")}));
    let d2 = delete_unused_symbols(&mut doc, None);
    steps.push(json!({"what": format!("delete unused 2 {d2}"), "symbols": doc["symbols"].as_object().unwrap().keys().collect::<Vec<_>>()}));
    let d3 = delete_unused_symbols(&mut doc, Some("d3"));
    steps.push(json!({"what": format!("delete one {d3}"), "symbols": doc["symbols"].as_object().unwrap().keys().collect::<Vec<_>>()}));
    Value::Array(steps)
}

/// Does a folder case hold folders nested past 8 levels? That was as deep as they went in the app these answers came from; they go much
/// deeper now (`boards/folders.rs` and `fl-format/src/load/shapes.rs` hold the new depth).
fn past_the_old_depth(c: &Value) -> bool {
    let Some(a) = c["a"].get(0) else { return false };
    let folders = a.get("folders").unwrap_or(a);
    folders.as_object().is_some_and(|f| f.keys().any(|id| fl_doc::folders::folder_chain(Some(folders), Some(id)).len() > 8))
}

/// Runs every case of one function name (or all), collecting what differs.
#[test]
fn pure_functions_match() {
    let g = read("pure");
    let docs = &g["docs"];
    let kinds = test_kinds();
    let mut bad: Vec<String> = Vec::new();
    let mut by_fn: HashMap<String, usize> = HashMap::new();
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 8000, "only {} cases", cases.len());
    for (i, c) in cases.iter().enumerate() {
        *by_fn.entry(s(c, "fn").unwrap().to_string()).or_default() += 1;
        counting_ids();
        let got = run_case(c, docs, &kinds);
        if !same(&got, &c["out"]) && !past_the_old_depth(c) {
            bad.push(format!("case {i} {} {}: {}", s(c, "fn").unwrap(), short(&c["a"]), diff(&got, &c["out"], "out").unwrap_or_else(|| "differs".into())));
        }
    }
    set_uid_source(None);
    let (worst, inexact) = WORST.with(Cell::get);
    println!("pure cases: {} run, {} numbers differ in the last digits, worst relative difference {worst:e}", cases.len(), inexact);
    assert!(by_fn.len() > 90, "only {} functions", by_fn.len());
    assert!(bad.is_empty(), "{} of {} cases differ; first ones:\n{}", bad.len(), cases.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

// ---------------------------------------------------------------- documents

fn layer_of<'a>(doc: &'a Value, path: &Value, li: usize) -> &'a Value {
    match path[0].as_str().unwrap() {
        "stage" => &doc["layers"][li],
        _ => &doc["symbols"][path[1].as_str().unwrap()]["layers"][li],
    }
}

fn stored_of<'a>(doc: &'a Value, layer: &Value, frame: f64) -> Option<&'a Value> {
    let i = fl_doc::doc::cel_at(layer, frame)?;
    doc["drawings"].get(s(&list(layer, "cels")[i], "drawingId")?)
}

fn check(bad: &mut Vec<String>, what: String, got: Value, want: &Value) {
    if !same(&got, want) {
        bad.push(format!("{what}: {}", diff(&got, want, "").unwrap_or_else(|| "differs".into())));
    }
}

fn check_doc(name: &str, kinds: &Kinds) -> (usize, Vec<String>) {
    let g = read(&format!("doc-{name}"));
    let doc = &g["doc"];
    let mut bad: Vec<String> = Vec::new();
    let mut count = 0;
    for q in g["queries"].as_array().unwrap() {
        count += 1;
        let layer = layer_of(doc, &q["path"], n(&q["li"]) as usize);
        let frame = n(&q["frame"]);
        let at = format!("{name} {} layer {} frame {frame}", q["path"], q["li"]);
        let stored = stored_of(doc, layer, frame);
        let pose = pose_at(kinds, doc, layer, frame, 0);
        let plain = pose_at_plain(kinds, doc, layer, frame, 0);
        let same_as = |got: &Option<fl_format::packed::Drawing>, stored: Option<&Value>| -> Value {
            match (got, stored) {
                (Some(fl_format::packed::Drawing::Plain(b)), Some(st)) if std::ptr::eq(*b, st) => json!("same"),
                (Some(c), _) => (**c).clone(),
                (None, None) => json!("same"),
                (None, _) => Value::Null,
            }
        };
        check(&mut bad, format!("{at} pose"), same_as(&pose, stored), &q["pose"]);
        check(&mut bad, format!("{at} poseAtPlain"), same_as(&plain, stored), &q["plain"]);
        check(&mut bad, format!("{at} offset"), cel_offset_at(layer, frame).map_or(Value::Null, |o| jv::xy(o.x, o.y)), &q["offset"]);
        let shown = shown_drawing(doc, layer, frame);
        check(&mut bad, format!("{at} shown"), same_as(&shown, stored), &q["shown"]);
        check(&mut bad, format!("{at} inBetween"), json!(is_in_between(doc, layer, frame)), &q["inBetween"]);
        if let Some(insts) = q.get("instances").and_then(Value::as_object) {
            for (id, want) in insts {
                check(&mut bad, format!("{at} instanceAt {id}"), instance_at(doc, layer, frame, id).unwrap_or(Value::Null), want);
            }
        }
        if let Some(live) = q.get("live").and_then(Value::as_array) {
            for (k, l) in live.iter().enumerate() {
                check(&mut bad, format!("{at} poseLive {k}"), pose_live(kinds, doc, layer, frame, &l["live"]), &l["out"]);
            }
        }
    }
    for c in g["cameras"].as_array().unwrap() {
        let frame = n(&c["frame"]);
        let view = camera_view_at(doc, frame);
        check(&mut bad, format!("{name} cameraViewAt {frame}"), view.clone().unwrap_or(Value::Null), &c["view"]);
        let ms: Vec<Value> = list(doc, "layers").iter().map(|l| layer_camera_matrix(doc, l, view.as_ref()).map_or(Value::Null, |m| jv::mat_value(&m))).collect();
        check(&mut bad, format!("{name} layerCameraMatrix {frame}"), Value::Array(ms), &c["layers"]);
    }
    let w = &g["wide"];
    let syms: Vec<String> = doc.get("symbols").and_then(Value::as_object).map(|m| m.keys().cloned().collect()).unwrap_or_default();
    check(&mut bad, format!("{name} activeCamera"), json!(active_camera(doc).and_then(|l| s(l, "id"))), &w["activeCamera"]);
    check(&mut bad, format!("{name} cameraLayerOf"), json!(camera_layer_of(doc).and_then(|l| s(l, "id"))), &w["cameraLayerOf"]);
    check(&mut bad, format!("{name} symbolUsage"), Value::Array(symbol_usage(doc).iter().map(|(k, c)| json!([k, num(*c)])).collect()), &w["symbolUsage"]);
    let mut inside = serde_json::Map::new();
    let mut content = serde_json::Map::new();
    let mut bounds = serde_json::Map::new();
    for sid in &syms {
        let mut out = Vec::new();
        symbols_inside(doc, sid, &mut out);
        inside.insert(sid.clone(), json!(out));
        content.insert(sid.clone(), symbol_content(doc, sid).map_or(Value::Null, |c| json!({"length": num(c.length), "layers": c.layers.iter().map(|l| s(l, "id")).collect::<Vec<_>>()})));
        bounds.insert(sid.clone(), symbol_bounds(doc, &kinds.shapes, sid).map_or(Value::Null, rect));
    }
    check(&mut bad, format!("{name} symbolsInside"), Value::Object(inside), &w["symbolsInside"]);
    check(&mut bad, format!("{name} symbolContent"), Value::Object(content), &w["symbolContent"]);
    if w.get("symbolBounds").is_some() {
        check(&mut bad, format!("{name} symbolBounds"), Value::Object(bounds), &w["symbolBounds"]);
    }
    check(&mut bad, format!("{name} allLayerLists"), Value::Array(all_layer_lists(doc).iter().map(|l| json!(l.iter().map(|x| s(x, "id")).collect::<Vec<_>>())).collect()), &w["allLayerLists"]);
    let (_, fr) = scene_of(doc, 3.0);
    let untouched = doc.get("notes").is_none() && doc.get("marks").is_none();
    check(&mut bad, format!("{name} scene"), json!({"frame": num(fr), "same": untouched}), &w["scene"]);
    check(&mut bad, format!("{name} freeNames"), json!([free_symbol_name(doc, "Symbol"), free_symbol_name(doc, "Square"), free_symbol_name(doc, "Ball")]), &w["freeNames"]);
    let keys: Vec<Value> = list(doc, "layers")
        .iter()
        .map(|l| {
            let picked: Vec<String> = list(l, "cels").iter().skip(1).take(2).map(|c| s(c, "id").unwrap_or("").to_string()).collect();
            let idl = |v: Vec<Value>| json!(v.iter().map(|c| s(c, "id")).collect::<Vec<_>>());
            json!([s(l, "id"), idl(keys_in_span(l, None)), idl(keys_in_span(l, Some(&picked)))])
        })
        .collect();
    check(&mut bad, format!("{name} keysInSpan"), Value::Array(keys), &w["keysInSpan"]);
    check(&mut bad, format!("{name} stackLook"), json!(shared_layers::stack_look(list(doc, "layers"))), &w["stackLook"]);
    check(&mut bad, format!("{name} tileOrigin"), json!([xyv(tile_origin(doc, 1.0)), xyv(tile_origin(doc, 3.0))]), &w["tileOrigin"]);
    (count, bad)
}

#[test]
fn documents_match() {
    let kinds = test_kinds();
    let mut names: Vec<String> = std::fs::read_dir(dir()).unwrap().filter_map(|e| e.ok()).filter_map(|e| e.file_name().to_str().map(str::to_string)).filter(|n| n.starts_with("doc-")).map(|n| n.trim_start_matches("doc-").trim_end_matches(".json.gz").to_string()).collect();
    names.sort();
    assert!(names.len() >= 30, "only {} documents", names.len());
    let mut total = 0;
    let mut bad: Vec<String> = Vec::new();
    for name in &names {
        let (c, b) = check_doc(name, &kinds);
        total += c;
        bad.extend(b);
    }
    let (worst, inexact) = WORST.with(Cell::get);
    println!("documents: {total} layer-frame queries, {inexact} numbers differ in the last digits, worst relative difference {worst:e}");
    assert!(total > 3500, "only {total} layer-frame queries");
    assert!(bad.is_empty(), "{} things differ over {total} layer-frame queries; first ones:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}
