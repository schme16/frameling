//! Export tileset held to the files today's TypeScript writes (`test/native/tilesetExport.gen.test.ts`, goldens in `native/goldens/tiles`):
//! the text files byte for byte, the picture by its pixels (the two PNG writers compress differently).

use fl_export::lottie_build::base64_decode;
use fl_export::pngio::decode_png;
use fl_export::tileset::{tileset_files, tileset_problem, TilesetSettings};
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens/tiles")
}

fn read_gz(rel: &str) -> Value {
    let mut s = Vec::new();
    flate2::read::GzDecoder::new(std::fs::read(dir().join(rel)).unwrap().as_slice()).read_to_end(&mut s).unwrap();
    serde_json::from_slice(&s).unwrap()
}

#[test]
fn every_file_matches_todays() {
    let cases = read_gz("export.json.gz");
    let cases = cases.as_array().unwrap();
    assert!(cases.len() >= 20);
    let mut checked = 0;
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let doc_name = c["doc"].as_str().unwrap();
        let loaded = fl_format::load::load_file(&std::fs::read(dir().join("export-docs").join(format!("{doc_name}.frameling"))).unwrap()).unwrap();
        let settings: TilesetSettings = serde_json::from_value(c["settings"].clone()).unwrap();
        let made = tileset_files(&loaded.doc, &loaded.blobs, &settings, c["frame"].as_f64().unwrap()).unwrap();
        let want = c["files"].as_array().unwrap();
        let got_names: Vec<&str> = made.iter().map(|f| f.0.as_str()).collect();
        let want_names: Vec<&str> = want.iter().map(|f| f["name"].as_str().unwrap()).collect();
        assert_eq!(got_names, want_names, "{name}: which files");
        for (got, w) in made.iter().zip(want) {
            let bytes = base64_decode(w["base64"].as_str().unwrap());
            if got.0.ends_with(".png") {
                let (a, b) = (decode_png(&got.1).unwrap(), decode_png(&bytes).unwrap());
                assert_eq!((a.width, a.height), (b.width, b.height), "{name}: {} size", got.0);
                let at = a.rgba.iter().zip(&b.rgba).position(|(x, y)| x != y);
                assert!(at.is_none(), "{name}: {} differs at byte {:?}", got.0, at);
            } else {
                let (a, b) = (String::from_utf8_lossy(&got.1), String::from_utf8_lossy(&bytes));
                if a != b {
                    let line = a.lines().zip(b.lines()).position(|(x, y)| x != y).unwrap_or(0);
                    panic!("{name}: {} differs at line {}:\nnative: {}\ntoday:  {}", got.0, line + 1, a.lines().nth(line).unwrap_or(""), b.lines().nth(line).unwrap_or(""));
                }
            }
            checked += 1;
        }
    }
    assert!(checked > 80, "{checked} files checked");
}

#[test]
fn a_document_with_no_tiles_says_so() {
    let loaded = fl_format::load::load_file(&std::fs::read(dir().join("export-docs/empty.frameling")).unwrap()).unwrap();
    let p = tileset_problem(&loaded.doc, &TilesetSettings::default());
    assert!(p.unwrap().contains("no tiles"));
    let mut loaded = fl_format::load::load_file(&std::fs::read(dir().join("export-docs/props.frameling")).unwrap()).unwrap();
    assert!(tileset_problem(&loaded.doc, &TilesetSettings::default()).is_none());
    loaded.doc["tileset"]["tileWidth"] = serde_json::json!(2000);
    assert!(tileset_problem(&loaded.doc, &TilesetSettings { scale: 8, ..Default::default() }).unwrap().contains("8192"));
}
