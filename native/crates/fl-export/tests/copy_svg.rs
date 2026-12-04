//! `shapes_to_svg` (Edit > Copy as SVG) held to what today's `shapesToSvg` writes (native/goldens/geom/editops/copysvg).

use fl_export::svg::shapes_to_svg;
use fl_format::load::Blobs;
use serde_json::Value;
use std::io::Read;

#[test]
fn copy_as_svg_matches() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/geom/editops/copysvg.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    let doc = serde_json::json!({"width": 400, "height": 300, "layers": [], "drawings": {}});
    let blobs = Blobs::new();
    let cases = v["cases"].as_array().unwrap();
    assert!(cases.len() >= 30);
    for (i, c) in cases.iter().enumerate() {
        let shapes: Vec<Value> = c["shapes"].as_array().unwrap().clone();
        let b = &c["bounds"];
        let bounds = (b["x"].as_f64().unwrap(), b["y"].as_f64().unwrap(), b["w"].as_f64().unwrap(), b["h"].as_f64().unwrap());
        let got = shapes_to_svg(&doc, &blobs, &shapes, bounds);
        match (&c["out"], got) {
            (Value::Null, None) => {}
            (want, Some((svg, left))) => {
                assert_eq!(svg, want["svg"].as_str().unwrap(), "case {i}");
                assert_eq!(left as u64, want["left"].as_u64().unwrap(), "case {i}: left out");
            }
            (want, got) => panic!("case {i}: want {want}, got {got:?}"),
        }
    }
}
