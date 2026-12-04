//! The saved brushes' rules held to today's (`test/native/commands2.gen.test.ts` writes `native/goldens/commands2/brush-library.json.gz`).

use fl_doc::brush_library::*;
use fl_doc::store::default_brush;
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/commands2/brush-library.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn norm(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect()),
        other => other.clone(),
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect()
}

#[test]
fn names_groups_and_saving_match_todays() {
    let g = golden();
    let starters = strs(&g["starterNames"]);
    for c in g["nameOut"].as_array().unwrap() {
        let n = c["n"].as_str().unwrap();
        assert_eq!(clean_name(n), c["clean"].as_str().unwrap(), "clean {n:?}");
        let taken = vec!["Wobbly line".to_string(), "Ink".into(), "Ink 2".into(), "x".repeat(40)];
        assert_eq!(unique_name(n, &taken), c["unique"].as_str().unwrap(), "unique {n:?}");
    }
    for c in g["groupOut"].as_array().unwrap() {
        assert_eq!(clean_group(c["g"].as_str()), c["out"].as_str().map(String::from), "group {}", c["g"]);
    }
    let b1 = {
        let mut b = serde_json::to_value(default_brush()).unwrap();
        b["size"] = json!(14);
        b["thinning"] = json!(0.3);
        b
    };
    let b2 = {
        let mut b = serde_json::to_value(default_brush()).unwrap();
        b["size"] = json!(30);
        b["tip"] = json!({"kind": "chalk", "amount": 0.4});
        b
    };
    let mut list: Vec<Value> = Vec::new();
    let steps = g["steps"].as_array().unwrap();
    let at = std::cell::Cell::new(0usize);
    let check = |what: &str, list: &Vec<Value>| {
        assert_eq!(steps[at.get()]["what"], what);
        assert_eq!(norm(&Value::Array(list.clone())), norm(&steps[at.get()]["list"]), "{what}");
        at.set(at.get() + 1);
    };
    let r = save_preset(&list, &starters, "Wobbly", &b1, "b1", Some("Fun")).unwrap();
    assert!(!r.replaced);
    list = r.list;
    check("save Wobbly in Fun", &list);
    let r = save_preset(&list, &starters, "wobbly", &b2, "b2", None).unwrap();
    assert!(r.replaced && id_of(&r.preset) == "b1");
    list = r.list;
    check("save wobbly again replaces", &list);
    let r = save_preset(&list, &starters, "Ink", &b1, "b3", None).unwrap();
    assert_eq!(name_of(&r.preset), g["steps"][2]["extra"]["name"].as_str().unwrap());
    list = r.list;
    check("save Ink takes a number", &list);
    assert!(save_preset(&list, &starters, "   ", &b1, "b4", None).is_none());
    at.set(at.get() + 1);
    list = rename_preset(&list, &starters, "b3", "Wobbly");
    check("rename b3 to Wobbly (taken)", &list);
    list = rename_preset(&list, &starters, "b3", "Pencil");
    check("rename b3 to Pencil (a starter has it)", &list);
    list = move_preset(&list, "b3", " Pals ");
    check("move b3 to Pals", &list);
    list = move_preset(&list, "b3", "My brushes");
    check("move b3 back", &list);
    list = update_preset(&list, "b1", &b1);
    check("update b1", &list);
    list = delete_preset(&list, "b3");
    check("delete b3", &list);
    assert_eq!(serde_json::from_str::<Value>(&brushes_to_text(&list)).map(|v| norm(&v)).unwrap(), serde_json::from_str::<Value>(g["text"].as_str().unwrap()).map(|v| norm(&v)).unwrap());
    assert_eq!(brushes_to_text(&list).lines().next(), g["text"].as_str().unwrap().lines().next());
}

