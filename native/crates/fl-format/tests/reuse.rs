//! A save that reuses what the last save kept writes a file today's Frameling opens as the same drawing. The files go to
//! `target/saved-by-rust-reuse` with what the Rust reader makes of them, for `test/native/saved-by-rust.test.ts` to open with the
//! TypeScript reader and compare.

use fl_format::load::{load_file, Blobs};
use fl_format::save::{files_to_save, zip_entries, SaveOptions};
use serde_json::{json, Value};
use std::path::PathBuf;

const WHEN: &str = "2026-12-02T00:00:00.000Z";

fn out_dir() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/saved-by-rust-reuse");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn base(layers: Value, drawings: Value, length: usize) -> Value {
    json!({"format": "frameling", "version": 3, "id": "reuse", "name": "Reuse", "width": 1280, "height": 720, "fps": 12, "length": length, "background": "#ffffff",
        "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []})
}

/// 900 frames of three brush lines each: a doc.json of several megabytes, which is squeezed in many pieces.
fn long_vector_doc() -> Value {
    let mut cels = Vec::new();
    let mut drawings = serde_json::Map::new();
    for i in 0..900 {
        let shapes: Vec<Value> = (0..3)
            .map(|s| {
                json!({"id": format!("s{i}_{s}"), "type": "stroke", "color": "#1d1b26", "opacity": 1,
                    "brush": {"size": 6, "thinning": 0.6, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true},
                    "points": (0..24).map(|k| json!({"x": k as f64 * 5.25 + i as f64 * 0.5, "y": ((k * (s + 1)) as f64 / 3.0).sin() * 14.0 + 100.0 + s as f64 * 40.0, "p": 0.5})).collect::<Vec<_>>()})
            })
            .collect();
        drawings.insert(format!("v{i}"), json!({"id": format!("v{i}"), "kind": "vector", "shapes": shapes}));
        cels.push(json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": format!("v{i}")}));
    }
    base(json!([{"id": "l1", "name": "Lines", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels}]), Value::Object(drawings), 900)
}

/// 60 frames of a 64 x 64 sprite, each with its own small painted block.
fn pixel_sprite() -> (Value, Blobs) {
    let mut cels = Vec::new();
    let mut drawings = serde_json::Map::new();
    let mut blobs = Blobs::new();
    for i in 0..60usize {
        let mut px = vec![0u8; 64 * 64 * 4];
        for y in 10..(20 + i % 20) {
            for x in 8..(30 + i % 25) {
                px[(y * 64 + x) * 4..][..4].copy_from_slice(&[(x * 4) as u8, (y * 3) as u8, i as u8 * 4, 255]);
            }
        }
        let id = format!("p{i}");
        drawings.insert(id.clone(), json!({"id": id, "kind": "pixel", "width": 64, "height": 64, "pixels": {"$blob": format!("drawing:{id}")}}));
        blobs.insert(format!("drawing:{id}"), px);
        cels.push(json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": id}));
    }
    (base(json!([{"id": "l1", "name": "Sprite", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": 1, "cels": cels}]), Value::Object(drawings), 60), blobs)
}

fn save(doc: &Value, blobs: &Blobs) -> (Vec<fl_format::save::SavedEntry>, Vec<u8>) {
    let files = files_to_save(doc, blobs, "reuse test", WHEN, &SaveOptions::default()).unwrap();
    let bytes = zip_entries(&files, WHEN).unwrap();
    (files, bytes)
}

fn keep(name: &str, bytes: &[u8]) {
    let d = out_dir();
    std::fs::write(d.join(format!("{name}.frameling")), bytes).unwrap();
    let plain = load_file(bytes).unwrap().to_plain();
    std::fs::write(d.join(format!("{name}.loaded.json")), serde_json::to_vec(&plain).unwrap()).unwrap();
}

fn same_entries(a: &[fl_format::save::SavedEntry], b: &[fl_format::save::SavedEntry]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.name == y.name && x.bytes == y.bytes && x.stored == y.stored)
}

#[test]
fn a_long_document_saved_again_after_one_point_moves() {
    let doc = long_vector_doc();
    let none = Blobs::new();
    let (first, first_zip) = save(&doc, &none);
    keep("long-vector-first", &first_zip);
    assert!(first.iter().find(|e| e.name == "doc.json").unwrap().bytes.len() > 2_000_000);
    let (again, again_zip) = save(&doc, &none);
    assert!(same_entries(&first, &again));
    assert_eq!(first_zip, again_zip, "the same document makes the same file, kept pieces or not");
    // One point of one stroke in the middle moves.
    let mut moved = doc.clone();
    moved["drawings"]["v450"]["shapes"][1]["points"][3]["x"] = json!(9999.5);
    let (_, moved_zip) = save(&moved, &none);
    keep("long-vector-moved", &moved_zip);
    let back = load_file(&moved_zip).unwrap();
    assert_eq!(back.doc["drawings"]["v450"]["shapes"][1]["points"][3]["x"], json!(9999.5));
    let was = load_file(&first_zip).unwrap();
    assert_eq!(was.doc["drawings"]["v450"]["shapes"][1]["points"][3]["x"], doc["drawings"]["v450"]["shapes"][1]["points"][3]["x"]);
    // Every other drawing is as it was.
    let (a, b) = (was.doc["drawings"].as_object().unwrap(), back.doc["drawings"].as_object().unwrap());
    assert_eq!(a.len(), b.len());
    assert!(a.iter().all(|(k, v)| k == "v450" || b[k] == *v));
}

#[test]
fn a_sprite_saved_again_after_one_pixel_changes() {
    let (doc, blobs) = pixel_sprite();
    let (first, first_zip) = save(&doc, &blobs);
    keep("sprite-first", &first_zip);
    let (again, again_zip) = save(&doc, &blobs);
    assert!(same_entries(&first, &again));
    assert_eq!(first_zip, again_zip);
    let mut changed = blobs.clone();
    let mut px = blobs.get("drawing:p17").unwrap().clone();
    px[(12 * 64 + 10) * 4..][..4].copy_from_slice(&[1, 2, 3, 255]);
    changed.insert("drawing:p17".to_string(), px);
    let (second, second_zip) = save(&doc, &changed);
    keep("sprite-changed", &second_zip);
    let differ: Vec<&str> = second.iter().zip(&first).filter(|(a, b)| a.bytes != b.bytes).map(|(a, _)| a.name.as_str()).collect();
    assert_eq!(differ, ["pixels/p17.png"]);
    let back = load_file(&second_zip).unwrap();
    // (The file holds each picture cut to its painted part, so the pixel is found by its colour.)
    assert_eq!(back.blobs["drawing:p17"].chunks(4).filter(|c| *c == [1, 2, 3, 255]).count(), 1);
    let before = load_file(&first_zip).unwrap();
    assert_eq!(back.blobs["drawing:p16"], before.blobs["drawing:p16"]);
    // Undo: the first block comes back and gives the first file's picture again.
    let (undone, _) = save(&doc, &blobs);
    assert!(same_entries(&first, &undone));
}
