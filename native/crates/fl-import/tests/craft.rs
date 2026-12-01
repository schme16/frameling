//! VectorCraft files held to today's reader (`native/goldens/import/vectorcraft`): the same boards, layers, shapes, notes and errors, and the
//! same drawings made from them.

mod common;

use common::*;
use fl_import::craft::build::{craft_counts, craft_doc, craft_pieces};
use fl_import::craft::vectorcraft::{VectorcraftFile, read_vectorcraft};
use fl_import::pieces::{Pieces, Stage, doc_from_pieces};
use serde_json::{Value, json};

fn file_json(f: &VectorcraftFile) -> Value {
    json!({
        "title": f.title,
        "boards": f.boards.iter().map(|b| json!({"name": b.name, "x": b.x, "y": b.y, "width": b.width, "height": b.height, "layers": b.layers.iter().map(|l| {
            let mut o = json!({"name": l.name, "visible": l.visible, "shapes": l.shapes});
            if let Some(op) = l.opacity { o["opacity"] = json!(op); }
            if l.locked { o["locked"] = json!(true); }
            o
        }).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "swatches": f.swatches.iter().map(|(n, c)| json!({"name": n, "color": c})).collect::<Vec<_>>(),
        "left": f.left, "info": f.info,
        "counts": {"shapes": f.counts.shapes, "text": f.counts.text, "gradients": f.counts.gradients, "layers": f.counts.layers},
    })
}

fn pieces_json(p: &Pieces) -> Value {
    let mut o = json!({"width": p.width, "height": p.height, "layers": p.layers, "drawings": p.drawings, "folders": p.folders});
    if let Some(s) = &p.swatches {
        o["swatches"] = json!(s.iter().map(|(n, c)| json!({"name": n, "color": c})).collect::<Vec<_>>());
    }
    if let Some(k) = p.scale {
        o["scale"] = json!(k);
    }
    o
}

#[test]
fn every_vectorcraft_file_reads_and_builds_the_way_today_does() {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(goldens("vectorcraft").join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts")).unwrap();
    let mut count = 0;
    for (name, want) in all["cases"].as_object().unwrap() {
        let bytes = std::fs::read(goldens("vectorcraft").join(format!("{name}.vectorcraft"))).unwrap();
        counter();
        let file = match read_vectorcraft(&bytes) {
            Ok(f) => f,
            Err(e) => {
                assert_eq!(want["error"], json!(e.0), "{name}: the error");
                count += 1;
                continue;
            }
        };
        assert!(want.get("error").is_none(), "{name}: today says {} and native reads it", want["error"]);
        if let Some(d) = first_diff(&file_json(&file), &want["file"], "file") {
            panic!("{name}: {d}");
        }
        counter();
        let (doc, scale, first) = craft_doc(&file, "Craft");
        let _ = first;
        if let Some(d) = first_diff(&plain(&doc, &fl_format::blobs::Blobs::new()), &want["doc"], "doc") {
            panic!("{name}: {d}");
        }
        if let Some(d) = first_diff(&json!(scale), &want["scale"], "scale") {
            panic!("{name}: {d}");
        }
        counter();
        let pieces = craft_pieces(&file, None, 24.0);
        let _ = doc_from_pieces;
        if let Some(d) = first_diff(&pieces_json(&pieces), &want["pieces"], "pieces") {
            panic!("{name}: {d}");
        }
        counter();
        let into = craft_pieces(&file, Some(Stage { width: 80.0, height: 50.0 }), 12.0);
        if let Some(d) = first_diff(&pieces_json(&into), &want["into"], "into") {
            panic!("{name}: {d}");
        }
        let (a, b) = (craft_counts(&file, false), craft_counts(&file, true));
        if let Some(d) = first_diff(&json!([{"shapes": a.0, "text": a.1}, {"shapes": b.0, "text": b.1}]), &want["counts"], "counts") {
            panic!("{name}: {d}");
        }
        count += 1;
    }
    fl_doc::doc::set_uid_source(None);
    assert!(count > 25, "{count} files");
}
