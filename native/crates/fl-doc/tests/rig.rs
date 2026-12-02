//! The rig's posing held to today's: `native/goldens/rig`, written by `test/native/rig.gen.test.ts`. Documents with skeletons,
//! the layers that follow them rigidly or bend through a mesh, and what poseAt gives for every layer at every frame with the real
//! layer binder; then the maths on its own (bone states, skinning, a mesh's way back, the triangle map) over random poses.
//! Numbers that went through `sin`, `cos` or `atan2` are held to `TOLERANCE` (see `tests/pose.rs`), the rest must match exactly.

use std::cell::Cell;
use std::io::Read;
use std::path::PathBuf;

use fl_doc::jv::{self, f_or, list, num, obj, s};
use fl_doc::pose::*;
use fl_doc::rig::*;
use fl_doc::rig_tools::*;
use fl_doc::rig_weights::*;
use fl_doc::symbols::Mat;
use serde_json::{json, Value};

fn read(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/rig").join(format!("{name}.json.gz"));
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e} (see the generator)", path.display()))).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

const TOLERANCE: f64 = 1e-12;

thread_local! {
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

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => near(x.as_f64().unwrap(), y.as_f64().unwrap()),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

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
    if t.len() > 200 { format!("{}...", &t[..200]) } else { t }
}

fn check(bad: &mut Vec<String>, what: String, got: Value, want: &Value) {
    if !same(&got, want) {
        bad.push(format!("{what}: {}", diff(&got, want, "").unwrap_or_else(|| "differs".into())));
    }
}

