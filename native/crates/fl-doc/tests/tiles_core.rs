//! The tile functions held to today's: `native/goldens/tiles/core.json.gz` is written by `test/native/tiles.gen.test.ts` (each function
//! called on a spread of arguments, with what it gave and what it changed in place).

use fl_doc::tiles::cells::*;
use fl_doc::tiles::data::coerce_data;
use fl_doc::tiles::shapes::*;
use fl_doc::tiles::terrain::*;
use serde_json::{json, Value};
use std::io::Read;

fn golden() -> Vec<Value> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/tiles/core.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).expect("goldens/tiles exists (see the generator)")).read_to_string(&mut text).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["cases"].as_array().unwrap().clone()
}

fn fnv(bytes: &[u8]) -> String {
    fl_format::load::fnv1a(bytes)
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
        // A missing result is null on one side and absent on the other.
        _ => a == b,
    }
}

fn u32s(v: &Value) -> Vec<u32> {
    v.as_array().unwrap().iter().map(|c| c.as_f64().unwrap() as i64 as u32).collect()
}

fn i(v: &Value) -> i64 {
    v.as_f64().unwrap() as i64
}

fn x(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn mode(v: &Value) -> Mode {
    Mode::of(v.as_str().unwrap()).unwrap()
}

fn hex(v: &Value) -> Vec<u8> {
    let h = v["$hex"].as_str().unwrap();
    (0..h.len() / 2).map(|k| u8::from_str_radix(&h[k * 2..k * 2 + 2], 16).unwrap()).collect()
}

fn shape(v: &Value) -> Shape {
    Shape::from_value(v).unwrap()
}

fn pts(p: &[Pt]) -> Value {
    json!(p.iter().map(|(a, b)| json!({"x": a, "y": b})).collect::<Vec<_>>())
}

fn around(v: &Value) -> Around {
    let mut out: Around = [None; 8];
    for (k, p) in PEERING.iter().enumerate() {
        out[k] = v.get(p.0).and_then(Value::as_f64).map(|n| n as u32);
    }
    out
}

fn around_json(a: &Around) -> Value {
    let mut m = serde_json::Map::new();
    for (k, p) in PEERING.iter().enumerate() {
        if let Some(v) = a[k] {
            m.insert(p.0.to_string(), json!(v));
        }
    }
    Value::Object(m)
}

/// Runs one case: what the function gives, and the arguments it changed.
fn run(fn_name: &str, a: &[Value]) -> (Value, Vec<Value>) {
    let nothing = Vec::new();
    match fn_name {
        "flagMatrix" => (json!(flag_matrix(x(&a[0]) as i64 as u32)), nothing),
        "rotateFlags" => (json!(rotate_flags(x(&a[0]) as i64 as u32, i(&a[1]) as i32)), nothing),
        "mirrorFlags" => (json!(mirror_flags(x(&a[0]) as i64 as u32, a[1] == "x")), nothing),
        "makeCell" => (json!(make_cell(x(&a[0]) as u32, x(&a[1]) as i64 as u32)), nothing),
        "cellFlags" => (json!(cell_flags(x(&a[0]) as i64 as u32)), nothing),
        "cellKey" => (json!(cell_key(x(&a[0]) as i64 as u32)), nothing),
        "clampTile" => (json!(clamp_tile(x(&a[0]), 16.0)), nothing),
        "clampGrid" => (json!(clamp_grid(a[0].as_f64().unwrap_or(f64::NAN), x(&a[1]))), nothing),
        "cellLine" => (json!(cell_line(i(&a[0]), i(&a[1]), i(&a[2]), i(&a[3])).iter().map(|(p, q)| json!({"x": p, "y": q})).collect::<Vec<_>>()), nothing),
        "fillCellRect" => {
            let mut c = u32s(&a[0]);
            let n = fill_cell_rect(&mut c, i(&a[1]), i(&a[2]), i(&a[3]), i(&a[4]), i(&a[5]), i(&a[6]), x(&a[7]) as u32);
            (json!(n), vec![json!(c)])
        }
        "floodCells" => {
            let mut c = u32s(&a[0]);
            let n = flood_cells(&mut c, i(&a[1]), i(&a[2]), i(&a[3]), i(&a[4]), x(&a[5]) as u32);
            (json!(n), vec![json!(c)])
        }
        "setCell" => {
            let mut c = u32s(&a[0]);
            let n = set_cell(&mut c, i(&a[1]), i(&a[2]), i(&a[3]), i(&a[4]), x(&a[5]) as u32);
            (json!(n), vec![json!(c)])
        }
        "resizeTilemap" => (json!(resize_cells(&u32s(&a[0]), i(&a[1]), i(&a[2]), i(&a[3]), i(&a[4]))), nothing),
        "usedKeys" => (json!(used_keys(&u32s(&a[0]))), nothing),
        "getCell" => (json!(get_cell(&u32s(&a[0]), i(&a[1]), i(&a[2]), i(&a[3]), i(&a[4]))), nothing),
        "tileLoopLength" | "tileFrameIndex" => {
            let tile = json!({"frames": a[0].as_array().unwrap().iter().map(|d| json!({"duration": d})).collect::<Vec<_>>()});
            if fn_name == "tileLoopLength" { (json!(fl_doc::tiles::model::tile_loop_length(&tile)), nothing) } else { (json!(fl_doc::tiles::model::tile_frame_index(&tile, x(&a[1]))), nothing) }
        }
        "docToCell" => {
            let mut doc = json!({"width": 80, "height": 80, "tileset": {"tileWidth": 8, "tileHeight": 8, "tiles": [], "nextKey": 1}});
            if x(&a[0]) > 0.0 {
                doc["tileset"]["gridX"] = a[0].clone();
            }
            if x(&a[1]) > 0.0 {
                doc["tileset"]["gridY"] = a[1].clone();
            }
            let layer = json!({"pixelSize": a[2]});
            let (cx, cy) = fl_doc::tiles::model::doc_to_cell(&doc, &layer, x(&a[3]), x(&a[4]));
            (json!({"x": cx, "y": cy}), nothing)
        }
        "boxFromCorners" => (box_from_corners(x(&a[0]), x(&a[1]), x(&a[2]), x(&a[3]), x(&a[4]), x(&a[5])).to_value(), nothing),
        "validShape" => (json!(valid_shape(&shape(&a[0]))), nothing),
        "shapePoints" => (pts(&shape_points(&shape(&a[0]))), nothing),
        "isWholeTile" => (json!(is_whole_tile(&shape(&a[0]), x(&a[1]), x(&a[2]))), nothing),
        "shapeHas" => (json!(shape_has(&shape(&a[0]), x(&a[1]), x(&a[2]))), nothing),
        "moveShape" => (move_shape(&shape(&a[0]), x(&a[1]), x(&a[2]), x(&a[3]), x(&a[4])).to_value(), nothing),
        "cleanCollision" => {
            let shapes = shapes_of(Some(&a[0]));
            let one_way = a[0].get("oneWay") == Some(&json!(true));
            (clean_collision(&shapes, one_way).unwrap_or(Value::Null), nothing)
        }
        "fitShapes" => {
            let shapes: Vec<Shape> = a[0].as_array().unwrap().iter().map(shape).collect();
            let r = fit_shapes(&shapes, (x(&a[1]["w"]), x(&a[1]["h"])), (x(&a[2]["w"]), x(&a[2]["h"])));
            (json!(r.iter().map(Shape::to_value).collect::<Vec<_>>()), nothing)
        }
        "slotPoints" => {
            let r = slot_points(&shapes_of(Some(&a[0])), x(&a[1]) as i64 as u32, x(&a[2]), x(&a[3]), x(&a[4]), x(&a[5]), x(&a[6]));
            (json!(r.iter().map(|p| pts(p)).collect::<Vec<_>>()), nothing)
        }
        "coerceData" => (coerce_data(a[0].as_str().unwrap(), &a[1]).unwrap_or(Value::Null), nothing),
        "modeUses" => (json!(mode_uses(mode(&a[0]), a[1].as_str().unwrap())), nothing),
        "edgeCombos" => (json!(edge_combos(mode(&a[0]))), nothing),
        "drawEdgeTile" => {
            let bits: Vec<&str> = a[0].as_array().unwrap().iter().map(|b| b.as_str().unwrap()).collect();
            let c = a[3].as_array().unwrap();
            let px = draw_edge_tile(&bits, x(&a[1]) as usize, x(&a[2]) as usize, [x(&c[0]) as u8, x(&c[1]) as u8, x(&c[2]) as u8]);
            (json!({"bytes": px.len(), "fnv": fnv(&px)}), nothing)
        }
        "wantedBits" => {
            let g: Vec<Option<u32>> = a[0].as_array().unwrap().iter().map(|v| v.as_f64().map(|n| n as u32)).collect();
            let r = wanted_bits(&|dx, dy| PEERING.iter().position(|p| p.1 == dx && p.2 == dy).and_then(|k| g[k]));
            (around_json(&r), nothing)
        }
        "mismatch" => (json!(mismatch(&a[0], &around(&a[1]), mode(&a[2]))), nothing),
        "bestTile" => {
            let tiles: Vec<&Value> = a[0].as_array().unwrap().iter().collect();
            let cur = a[3].as_f64().map(|n| n as u32);
            (best_tile(&tiles, &around(&a[1]), mode(&a[2]), cur).map(|t| t["key"].clone()).unwrap_or(Value::Null), nothing)
        }
        "healCells" => {
            let mut c = u32s(&a[0]);
            let n = heal_cells(&mut c, i(&a[1]), i(&a[2]), &a[3], i(&a[4]), i(&a[5]), i(&a[6]), i(&a[7]));
            (json!(n), vec![json!(c)])
        }
        "placeWithEdges" => {
            let mut c = u32s(&a[0]);
            let n = place_with_edges(&mut c, i(&a[1]), i(&a[2]), &a[3], i(&a[4]), i(&a[5]), x(&a[6]) as u32);
            (json!(n), vec![json!(c)])
        }
        "changedBox" => {
            let r = changed_box(&u32s(&a[0]), &u32s(&a[1]), i(&a[2]));
            (r.map(|(x0, y0, x1, y1)| json!({"x0": x0, "y0": y0, "x1": x1, "y1": y1})).unwrap_or(Value::Null), nothing)
        }
        "guessBits" => (guess_bits(&hex(&a[0]), x(&a[1]) as usize, x(&a[2]) as usize, x(&a[3]) as u32, mode(&a[4])), nothing),
        other => panic!("no function {other} here yet"),
    }
}

#[test]
fn the_tile_functions_give_what_todays_give() {
    let cases = golden();
    let mut counts = std::collections::BTreeMap::new();
    for (n, c) in cases.iter().enumerate() {
        let name = c["fn"].as_str().unwrap();
        let args = c["args"].as_array().unwrap();
        let (ret, out) = run(name, args);
        let want = c.get("ret").cloned().unwrap_or(Value::Null);
        assert!(same(&ret, &want), "case {n}: {name}({args:?})\n  rust    {ret}\n  today's {want}");
        if let Some(outs) = c.get("out").and_then(Value::as_array) {
            for (k, o) in outs.iter().enumerate() {
                assert!(same(&out[k], o), "case {n}: {name}({args:?}) changed argument {k}\n  rust    {}\n  today's {o}", out[k]);
            }
        }
        *counts.entry(name.to_string()).or_insert(0) += 1;
    }
    assert!(counts.len() > 30, "the golden covers {} functions", counts.len());
}
