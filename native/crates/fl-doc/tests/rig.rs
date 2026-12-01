//! The rig's posing held to today's: `native/goldens/rig`, written by `test/native/rig.gen.test.ts`. Documents with skeletons,
//! the layers that follow them rigidly or bend through a mesh, and what poseAt gives for every layer at every frame with the real
//! layer binder; then the maths on its own (bone states, skinning, a mesh's way back, the triangle map) over random poses.
//! Numbers that went through `sin`, `cos` or `atan2` are held to `TOLERANCE` (see `tests/pose.rs`), the rest must match exactly.

use std::cell::Cell;
use std::io::Read;
use std::path::PathBuf;

use fl_doc::jv::{self, list, num, obj, s};
use fl_doc::pose::*;
use fl_doc::rig::*;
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
            Some(c) if stored == Some(c.as_ref()) => json!("same"),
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
            check(&mut bad, format!("{at} bindRig"), bind_rig(doc, layer).map_or(Value::Null, |r| json!(s(r, "id"))), &q["bindRig"]);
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
            other => panic!("a case for {other}"),
        };
        check(&mut bad, format!("{f} {}", short(a)), got, &c["out"]);
    }
    println!("rig maths: {counts:?}");
    assert!(counts.len() == 4 && counts.values().all(|c| *c >= 20), "{counts:?}");
    assert!(bad.is_empty(), "{} things differ; first ones:\n{}", bad.len(), bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n"));
}