fn n(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn mat(m: Option<Mat>) -> Value {
    m.map_or(Value::Null, |m| jv::mat_value(&m))
}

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

fn xy(p: (f64, f64)) -> Value {
    jv::xy(p.0, p.1)
}

fn state_value(st: &RigState) -> Value {
    Value::Array(
        st.bones
            .iter()
            .map(|b| obj(vec![("id", json!(b.id)), ("rest", jv::mat_value(&b.rest)), ("posed", jv::mat_value(&b.posed)), ("skin", jv::mat_value(&b.skin)), ("angle", num(b.angle)), ("base", xy(b.base)), ("tip", xy(b.tip))]))
            .collect(),
    )
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(n).collect()
}

fn check_doc(name: &str) -> (usize, Vec<String>) {
    let g = read(&format!("doc-{name}"));
    let doc = &g["doc"];
    let kinds = Kinds::new();
    let mut bad = Vec::new();
    let mut count = 0;
    for q in g["queries"].as_array().unwrap() {
        count += 1;
        let layer = layer_of(doc, &q["path"], n(&q["li"]) as usize);
        let frame = n(&q["frame"]);
        let at = format!("{name} {} layer {} frame {frame}", q["path"], q["li"]);
        let stored = stored_of(doc, layer, frame);
        let got = match pose_at(&kinds, doc, layer, frame, 0) {
            Some(c) if stored == Some(&*c) => json!("same"),
            Some(c) => c.into_owned(),
            None if stored.is_none() => json!("same"),
            None => Value::Null,
        };
        check(&mut bad, format!("{at} pose"), got, &q["pose"]);
        if let Some(want) = q.get("state") {
            check(&mut bad, format!("{at} state"), state_value(&rig_state_at(doc, layer, frame)), want);
            check(&mut bad, format!("{at} rigPose"), rig_pose_at(doc, layer, frame), &q["rigPose"]);
        }
        if q.get("bindRig").is_some() {
            check(&mut bad, format!("{at} bindRig"), bind_rig(doc, layer).map_or(Value::Null, |r| json!(s(&r, "id"))), &q["bindRig"]);
            check(&mut bad, format!("{at} bindMatrix"), mat(bind_matrix_at(doc, layer, frame)), &q["bindMatrix"]);
            check(&mut bad, format!("{at} mesh"), mesh_at(doc, layer, frame).map_or(Value::Null, |p| Value::Array(p.iter().map(|x| num(*x)).collect())), &q["mesh"]);
            let outers: [Mat; 2] = [[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], [0.5, 0.25, -0.25, 2.0, 7.0, -3.0]];
            let lm: Vec<Value> = outers.iter().map(|o| jv::mat_value(&layer_matrix(doc, layer, frame, o))).collect();
            check(&mut bad, format!("{at} layerMatrix"), Value::Array(lm), &q["layerMatrix"]);
        }
        if q.get("placement").is_some() {
            check(&mut bad, format!("{at} placement"), mat(placement_at(doc, layer, frame)), &q["placement"]);
        }
    }
    for sp in g["spots"].as_array().unwrap() {
        let id = sp["layer"].as_str();
        let (fr, tool) = (n(&sp["frame"]), sp["tool"].as_str().unwrap());
        let p = (n(&sp["p"]["x"]), n(&sp["p"]["y"]));
        let at = format!("{name} spot {} frame {fr} {tool} {p:?}", sp["layer"]);
        check(&mut bad, format!("{at} toLayerSpace"), xy(to_layer_space(doc, id, fr, tool, p)), &sp["to"]);
        check(&mut bad, format!("{at} overlayMatrix"), mat(overlay_matrix(doc, id, fr, tool)), &sp["overlay"]);
    }
    (count, bad)
}

#[test]
fn documents_match() {
    let mut total = 0;
    let mut bad = Vec::new();
    for name in ["chain", "symbol", "kitchen-sink", "template-puppet"] {
        let (c, b) = check_doc(name);
        total += c;
        bad.extend(b);
    }
    let (worst, inexact) = WORST.with(Cell::get);
    println!("rig documents: {total} layer-frame queries, {inexact} numbers differ in the last digits, worst relative difference {worst:e}");
    assert!(total > 1000, "only {total} layer-frame queries");
    assert!(bad.is_empty(), "{} things differ over {total} layer-frame queries; first ones:\n{}", bad.len(), bad.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_maths_matches() {
    let cases = read("pure");
    let mut bad = Vec::new();
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for c in cases.as_array().unwrap() {
        let f = c["fn"].as_str().unwrap();
        let a = &c["a"];
        *counts.entry(f.to_string()).or_default() += 1;
        let got = match f {
            "rigState" => state_value(&rig_state(&a[0], &a[1])),
            "deformMesh" => {
                let st = rig_state(&a[1], &a[2]);
                Value::Array(deform_mesh(&a[0], &st).iter().map(|x| num(*x)).collect())
            }
            "unposeOnMesh" => unpose_on_mesh(&a[0], &floats(&a[1]), (n(&a[2]["x"]), n(&a[2]["y"]))).map_or(Value::Null, xy),
            "triangleTransform" => mat(triangle_transform(&floats(&a[0]), &floats(&a[1]))),
            other => tool_case(other, a),
        };
        check(&mut bad, format!("{f} {}", short(a)), got, &c["out"]);
    }
    println!("rig maths: {counts:?}");
    assert!(counts.len() >= 40 && counts.values().all(|c| *c >= 1), "{counts:?}");
    assert!(counts["rigState"] >= 20 && counts["solveIK"] >= 100 && counts["paintWeights"] >= 100, "{counts:?}");
    assert!(bad.is_empty(), "{} things differ; first ones:\n{}", bad.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}

fn pt(v: &Value) -> (f64, f64) {
    (n(&v["x"]), n(&v["y"]))
}

fn pts(v: &Value) -> Vec<(f64, f64)> {
    v.as_array().unwrap().iter().map(pt).collect()
}

fn xys(p: &[(f64, f64)]) -> Value {
    Value::Array(p.iter().map(|q| xy(*q)).collect())
}

fn ids(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

fn strs(v: &[String]) -> Value {
    Value::Array(v.iter().map(|x| json!(x)).collect())
}

fn opt_str(v: Option<String>) -> Value {
    v.map_or(Value::Null, |x| json!(x))
}

fn nums(v: &[f64]) -> Value {
    Value::Array(v.iter().map(|x| num(*x)).collect())
}

fn box_of(v: &Value) -> Box4 {
    Box4 { x: n(&v["x"]), y: n(&v["y"]), w: n(&v["w"]), h: n(&v["h"]) }
}

fn holds_of(v: &Value) -> Vec<(String, PinHold)> {
    v.as_object().unwrap().iter().map(|(k, h)| (k.clone(), PinHold { base: pt(&h["base"]), angle: n(&h["angle"]) })).collect()
}

fn holds_value(h: &[(String, PinHold)]) -> Value {
    Value::Object(h.iter().map(|(k, h)| (k.clone(), obj(vec![("base", xy(h.base)), ("angle", num(h.angle))]))).collect())
}

fn keep_of(name: &str) -> Option<Box<dyn Fn(f64, f64, f64, f64) -> bool>> {
    match name {
        "checker" => Some(Box::new(|x, y, w, h| ((x / w).floor() + (y / h).floor()).rem_euclid(2.0) == 0.0)),
        "left" => Some(Box::new(|x, _y, w, _h| x + w / 2.0 < 60.0)),
        "nothing" => Some(Box::new(|_, _, _, _| false)),
        _ => None,
    }
}

fn mesh_of(v: &Value) -> Mesh {
    Mesh::from_value(v)
}

fn tool_case(f: &str, a: &Value) -> Value {
    match f {
        "mirrorName" => opt_str(mirror_name(a[0].as_str().unwrap())),
        "wrapAngle" => num(wrap_angle(n(&a[0]))),
        "distanceToSegment" => num(distance_to_segment(pt(&a[0]), pt(&a[1]), pt(&a[2]))),
        "solvePoints" => xys(&solve_points(&pts(&a[0]), pt(&a[1]), n(&a[2]) as usize, n(&a[3]))),
        "ikChain" => strs(&ik_chain(&a[0], a[1].as_str().unwrap(), n(&a[2]) as usize)),
        "descendants" => strs(&descendants(&a[0], a[1].as_str().unwrap())),
        "childrenOf" => strs(&children_of(&a[0], a[1].as_str()).iter().map(|b| s(b, "id").unwrap().to_string()).collect::<Vec<_>>()),
        "stepBone" => opt_str(step_bone(&a[0], a[1].as_str().unwrap(), a[2] == "parent")),
        "restTip" => xy(rest_tip(&a[0])),
        "solveIK" => {
            let chain = ids(&a[2]);
            match a[4].as_str() {
                Some(end) => {
                    let end = end.to_string();
                    let f = move |st: &RigState| st.get(&end).unwrap().base;
                    solve_ik(&a[0], &a[1], &chain, pt(&a[3]), Some(&f))
                }
                None => solve_ik(&a[0], &a[1], &chain, pt(&a[3]), None),
            }
        }
        "chainPoints" => xys(&chain_points(&rig_state(&a[0], &a[1]), &ids(&a[2]), None)),
        "aimBone" => aim_bone(&a[0], &a[1], a[2].as_str().unwrap(), pt(&a[3]), pt(&a[4])),
        "moveBone" => move_bone(&a[0], &a[1], a[2].as_str().unwrap(), n(&a[3]), n(&a[4])),
        "stretchBone" => stretch_bone(&a[0], &a[1], a[2].as_str().unwrap(), pt(&a[3])),
        "setStretch" => set_stretch(&a[0], a[1].as_str().unwrap(), n(&a[2])),
        "swapSides" => swap_sides(&a[0], &a[1]),
        "mirrorPose" => mirror_pose(&a[0], &a[1]),
        "nearestBone" => opt_str(nearest_bone(&a[0], pt(&a[1])).map(|b| s(b, "id").unwrap().to_string())),
        "boneForBox" => opt_str(bone_for_box(&a[0], &box_of(&a[1])).map(|b| s(b, "id").unwrap().to_string())),
        "capturePins" => holds_value(&capture_pins(&a[0], &a[1])),
        "applyPins" => apply_pins(&a[0], &a[1], &holds_of(&a[2]), &ids(&a[3])),
        "autoWeights" => {
            let segs: Vec<((f64, f64), (f64, f64))> = a[1].as_array().unwrap().iter().map(|s| (pt(&s["base"]), pt(&s["tip"]))).collect();
            nums(&auto_weights(pt(&a[0]), &segs, n(&a[2]) as usize, n(&a[3])))
        }
        "gridMesh" => {
            let keep = keep_of(a[2].as_str().unwrap_or("none"));
            grid_mesh(&box_of(&a[0]), n(&a[1]), keep.as_deref()).to_value()
        }
        "skinMesh" => {
            let g = Grid { points: floats(&a[1]["points"]), triangles: floats(&a[1]["triangles"]).iter().map(|x| *x as usize).collect() };
            skin_mesh(&a[0], &g, n(&a[2]) as usize).to_value()
        }
        "boneBetween" => bone_between(a[0].as_str().unwrap(), a[1].as_str().unwrap(), pt(&a[2]), pt(&a[3]), a[4].as_str()),
        "nextBoneFrom" => {
            let (from, to) = next_bone_from(pt(&a[0]["base"]), pt(&a[0]["tip"]));
            obj(vec![("from", xy(from)), ("to", xy(to))])
        }
        "denseWeights" => Value::Array(dense_weights(&mesh_of(&a[0])).iter().map(|r| nums(r)).collect()),
        "sparseWeights" => {
            let rows: Vec<Vec<f64>> = a[0].as_array().unwrap().iter().map(floats).collect();
            Value::Array(sparse_weights(&rows).iter().map(|r| nums(r)).collect())
        }
        "meshNeighbours" => Value::Array(mesh_neighbours(&mesh_of(&a[0])).iter().map(|r| nums(&r.iter().map(|x| *x as f64).collect::<Vec<_>>())).collect()),
        "boneWeights" => nums(&bone_weights(&mesh_of(&a[0]), a[1].as_str().unwrap())),
        "normaliseWeights" => normalise_weights(&mesh_of(&a[0]), &a[1]).to_value(),
        "smoothWeights" => smooth_weights(&mesh_of(&a[0]), &a[1], n(&a[2])).to_value(),
        "withBone" => with_bone(&mesh_of(&a[0]), a[1].as_str().unwrap()).to_value(),
        "paintWeights" => {
            let d = &a[4];
            let dab = Dab { at: pt(&d["at"]), radius: n(&d["radius"]), strength: n(&d["strength"]), mode: BrushMode::of(d["mode"].as_str().unwrap()).unwrap() };
            paint_weights(&mesh_of(&a[0]), &a[1], a[2].as_str().unwrap(), &floats(&a[3]), &dab).map_or(Value::Null, |m| m.to_value())
        }
        "brushFalloff" => num(brush_falloff(n(&a[0]), n(&a[1]))),
        "heatColour" => nums(&heat_colour(n(&a[0])).map(f64::from)),
        other => panic!("a case for {other}"),
    }
}

fn small_doc() -> Value {
    let bones = json!([{"id": "b1", "name": "A", "parent": null, "x": 10, "y": 10, "angle": 0, "length": 20}]);
    let rig_layer = |angle: f64| json!({"id": "rig", "kind": "vector", "rig": {"bones": bones}, "cels": [{"id": "c1", "start": 0, "length": 4, "drawingId": "pose"}], "angle": angle});
    json!({
        "layers": [
            {"id": "art", "kind": "vector", "bind": {"rig": "rig", "bone": "b1"}, "cels": [{"id": "c2", "start": 0, "length": 4, "drawingId": "d1"}]},
            rig_layer(0.0)
        ],
        "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": []}, "pose": {"id": "pose", "kind": "vector", "shapes": [], "pose": {}}},
        "length": 4
    })
}

#[test]
fn a_part_on_a_bone_at_rest_is_not_copied() {
    let doc = small_doc();
    let kinds = Kinds::new();
    let at_rest = pose_at(&kinds, &doc, &doc["layers"][0], 1.0, 0).unwrap();
    assert!(matches!(at_rest, fl_format::packed::Drawing::Plain(_)), "a layer on a bone at rest should show its own drawing, not a copy");
    // Turned, it is a posed copy.
    let mut turned = doc.clone();
    turned["drawings"]["pose"]["pose"] = json!({"b1": {"r": 30}});
    let moved = pose_at(&kinds, &turned, &turned["layers"][0], 1.0, 0).unwrap();
    assert!(matches!(moved, fl_format::packed::Drawing::Owned(_)));
    assert!(jv::list(&moved, "shapes").len() == 1);
}

#[test]
fn a_copy_of_a_layer_finds_the_bones_in_its_own_list() {
    // Two artboards keep the layer ids of the stage; each has its own rig (and its own keys on the part, which is how a copy is told apart).
    let mk = |len: f64| json!([
        {"id": "art", "kind": "vector", "bind": {"rig": "rig", "bone": "b1"}, "cels": [{"id": format!("k{len}")}]},
        {"id": "rig", "kind": "vector", "rig": {"bones": [{"id": "b1", "name": "B", "parent": null, "x": 0, "y": 0, "angle": 0, "length": len}]}, "cels": []}
    ]);
    let doc = json!({"layers": mk(10.0), "artboards": [{"id": "a1", "content": {"layers": mk(20.0)}}, {"id": "a2", "content": {"layers": mk(30.0)}}]});
    let length_of = |r: Option<std::borrow::Cow<Value>>| r.map(|r| f_or(&r["rig"]["bones"][0], "length", 0.0));
    // By reference into each list.
    assert_eq!(length_of(any_layer(&doc, "rig", Some(&doc["artboards"][1]["content"]["layers"][0]))), Some(30.0));
    assert_eq!(length_of(any_layer(&doc, "rig", Some(&doc["layers"][0]))), Some(10.0));
    // By copy: a clone of the second artboard's layer still lands in the second artboard's list, not the first one with that id.
    let copy = doc["artboards"][1]["content"]["layers"][0].clone();
    assert_eq!(length_of(any_layer(&doc, "rig", Some(&copy))), Some(30.0));
    let copy = doc["artboards"][0]["content"]["layers"][0].clone();
    assert_eq!(length_of(any_layer(&doc, "rig", Some(&copy))), Some(20.0));
    // A layer that is nowhere falls back to the first with that id.
    let stray = json!({"id": "art", "kind": "vector", "bind": {"rig": "rig", "bone": "b1"}, "cels": [{"id": "x"}]});
    assert_eq!(length_of(any_layer(&doc, "rig", Some(&stray))), Some(10.0));
}

#[test]
fn shared_board_stacks_give_each_board_its_own_rig_layer() {
    // Frames on boards: one stack of layers (ids repeat across boards by design), each closed board holding its own cels on them. The
    // rig's bones are the same in the stack; what tells the boards apart is what each has drawn on the layers.
    let stack = json!([
        {"id": "art", "kind": "vector", "bind": {"rig": "rig", "bone": "b1"}, "cels": []},
        {"id": "rig", "kind": "vector", "rig": {"bones": [{"id": "b1", "name": "B", "parent": null, "x": 0, "y": 0, "angle": 0, "length": 10}]}, "cels": [{"id": "open-key"}]}
    ]);
    let doc = json!({"sharedLayers": true, "layers": stack, "artboards": [
        {"id": "a1", "content": {"layers": [], "cels": {"art": [{"id": "a1-art"}], "rig": [{"id": "a1-key"}]}}},
        {"id": "a2", "content": {"layers": [], "cels": {"art": [{"id": "a2-art"}], "rig": [{"id": "a2-key"}]}}}
    ]});
    let cel_of = |r: Option<std::borrow::Cow<Value>>| r.map(|r| r["cels"][0]["id"].as_str().unwrap().to_string());
    // The part as board two sees it (what the renderer builds for that board) finds board two's rig layer, with board two's keys.
    let seen = fl_doc::symbols::board_layers(&doc, &doc["artboards"][1]);
    assert_eq!(cel_of(any_layer(&doc, "rig", Some(&seen[0]))), Some("a2-key".to_string()));
    let seen = fl_doc::symbols::board_layers(&doc, &doc["artboards"][0]);
    assert_eq!(cel_of(any_layer(&doc, "rig", Some(&seen[0]))), Some("a1-key".to_string()));
    // The open board's own layer is still the document's.
    assert_eq!(cel_of(any_layer(&doc, "rig", Some(&doc["layers"][0]))), Some("open-key".to_string()));
    // And the binding itself follows: the part on board two is bound to board two's rig.
    let part = fl_doc::symbols::board_layers(&doc, &doc["artboards"][1])[0].clone();
    assert_eq!(cel_of(fl_doc::rig::bind_rig(&doc, &part)), Some("a2-key".to_string()));
}

/// What the rest path saves: a part with a big drawing on a bone at rest, shown over 300 frames (a scrub), against copying the drawing each time
/// as the code did before. Prints both; run with `--nocapture`.
#[test]
fn rest_path_timing() {
    let mut doc = small_doc();
    let shapes: Vec<Value> = (0..4000).map(|i| json!({"id": format!("s{i}"), "type": "stroke", "points": (0..12).map(|k| json!({"x": k * 3 + i % 50, "y": k * 2, "p": 0.5})).collect::<Vec<_>>(), "color": "#223344", "size": 4})).collect();
    doc["drawings"]["d1"]["shapes"] = Value::Array(shapes);
    let kinds = Kinds::new();
    let layer = &doc["layers"][0];
    let t0 = std::time::Instant::now();
    for f in 0..300 {
        let d = pose_at(&kinds, &doc, layer, (f % 4) as f64, 0).unwrap();
        assert!(matches!(d, fl_format::packed::Drawing::Plain(_)));
    }
    let lean = t0.elapsed();
    let t1 = std::time::Instant::now();
    for _ in 0..10 {
        let d = doc["drawings"]["d1"].clone();
        assert!(d.get("shapes").is_some());
    }
    let copy = t1.elapsed();
    println!("a part on a bone at rest, 4,000 lines: {:.2} ms a frame now, {:.1} ms a frame copying the drawing as before", lean.as_secs_f64() * 1000.0 / 300.0, copy.as_secs_f64() * 1000.0 / 10.0);
    assert!(lean.as_secs_f64() / 300.0 < copy.as_secs_f64() / 10.0, "the rest path should be cheaper than a copy");
}