#[test]
fn stepping_reading_and_sameness_match_todays() {
    let g = golden();
    let ids: Vec<String> = vec!["starter:pencil".into(), "b1".into(), "starter:ink".into()];
    for c in g["stepOut"].as_array().unwrap() {
        let got = step_index(&ids, c["a"].as_str(), c["by"].as_i64().unwrap()).map(|i| ids[i].clone());
        assert_eq!(got.as_deref(), c["at"].as_str(), "step {c}");
    }
    let raw = json!([
        { "id": "a", "name": "Fine", "tool": "brush", "brush": { "size": 9, "thinning": 5, "tip": { "kind": "chalk" } }, "group": " G " },
        { "id": "a", "name": "Fine", "brush": { "size": 2 } },
        { "id": "starter:pencil", "name": "Pencil", "brush": { "size": 2 } },
        { "name": "", "brush": { "size": 2 } },
        { "name": "No brush" },
        { "name": "Bad tool", "tool": "x", "brush": { "size": 1 } },
        { "name": "Pixel one", "tool": "pixel", "pixel": { "kind": "dab", "dab": { "size": 4 } } },
        { "name": "Pixel none", "tool": "pixel" },
        "junk",
        null
    ]);
    let got = sanitize_list(&raw, &strs(&g["starterNames"]));
    // A pixel brush's dab is kept as it came here and read clean when it is put in use (the app cleans it then), so only its size is held.
    let thin = |v: &Value| {
        let mut v = norm(v);
        for p in v.as_array_mut().unwrap() {
            if let Some(d) = p.get_mut("pixel").and_then(|x| x.get_mut("dab")) {
                *d = json!({"size": d["size"]});
            }
        }
        v
    };
    assert_eq!(thin(&Value::Array(got)), thin(&g["sanitized"]));
    let b1 = { let mut b = default_brush(); b.size = 14.0; b.thinning = 0.3; b };
    let mut near = b1.clone();
    near.size += 1e-8;
    let mut far = b1.clone();
    far.size = 15.0;
    let mut b2 = default_brush();
    b2.size = 30.0;
    let got = [same_brush(&b1, &b1), same_brush(&b1, &near), same_brush(&b1, &far), same_brush(&b2, &b2), same_brush(&b1, &b2)];
    let want: Vec<bool> = g["same"].as_array().unwrap().iter().map(|x| x.as_bool().unwrap()).collect();
    assert_eq!(got.to_vec(), want);
}

#[test]
fn shared_text_is_read_safely_and_added_under_fresh_names() {
    use fl_doc::brush_library::{add_shared, parse_brushes_text, Parsed};
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest2/brush-text.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    let g: Value = serde_json::from_str(&text).unwrap();
    let starters: Vec<String> = g["starters"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string()).collect();
    let (mut ok, mut bad) = (0, 0);
    for c in g["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let input = if c["big"].as_bool().unwrap() { "x".repeat(1024 * 1024 + 1) } else { c["text"].as_str().unwrap().to_string() };
        let got = parse_brushes_text(&input);
        let want = &c["result"];
        match got {
            Parsed::Ok { presets, skipped } => {
                assert_eq!(want["ok"], true, "{name}");
                assert_eq!(skipped as u64, want["skipped"].as_u64().unwrap(), "{name}: skipped");
                assert!(same_num(&Value::Array(presets.clone()), &want["presets"]), "{name}: presets");
                let mine = c["mine"].as_array().unwrap().to_vec();
                let n = std::cell::Cell::new(0);
                let (list, added) = add_shared(&mine, &starters, &presets, || {
                    n.set(n.get() + 1);
                    format!("b{}", n.get())
                });
                assert_eq!(added as u64, c["added"]["added"].as_u64().unwrap(), "{name}: added");
                assert!(same_num(&Value::Array(list), &c["added"]["list"]), "{name}: list");
                ok += 1;
            }
            Parsed::Bad(why) => {
                assert_eq!(want["ok"], false, "{name}");
                assert_eq!(why, want["error"].as_str().unwrap(), "{name}");
                bad += 1;
            }
        }
    }
    assert!(ok >= 4 && bad >= 6, "{ok} read, {bad} refused");
}

/// Equal as documents, with numbers compared as numbers (12 and 12.0 are the same size).
fn same_num(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_num(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_num(v, w))),
        _ => a == b,
    }
}
