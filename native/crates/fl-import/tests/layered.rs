//! OpenRaster and Photocraft files held to today's readers (`native/goldens/import/ora`, `.../photocraft`): the same layers, notes and errors,
//! and the same drawing made from them.

mod common;

use common::*;
use fl_import::layered::build::layered_pieces;
use fl_import::layered::model::{LayeredFile, Node};
use fl_import::layered::read::read_layered;
use fl_import::pieces::doc_from_pieces;
use serde_json::{Value, json};

fn file_json(f: &LayeredFile) -> Value {
    fn node(n: &Node) -> Value {
        match n {
            Node::Layer(l) => {
                let mut o = json!({"type": "layer", "name": l.name, "hidden": l.hidden, "opacity": l.opacity, "blend": l.blend, "clip": l.clip, "x": l.x, "y": l.y, "width": l.width, "height": l.height,
                    "pixels": {"bytes": l.pixels.len(), "fnv": fl_format::load::fnv1a(&l.pixels)}});
                if l.locked {
                    o["locked"] = json!(true);
                }
                o
            }
            Node::Group(g) => json!({"type": "group", "name": g.name, "hidden": g.hidden, "opacity": g.opacity, "blend": g.blend, "children": g.children.iter().map(node).collect::<Vec<_>>()}),
            Node::Text(_) => unreachable!("these files have no text"),
        }
    }
    json!({"format": f.format, "width": f.width, "height": f.height, "nodes": f.nodes.iter().map(node).collect::<Vec<_>>(), "left": f.left, "info": f.info})
}

fn held(dir: &str, ext: &str, least: usize) {
    let text = std::fs::read_to_string(goldens(dir).join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts");
    let all: Value = serde_json::from_str(&text).unwrap();
    let mut count = 0;
    for (name, want) in all["cases"].as_object().unwrap() {
        let bytes = std::fs::read(goldens(dir).join(format!("{name}.{ext}"))).unwrap();
        counter();
        let file = match read_layered(&bytes, &format!("{name}.{ext}")) {
            Ok(f) => f,
            Err(e) => {
                assert_eq!(want["error"], json!(e.0), "{dir}/{name}: the error");
                count += 1;
                continue;
            }
        };
        assert!(want.get("error").is_none(), "{dir}/{name}: today says {} and native reads it", want["error"]);
        if let Some(d) = first_diff(&file_json(&file), &want["file"], "file") {
            panic!("{dir}/{name}: {d}");
        }
        counter();
        let pieces = layered_pieces(&file, 24.0);
        let doc = doc_from_pieces(&pieces, "layers", None, None);
        if let Some(d) = first_diff(&plain(&doc, &pieces.blobs), &want["doc"], "doc") {
            panic!("{dir}/{name}: {d}");
        }
        count += 1;
    }
    assert!(count >= least, "{count} files");
}

#[test]
fn openraster_files_read_the_way_today_reads_them() {
    held("ora", "ora", 10);
}

#[test]
fn photocraft_files_read_the_way_today_reads_them() {
    held("photocraft", "pcraft", 30);
}
