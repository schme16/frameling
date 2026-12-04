//! A plugin's own kinds of shape held to what today's TypeScript does (`native/goldens/plugins/shapes.json`, written by
//! `test/native/plugins-shapes.gen.test.ts`).

use fl_doc::draft::produce;
use fl_doc::shape_kinds::ShapeKinds;
use fl_plugins::shapes::*;
use fl_plugins::testing::same;
use serde_json::{json, Map, Value};

fn golden() -> Value {
    let p = format!("{}/../../goldens/plugins/shapes.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).unwrap()
}

fn check(what: &str, got: &Value, want: &Value) {
    if let Err(e) = same(got, want) {
        let cut = |v: &Value| v.to_string().chars().take(600).collect::<String>();
        panic!("{what}\n  {e}\n  rust       {}\n  typescript {}", cut(got), cut(want));
    }
}

/// The fonts a test machine has: only the two Frameling ships.
fn known(name: &str) -> Option<String> {
    ["Nunito", "Inter"].iter().find(|f| f.to_lowercase() == name.trim().to_lowercase()).map(|f| f.to_string())
}

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

fn made_json(m: &Made, redraw: bool) -> Value {
    if redraw { json!({ "inst": m.inst, "ids": m.ids, "replaced": m.replaced }) } else { json!({ "inst": m.inst, "ids": m.ids }) }
}

/// Ids as the goldens were made: the prefix and a count that carries on from where it was set.
struct Count(u64);
impl Count {
    fn id(&mut self, prefix: &str) -> String {
        self.0 += 1;
        format!("{prefix}{}", self.0)
    }
}

#[test]
fn draw_lists_become_the_same_ordinary_shapes() {
    let g = golden();
    for (i, c) in list(&g["lists"]).iter().enumerate() {
        let mut n = 0;
        let got = draw_list_to_shapes(&list(&c["list"]), &known, &mut || {
            n += 1;
            format!("sh{n}")
        });
        check(&format!("draw list {i}"), &Value::Array(got), &c["shapes"]);
    }
}

#[test]
fn the_anchors_a_shape_remembers_and_the_move_found_from_them() {
    let g = golden();
    for (i, c) in list(&g["refs"]).iter().enumerate() {
        let anchors: Vec<(f64, f64)> = list(&c["anchors"]).iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
        let r = pick_ref(&anchors);
        check(&format!("ref {i}"), &r, &c["ref"]);
        for t in list(&c["tries"]) {
            let now: Vec<(f64, f64)> = list(&t["now"]).iter().map(|p| (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap())).collect();
            check(&format!("refit {i} {}", t["name"]), &refit(&r, &now).map_or(Value::Null, |m| json!(m)), &t["fit"]);
        }
        if !anchors.is_empty() {
            check(&format!("refit with the wrong count {i}"), &refit(&r, &anchors[1..]).map_or(Value::Null, |m| json!(m)), &c["wrongCount"]);
        }
    }
}

#[test]
fn a_shape_is_added_and_drawn_again_after_the_person_moved_it() {
    let g = golden();
    let kinds = ShapeKinds::new();
    for c in list(&g["adds"]) {
        let name = c["name"].as_str().unwrap();
        let did = c["did"].as_str().unwrap();
        let mut doc = c["base"].clone();
        let mut count = Count(10);
        let props = json!({ "points": 5, "tint": "#ffc94a" });
        let mut made = None;
        produce(&mut doc, |d| {
            let mut ids = |p: &str| count.id(p);
            let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
            made = Some(add_plugin_shape(d, &mut cx, &AddShape { drawing_id: Some(did), plugin_id: "stars", kind: "star", props: props.as_object().unwrap(), list: &list(&g["star"]), at: (100.0, 50.0) }).unwrap());
        });
        check(&format!("{name}: added"), &doc, &c["added"]);
        let made = made.unwrap();
        check(&format!("{name}: ids"), &made_json(&made, false), &c["addedMade"]);
        // The person moves the parts with the ordinary tools (the golden has them moved).
        let mut doc = c["moved"].clone();
        let mut count = Count(100);
        let props = json!({ "points": 7 });
        let mut again = None;
        produce(&mut doc, |d| {
            let mut ids = |p: &str| count.id(p);
            let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
            again = Some(redraw_plugin_shape(d, &mut cx, &Redraw { drawing_id: Some(did), plugin_id: "stars", kind: "star", props: props.as_object().unwrap(), list: &list(&g["bigger"]), inst: &made.inst }).unwrap());
        });
        check(&format!("{name}: drawn again"), &doc, &c["redrawn"]);
        check(&format!("{name}: replaced"), &made_json(&again.unwrap(), true), &c["redrawMade"]);
        let found = |d: Option<&str>| find_inst(&doc, "stars", &made.inst, d).map_or(Value::Null, |(id, ix)| json!({ "drawingId": id, "indexes": ix }));
        check(&format!("{name}: found"), &found(Some(did)), &c["found"]);
        check(&format!("{name}: found without a hint"), &found(None), &c["foundWithoutHint"]);
    }
}

#[test]
fn what_goes_wrong_and_a_document_with_two_plugins_in_it() {
    let g = golden();
    let kinds = ShapeKinds::new();
    let t = &g["two"];
    let mut base = t["base"].clone();
    let did = list(&g["problems"])[3]["drawingId"].as_str().unwrap().to_string();
    for p in list(&g["problems"]).iter().take(3) {
        let id = p["drawingId"].as_str();
        let mut count = Count(10);
        let mut got = Value::Null;
        let mut doc = base.clone();
        produce(&mut doc, |d| {
            let mut ids = |p: &str| count.id(p);
            let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
            let r = add_plugin_shape(d, &mut cx, &AddShape { drawing_id: id, plugin_id: "p", kind: "k", props: &Map::new(), list: &[], at: (1.0, 2.0) });
            got = json!({ "error": r.unwrap_err() });
        });
        check("a drawing that is not a vector one", &got, &json!({ "error": p["error"] }));
    }
    let mut count = Count(10);
    let (mut empty, mut second) = (None, None);
    produce(&mut base, |d| {
        let mut ids = |p: &str| count.id(p);
        let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
        empty = Some(add_plugin_shape(d, &mut cx, &AddShape { drawing_id: Some(&did), plugin_id: "p", kind: "k", props: &Map::new(), list: &[], at: (10.0, 20.0) }).unwrap());
    });
    let with_empty = base.clone();
    produce(&mut base, |d| {
        let mut ids = |p: &str| count.id(p);
        let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
        second = Some(add_plugin_shape(d, &mut cx, &AddShape { drawing_id: Some(&did), plugin_id: "q", kind: "blob", props: json!({ "a": 1 }).as_object().unwrap(), list: &list(&g["star"]), at: (0.0, 0.0) }).unwrap());
    });
    let two = base;
    check("two plugins in one drawing", &two, &t["doc"]);
    check("the empty one", &made_json(&empty.unwrap(), false), &t["empty"]);
    let second = second.unwrap();
    check("the second", &made_json(&second, false), &t["second"]);
    check("which plugins a document uses", &json!(plugins_used_by(&two).into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>()), &t["used"]);

    // A shape that is not there.
    let mut doc = two.clone();
    let mut count = Count(0);
    let mut gone = String::new();
    produce(&mut doc, |d| {
        let mut ids = |p: &str| count.id(p);
        let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
        gone = redraw_plugin_shape(d, &mut cx, &Redraw { drawing_id: Some(&did), plugin_id: "p", kind: "k", props: &Map::new(), list: &[], inst: "nothing" }).unwrap_err();
    });
    assert_eq!(json!(gone), t["gone"]);

    // Edited point by point, or with no record of where it was drawn: centred where it was.
    for (what, start, props, count_from, doc_key, made_key) in [("centred", &t["edited"], json!({ "a": 2 }), 200, "centredDoc", "centred"), ("plain", &t["noRecord"], json!({ "a": 3 }), 300, "plainDoc", "plain")] {
        let mut doc = start.clone();
        let mut count = Count(count_from);
        let mut made = None;
        produce(&mut doc, |d| {
            let mut ids = |p: &str| count.id(p);
            let mut cx = Cx { kinds: &kinds, known_font: &known, ids: &mut ids };
            made = Some(redraw_plugin_shape(d, &mut cx, &Redraw { drawing_id: Some(&did), plugin_id: "q", kind: "blob", props: props.as_object().unwrap(), list: &list(&g["bigger"]), inst: &second.inst }).unwrap());
        });
        check(&format!("{what}: the drawing"), &doc, &t[doc_key]);
        check(&format!("{what}: the shape"), &made_json(&made.unwrap(), true), &t[made_key]);
    }

    // Which shape the selection is.
    let layer = two["layers"][0]["id"].as_str().unwrap();
    let ids: Vec<String> = list(&t["ids"]).iter().map(|v| v.as_str().unwrap().to_string()).collect();
    let pick = |doc: &Value, sel: &[String]| picked_plugin_shape(doc, sel, Some(layer), 0.0).map_or(Value::Null, |p| json!({ "pluginId": p.plugin_id, "kind": p.kind, "inst": p.inst, "props": p.props, "drawingId": p.drawing_id, "placeholder": p.placeholder }));
    let got = vec![pick(&two, &[]), pick(&two, &ids[0..1]), pick(&two, &ids[1..2]), pick(&two, &ids[2..3]), pick(&two, &[ids[0].clone(), ids[2].clone()]), pick(&two, &["unknown-id".to_string()]), pick(&two, &ids), pick(&with_empty, &ids[0..1])];
    check("the picked shape", &Value::Array(got), &t["picks"]);
}
