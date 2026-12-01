//! The look-through camera's pointer mapping held to today's: `native/goldens/camera-pointer`, written by
//! `test/native/camera-pointer.gen.test.ts` (today's `overlayCamera` on a real store, and `engine.toDocPoint`'s inverse of it).
//! The page point under the pen goes in, the art point comes out, for cameras with pan, zoom, turn and a fit, layers at other
//! depths, drawing tools and stage tools.

use std::io::Read;
use std::path::PathBuf;

use fl_doc::camera::tool_camera;
use fl_doc::symbols::{apply_mat, invert};
use serde_json::Value;

fn cases() -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/camera-pointer/cases.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e} (see the generator)", path.display()))).read_to_string(&mut text).unwrap();
    serde_json::from_str::<Value>(&text).unwrap()["cases"].as_array().unwrap().clone()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn the_pen_lands_where_today_puts_it() {
    let cases = cases();
    assert!(cases.len() > 300, "{} cases", cases.len());
    let (mut mapped, mut plain) = (0, 0);
    for c in &cases {
        let doc = &c["doc"];
        let layer = c["layerId"].as_str();
        let through = c["through"].as_bool().unwrap();
        let tool = c["tool"].as_str().unwrap();
        let m = tool_camera(doc, c["frame"].as_f64().unwrap(), layer, tool, through);
        let label = format!("depth {} through {through} picked {} tool {tool}", c["depth"], c["picked"]);
        match (&c["matrix"], m) {
            (Value::Null, None) => plain += 1,
            (Value::Array(want), Some(got)) => {
                mapped += 1;
                for (i, w) in want.iter().enumerate() {
                    assert!(close(w.as_f64().unwrap(), got[i]), "{label}: matrix [{i}] {w} vs {}", got[i]);
                }
            }
            (want, got) => panic!("{label}: today {want}, native {got:?}"),
        }
        for p in c["points"].as_array().unwrap() {
            let (x, y) = (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap());
            let art = m.map_or((x, y), |m| apply_mat(&invert(&m), x, y));
            assert!(close(art.0, p["art"]["x"].as_f64().unwrap()) && close(art.1, p["art"]["y"].as_f64().unwrap()), "{label}: ({x}, {y}) is {art:?}, today {}", p["art"]);
        }
    }
    assert!(mapped > 100 && plain > 50, "{mapped} mapped, {plain} plain");
}
