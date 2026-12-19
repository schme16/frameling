//! The particle edits held to what today's TypeScript does through the real store (`native/goldens/particles/ops.json.gz`, written by
//! `test/native/particles.gen.test.ts`): what each step leaves, the undo and redo names, the selection, the layers and the emitters.

use fl_doc::choices::Choices;
use fl_doc::doc::set_uid_source;
use fl_doc::owners::Owners;
use fl_doc::store::{Store, UiPatch};
use serde_json::Value;
use std::io::Read;

use super::ops::{self, Where};

fn scenes() -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/particles/ops.json.gz");
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run NATIVE_GOLDENS=1 npx vitest run test/native/particles.gen.test.ts)", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).expect("the golden unzips");
    serde_json::from_str::<Value>(&text).expect("the golden is JSON")["scenes"].as_array().expect("scenes").clone()
}

fn choices() -> Choices {
    let (_, defs) = crate::app::shell::data::load_catalogue();
    let c = Choices::new(Owners::new(), None);
    for d in defs {
        c.register_choice(d);
    }
    c
}

/// Equal as data: numbers are numbers whether written with a point or not, and the order of an object's keys is not a difference.
fn same(got: &Value, want: &Value, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => assert!((a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 1e-9, "{at}: got {a}, want {b}"),
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: list length");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same(x, y, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let (mut ka, mut kb): (Vec<_>, Vec<_>) = (a.keys().collect(), b.keys().collect());
            ka.sort();
            kb.sort();
            assert_eq!(ka, kb, "{at}: keys");
            for (k, v) in a {
                same(v, &b[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

/// What the golden writes after each step, from the native store.
fn snap(store: &Store) -> Value {
    let (doc, ui) = (store.doc(), store.ui());
    let mut emitters = Vec::new();
    if let Some(drawings) = doc["drawings"].as_object() {
        for (_, d) in drawings {
            if d["kind"] == "vector" {
                for sh in d["shapes"].as_array().into_iter().flatten() {
                    if sh["type"] == "particles" {
                        emitters.push(serde_json::json!({"drawing": d["id"], "shape": sh}));
                    }
                }
            }
        }
    }
    let layers: Vec<Value> = doc["layers"].as_array().unwrap().iter().map(|l| {
        let mut o = serde_json::json!({"id": l["id"], "name": l["name"], "cels": l["cels"]});
        if let Some(f) = l.get("folder") {
            o["folder"] = f.clone();
        }
        o
    }).collect();
    serde_json::json!({
        "undo": store.undo_label(), "redo": store.redo_label(), "selection": ui.selection, "active": ui.active_layer_id,
        "layers": layers, "emitters": emitters,
    })
}

#[test]
fn particle_edits_leave_what_todays_leave() {
    let choices = choices();
    assert!(choices.current_choice("particles.where").is_some(), "the particles.where choice is in the catalogue");
    for (si, scene) in scenes().iter().enumerate() {
        let name = scene["name"].as_str().unwrap();
        let mut store = Store::new(scene["doc"].clone());
        let n = std::rc::Rc::new(std::cell::Cell::new(1000 * (si as u32 + 1)));
        let c = n.clone();
        set_uid_source(Some(Box::new(move |prefix| {
            let v = c.get();
            c.set(v + 1);
            format!("{prefix}{}", to36(v))
        })));
        let first = store.doc()["layers"][0]["id"].as_str().unwrap().to_string();
        store.set_ui(UiPatch { active_layer_id: Some(Some(first)), frame: Some(0.0), selection: Some(vec![]), ..Default::default() });
        same(&snap(&store), &scene["after"][0], &format!("{name} at the start"));
        for (i, st) in scene["steps"].as_array().unwrap().iter().enumerate() {
            let what = format!("{name} step {} ({})", i + 1, st["do"]);
            match st["do"].as_str().unwrap() {
                "add" => {
                    let at = st.get("at").map(|a| (a["x"].as_f64().unwrap(), a["y"].as_f64().unwrap()));
                    let place = Where::of(if st["where"] == "this-layer" { "this-layer" } else { "new-layer" });
                    let _ = ops::add_particles(&mut store, &choices, st["preset"].as_str().unwrap(), at, 50000.0, place);
                }
                "set" => {
                    let (key, value) = (st["key"].as_str().unwrap().to_string(), st["value"].clone());
                    let id = store.ui().selection.first().cloned().unwrap_or_default();
                    let _ = ops::update_particles(&mut store, &format!("Particles: {}", st["label"].as_str().unwrap()), Some(format!("pt-{key}-{id}")), None, move |sh| sh[key.as_str()] = value.clone());
                }
                "preset" => drop(ops::apply_preset(&mut store, st["id"].as_str().unwrap())),
                "shuffle" => drop(ops::shuffle_seed(&mut store, 500000.0)),
                "select" => store.set_ui(UiPatch { selection: Some(st["ids"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()), ..Default::default() }),
                "frame" => store.set_ui(UiPatch { frame: st["frame"].as_f64(), ..Default::default() }),
                "undo" => store.undo(),
                "redo" => store.redo(),
                other => panic!("step {other}"),
            }
            let (got, mut want) = (snap(&store), scene["after"][i + 1].clone());
            // Undo goes back to the layer you were on and Redo to the one it brings back; the app these answers came from could stay on one
            // that was gone.
            if st["do"] == "undo" || st["do"] == "redo" {
                assert!(store.doc()["layers"].as_array().unwrap().iter().any(|l| l["id"] == got["active"]), "{what}: the layer is there");
                want["active"] = got["active"].clone();
            }
            same(&got, &want, &what);
        }
        set_uid_source(None);
    }
}

fn to36(mut v: u32) -> String {
    if v == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while v > 0 {
        out.push(std::char::from_digit(v % 36, 36).unwrap());
        v /= 36;
    }
    out.iter().rev().collect()
}

#[test]
fn emitters_start_where_the_presets_say() {
    assert_eq!(ops::preset_spot("rain", 320.0, 200.0), (160.0, -20.0));
    assert_eq!(ops::preset_spot("snow", 320.0, 200.0), (160.0, -20.0));
    assert_eq!(ops::preset_spot("smoke", 320.0, 200.0), (160.0, 150.0));
    assert_eq!(ops::preset_spot("confetti", 320.0, 200.0), (160.0, 170.0));
    assert_eq!(ops::preset_spot("sparkle", 320.0, 200.0), (160.0, 100.0));
}

#[test]
fn a_fresh_seed_is_in_range() {
    for _ in 0..50 {
        let s = ops::fresh_seed(99999.0);
        assert!((1.0..=99999.0).contains(&s) && s.fract() == 0.0);
    }
}
