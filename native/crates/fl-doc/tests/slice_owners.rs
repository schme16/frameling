//! Slices on every board, held to today's TypeScript (`test/native/pixelrest3.gen.test.ts` writes `native/goldens/pixelrest3/slice-owners.json.gz`).

use fl_doc::pixel_slices::{find_slice_any, slice_owners};
use serde_json::Value;
use std::io::Read;

fn golden() -> Value {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest3/slice-owners.json.gz");
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(&path).unwrap()).read_to_string(&mut text).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_layers_with_slices_come_in_todays_order_on_every_board() {
    let g = golden();
    for case in g.as_array().unwrap() {
        let doc = &case["doc"];
        for o in case["owners"].as_array().unwrap() {
            let active = o["active"].as_str();
            let got: Vec<(String, String, bool, String)> = slice_owners(doc, active)
                .iter()
                .map(|w| (w.board_id.clone(), w.board_name.clone(), w.open, w.layer(doc)["id"].as_str().unwrap().to_string()))
                .collect();
            let want: Vec<(String, String, bool, String)> = o["owners"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| (w["board"].as_str().unwrap().into(), w["name"].as_str().unwrap().into(), w["open"].as_bool().unwrap(), w["layer"].as_str().unwrap().into()))
                .collect();
            assert_eq!(got, want, "owners with {active:?} active");
        }
        for f in case["found"].as_array().unwrap() {
            let id = f["id"].as_str().unwrap();
            let got = find_slice_any(doc, id).map(|(o, si)| (o.layer(doc)["id"].as_str().unwrap().to_string(), o.open, si));
            let want = f["found"].as_object().map(|w| (w["layer"].as_str().unwrap().to_string(), w["open"].as_bool().unwrap(), w["index"].as_u64().unwrap() as usize));
            assert_eq!(got, want, "finding {id}");
        }
    }
}
