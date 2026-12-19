//! Aseprite files held to today's importer (`native/goldens/import/aseprite`): the same documents, ids, notes and pixels.

mod common;

use common::*;
use fl_doc::draft::produce;
use fl_import::aseprite::{Target, TargetTileset, aseprite_doc, aseprite_pieces, merge_pieces, parse_aseprite};
use serde_json::{Value, json};

fn cases() -> serde_json::Map<String, Value> {
    let text = std::fs::read_to_string(goldens("aseprite").join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts");
    serde_json::from_str::<Value>(&text).unwrap().as_object().unwrap().clone()
}

#[test]
fn every_file_makes_the_document_today_makes() {
    let mut count = 0;
    for (name, want) in cases() {
        // "deep" has its own test: folders go deeper than they did in the app these answers came from.
        if name == "add" || name == "deep" {
            continue;
        }
        let bytes = std::fs::read(goldens("aseprite").join(format!("{name}.aseprite"))).unwrap();
        let file = parse_aseprite(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        counter();
        let made = aseprite_doc(&file, "sprite").unwrap_or_else(|e| panic!("{name}: {e}"));
        let doc = plain(&made.doc, &made.blobs);
        if let Some(d) = first_diff(&doc, &want["doc"], "doc") {
            panic!("{name}: {d}");
        }
        assert_eq!(json!(made.notes), want["notes"], "{name}: the notes");
        count += 1;
    }
    fl_doc::doc::set_uid_source(None);
    assert!(count > 20, "{count} files checked");
}

#[test]
fn groups_past_eight_levels_stay_folders() {
    let bytes = std::fs::read(goldens("aseprite").join("deep.aseprite")).unwrap();
    let file = parse_aseprite(&bytes).unwrap();
    let made = aseprite_doc(&file, "sprite").unwrap();
    let groups = file.layers.iter().filter(|l| l.kind == 1).count();
    let folders = made.doc["folders"].as_object().unwrap();
    assert!(groups > 8, "the file nests {groups}");
    assert_eq!(folders.len(), groups);
    let deepest = folders.keys().map(|id| fl_doc::folders::folder_level(&made.doc, id)).max();
    assert!(deepest > Some(8), "{deepest:?}");
    assert!(!json!(made.notes).to_string().contains("levels deep"), "{:?}", made.notes);
}

#[test]
fn adding_to_an_open_drawing_keeps_its_rate_and_joins_the_tiles_and_palette() {
    let want = cases().remove("add").unwrap();
    let bytes = std::fs::read(goldens("aseprite").join("add.aseprite")).unwrap();
    let file = parse_aseprite(&bytes).unwrap();
    let mut host = want["host"].clone();
    let ts = &host["tileset"];
    let target = Target {
        width: 4.0,
        height: 4.0,
        fps: Some(24.0),
        tileset: Some(TargetTileset { tile_width: ts["tileWidth"].as_u64().unwrap() as usize, tile_height: ts["tileHeight"].as_u64().unwrap() as usize, next_key: ts["nextKey"].as_i64().unwrap(), grid_x: 0, grid_y: 0 }),
    };
    counter();
    let p = aseprite_pieces(&file, "add", Some(&target)).unwrap();
    produce(&mut host, |d| merge_pieces(d, &p, "add.aseprite"));
    let after = plain(&host, &p.blobs);
    if let Some(d) = first_diff(&after, &want["after"], "after") {
        panic!("{d}");
    }
    assert_eq!(json!(p.notes), want["notes"]);
    assert_eq!(p.fps, 24.0);
    fl_doc::doc::set_uid_source(None);
}
