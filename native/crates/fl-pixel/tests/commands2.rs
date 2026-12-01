//! The pixel turns and outlines held to what today's TypeScript does (`test/native/commands2.gen.test.ts` writes `native/goldens/commands2/pixel-ops.json.gz`).

use fl_pixel::mask::{rect_mask, Box4, Mask};
use fl_pixel::transform::*;
use serde_json::Value;
use std::io::Read;

fn golden(name: &str) -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/commands2").join(name);
    let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut text = String::new();
    flate2::read::GzDecoder::new(file).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn bytes(v: &Value) -> Vec<u8> {
    v.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect()
}

fn sel(c: &Value, w: usize, h: usize) -> Mask {
    let s: Vec<i64> = c["sel"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).collect();
    rect_mask(w, h, s[0], s[1], s[2], s[3])
}

#[test]
fn turns_and_outlines_match_todays() {
    let g = golden("pixel-ops.json.gz");
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() > 50);
    for (n, c) in cases.iter().enumerate() {
        let (w, h) = (c["w"].as_u64().unwrap() as usize, c["h"].as_u64().unwrap() as usize);
        let px = bytes(&c["pixels"]);
        let op = c["op"].as_str().unwrap();
        let at = format!("case {n} {op}");
        let want = (!c["out"].is_null()).then(|| bytes(&c["out"]));
        match op {
            "quarter" => assert_eq!(Some(rotate_quarter(&px, w, h, c["turns"].as_i64().unwrap(), Around::Content)), want, "{at}"),
            "smooth" => assert_eq!(Some(rotate_smooth(&px, w, h, c["degrees"].as_f64().unwrap(), Around::Content)), want, "{at}"),
            "outline" => {
                let at_where = if c["where"] == "outside" { OutlineWhere::Outside } else { OutlineWhere::Inside };
                let (out, changed) = outline(&px, w, h, [29, 27, 38, 255], at_where, c["corners"].as_bool().unwrap());
                assert_eq!(Some(out), want, "{at}");
                assert_eq!(changed as u64, c["changed"].as_u64().unwrap(), "{at}");
            }
            "quarter-in-selection" | "smooth-in-selection" => {
                let m = sel(c, w, h);
                let f = |p: &[u8], b: Option<Box4>| {
                    let a = b.map_or(Around::Content, Around::Box);
                    Some(if op == "quarter-in-selection" { rotate_quarter(p, w, h, c["turns"].as_i64().unwrap(), a) } else { rotate_smooth(p, w, h, c["degrees"].as_f64().unwrap(), a) })
                };
                let got = apply_in_selection(&px, &m, SelectionKind::Transform, &f);
                assert_eq!(got.as_ref().map(|a| a.pixels.clone()), want, "{at}");
                if let Some(a) = got {
                    assert_eq!(a.mask.bits, bytes(&c["mask"]), "{at} mask");
                }
            }
            "outline-in-selection" => {
                let m = sel(c, w, h);
                let at_where = if c["where"] == "outside" { OutlineWhere::Outside } else { OutlineWhere::Inside };
                let f = |p: &[u8], _b: Option<Box4>| {
                    let (o, n) = outline(p, w, h, [29, 27, 38, 255], at_where, false);
                    (n > 0).then_some(o)
                };
                assert_eq!(apply_in_selection(&px, &m, SelectionKind::Outline, &f).map(|a| a.pixels), want, "{at}");
            }
            _ => panic!("unknown op {op}"),
        }
    }
}
