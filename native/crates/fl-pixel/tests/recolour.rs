//! "Recolour the whole drawing" held to today's (`src/tools/recolour.ts`): `test/native/recolour.gen.test.ts` writes
//! `native/goldens/recolour/recolour.json.gz` with the colour mapper, what each Where means, whole recolours and the colours
//! a drawing uses, on a drawing with every kind of colour in it.

use fl_doc::draft::produce;
use fl_format::blobs::Blobs;
use fl_pixel::mask::Mask;
use fl_pixel::recolour::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/recolour/recolour.json.gz");
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn unhex(t: &str) -> Vec<u8> {
    (0..t.len() / 2).map(|i| u8::from_str_radix(&t[i * 2..i * 2 + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The golden's document with each pixel drawing's hex turned into a blob.
fn load(doc: &Value) -> (Value, Blobs) {
    let mut doc = doc.clone();
    let mut blobs = Blobs::new();
    for (id, d) in doc["drawings"].as_object_mut().unwrap() {
        if d["kind"] == "pixel" {
            let key = format!("drawing:{id}");
            blobs.insert(key.clone(), unhex(d["pixels"].as_str().unwrap()));
            d["pixels"] = json!({"$blob": key});
        }
    }
    (doc, blobs)
}

/// A document with its blobs written out as hex again, as the generator writes them.
fn plain(doc: &Value, blobs: &Blobs, extra: &[(String, Vec<u8>)]) -> Value {
    match doc {
        Value::Object(o) if o.len() == 1 && o.contains_key("$blob") => {
            let key = o["$blob"].as_str().unwrap();
            let bytes = extra.iter().find(|(k, _)| k == key).map(|(_, b)| b.clone()).or_else(|| blobs.get(key).cloned()).unwrap_or_default();
            json!(hex(&bytes))
        }
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), plain(v, blobs, extra))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(|v| plain(v, blobs, extra)).collect()),
        _ => doc.clone(),
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        _ => a == b,
    }
}

fn place_of(v: &Value) -> Place {
    let mask = v["mask"].as_object().map(|m| Mask {
        width: m["width"].as_u64().unwrap() as usize,
        height: m["height"].as_u64().unwrap() as usize,
        bits: m["on"].as_array().unwrap().iter().map(|b| b.as_u64().unwrap() as u8).collect(),
        soft: None,
    });
    Place {
        frame: v["frame"].as_i64().unwrap(),
        layer_id: v["layerId"].as_str().map(String::from),
        selection: v["selection"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect(),
        pixel_mask: mask,
    }
}

fn scope_json(s: &Option<Scope>) -> Value {
    let Some(s) = s else { return Value::Null };
    let mut drawings: Vec<(String, Value)> = s
        .drawings
        .iter()
        .map(|(id, part)| {
            let v = match part {
                None => Value::Null,
                Some(p) => {
                    let shapes = p.shapes.as_ref().map(|h| {
                        let mut v: Vec<&String> = h.iter().collect();
                        v.sort();
                        json!(v)
                    });
                    json!({"shapes": shapes.unwrap_or(Value::Null), "mask": p.mask.as_ref().map(|m| json!(m.bits.iter().map(|b| *b as u64).sum::<u64>())).unwrap_or(Value::Null)})
                }
            };
            (id.clone(), v)
        })
        .collect();
    drawings.sort_by(|a, b| a.0.cmp(&b.0));
    let mut layers: Vec<&String> = s.layers.iter().collect();
    layers.sort();
    json!({"drawings": drawings.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(), "layers": layers})
}

#[test]
fn the_colour_mapper_is_todays() {
    let g = golden();
    let rgbs: Vec<[u8; 3]> = vec![[255, 0, 0], [254, 1, 1], [238, 17, 17], [200, 0, 0], [170, 0, 0], [0, 255, 0], [0, 0, 255], [10, 10, 10], [255, 255, 255], [240, 20, 30], [128, 0, 0]];
    for case in g["mapper"].as_array().unwrap() {
        let (from, to, closeness) = (case["from"].as_str().unwrap(), case["to"].as_str().unwrap(), case["closeness"].as_f64().unwrap());
        let m = colour_mapper(from, to, closeness);
        let got: Vec<Value> = rgbs.iter().map(|c| m(*c).map(|r| json!(r)).unwrap_or(Value::Null)).collect();
        assert_eq!(Value::Array(got), case["out"], "{from} to {to} at {closeness}");
    }
}

#[test]
fn each_where_means_what_it_does_today() {
    let g = golden();
    let (doc, _) = load(&g["doc"]);
    for case in g["scopes"].as_array().unwrap() {
        let place = place_of(&case["place"]);
        let which = Where::from_word(case["where"].as_str().unwrap());
        assert_eq!(scope_json(&scope_of(&doc, which, &place)), case["scope"], "{} at {:?}", case["where"], case["place"]);
    }
}

#[test]
fn recolours_make_what_todays_makes() {
    let g = golden();
    let (doc, blobs) = load(&g["doc"]);
    for (n, case) in g["recolours"].as_array().unwrap().iter().enumerate() {
        let place = place_of(&case["place"]);
        let which = Where::from_word(case["where"].as_str().unwrap());
        let opts = Options { closeness: case["opts"]["closeness"].as_f64().unwrap_or(0.0), background: case["opts"]["background"].as_bool().unwrap_or(false), scope: scope_of(&doc, which, &place) };
        let (from, to) = (case["from"].as_str().unwrap(), case["to"].as_str().unwrap());
        let r = recolour_doc(&doc, &blobs, from, to, &opts);
        let tag = format!("case {n}: {} {from} to {to} {:?}", case["where"], case["opts"]);
        assert_eq!(r.colours as u64, case["colours"].as_u64().unwrap(), "{tag}: colours");
        assert_eq!(r.pixels as u64, case["pixels"].as_u64().unwrap(), "{tag}: pixels");
        assert_eq!(json!(r.drawings), case["drawings"], "{tag}: drawings");
        let swaps: Vec<Value> = r.swaps.iter().map(|(a, b)| json!({"from": a, "to": b})).collect();
        assert_eq!(Value::Array(swaps), case["swaps"], "{tag}: swaps");
        let shown = plain(&r.doc, &blobs, &r.blobs);
        let want = &case["doc"];
        assert!(same(&shown, want), "{tag}: the document\n got {}\nwant {}", shown, want);
        // What the window writes into the open document.
        let mut applied = doc.clone();
        let mut keyed = Blobs::new();
        for (k, b) in blobs.iter() {
            keyed.insert(k.clone(), b.clone());
        }
        let mut keys = HashMap::new();
        for (k, bytes) in &r.blobs {
            keys.insert(k.clone(), format!("applied:{k}"));
            keyed.insert(format!("applied:{k}"), bytes.clone());
        }
        produce(&mut applied, |d| apply_to(d, &r, &keys));
        let shown = plain(&applied, &keyed, &[]);
        assert!(same(&shown, &case["applied"]), "{tag}: the applied document\n got {}\nwant {}", shown, case["applied"]);
    }
}

#[test]
fn the_colours_a_drawing_uses_are_todays() {
    let g = golden();
    let (doc, blobs) = load(&g["doc"]);
    for case in g["used"].as_array().unwrap() {
        let place = place_of(&case["place"]);
        let which = Where::from_word(case["where"].as_str().unwrap());
        let scope = scope_of(&doc, which, &place);
        let got = used_colours(&doc, &blobs, case["limit"].as_u64().unwrap() as usize, scope.as_ref());
        assert_eq!(json!(got), case["colours"], "{} at {:?}", case["where"], case["place"]);
    }
}
