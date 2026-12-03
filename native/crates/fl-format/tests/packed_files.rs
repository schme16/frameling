//! Every file the goldens hold (documents from every version, damaged ones, templates, variations) opens the same whether its drawings
//! are kept packed or not, and saves to the same bytes.

use fl_format::load::load_file;
use fl_format::packed;
use fl_format::save::{files_to_save, SaveOptions};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// Both tests touch the shared opened-drawing cache, so they take turns.
static CACHE: Mutex<()> = Mutex::new(());

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, out);
        } else if p.extension().is_some_and(|x| x == "frameling") {
            out.push(p);
        }
    }
}

#[test]
fn every_golden_file_reads_and_saves_the_same_packed() {
    let _turn = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = Vec::new();
    files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../goldens"), &mut all);
    assert!(all.len() > 100, "found the golden files ({})", all.len());
    let (mut opened, mut with_packing) = (0, 0);
    for f in all {
        let Ok(bytes) = std::fs::read(&f) else { continue };
        let Ok(plain) = load_file(&bytes) else { continue };
        opened += 1;
        // The drawings read one at a time (where the file allows it) are the same document.
        let streamed = fl_format::load::load_file_streaming(&bytes).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        assert_eq!(packed::expanded_owned(&streamed.doc), plain.doc, "{}: the same document read one drawing at a time", f.display());
        assert_eq!(streamed.warnings, plain.warnings, "{}: the same warnings", f.display());
        let mut squeezed = plain.doc.clone();
        let n = packed::pack_all(&mut squeezed, 0);
        if n > 0 {
            with_packing += 1;
        }
        assert_eq!(packed::expanded_owned(&squeezed), plain.doc, "{}: the same document once opened again", f.display());
        let opts = SaveOptions { preview: None, history: None };
        let a = files_to_save(&plain.doc, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts);
        let b = files_to_save(&squeezed, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts);
        match (a, b) {
            (Ok(a), Ok(b)) => {
                assert_eq!(a.len(), b.len(), "{}: the same entries", f.display());
                for (x, y) in a.iter().zip(&b) {
                    assert_eq!(x.name, y.name);
                    assert_eq!(x.bytes, y.bytes, "{}: {} is the same bytes", f.display(), x.name);
                }
            }
            (Err(_), Err(_)) => {}
            _ => panic!("{}: saves one way and not the other", f.display()),
        }
    }
    assert!(opened > 100 && with_packing > 50, "{opened} opened, {with_packing} had vector drawings to pack");
}

/// A document of more than a stretch of vector drawings (the size the save writes in parallel, from texts made as each drawing is
/// done) saves to the same bytes packed or not, and `resolve_once` hands back the drawing without keeping it.
#[test]
fn a_big_document_saves_the_same_packed_and_resolve_once_keeps_nothing() {
    let _turn = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    use serde_json::json;
    let mut drawings = serde_json::Map::new();
    let mut cels = Vec::new();
    for i in 0..150 {
        let id = format!("v{i}");
        let shapes: Vec<_> = (0..12).map(|j| json!({"id": format!("s{i}_{j}"), "type": "stroke", "color": "#336699", "opacity": 1, "brush": {"size": 6, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "points": (0..30).map(|k| json!({"x": k as f64 * 3.5 + i as f64, "y": (k as f64 / 3.0).sin() * 20.0 + j as f64 * 9.0, "p": 0.5})).collect::<Vec<_>>()})).collect();
        drawings.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": shapes}));
        cels.push(json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": id}));
    }
    let raw = json!({"format": "frameling", "version": 1, "id": "doc", "name": "big", "width": 400, "height": 300, "fps": 12, "length": 150, "animated": true, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Layer 1", "visible": true, "locked": false, "opacity": 1, "cels": cels, "kind": "vector"}], "drawings": drawings, "clips": [], "markers": [], "swatches": []});
    let zipped = {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("manifest.json", o).unwrap();
        w.write_all(json!({"format": "frameling", "version": 1}).to_string().as_bytes()).unwrap();
        w.start_file("doc.json", o).unwrap();
        w.write_all(raw.to_string().as_bytes()).unwrap();
        w.finish().unwrap().into_inner()
    };
    let plain = load_file(&zipped).expect("the document opens");
    let mut squeezed = plain.doc.clone();
    assert_eq!(packed::pack_all(&mut squeezed, 0), 150);
    let opts = SaveOptions { preview: None, history: None };
    let a = files_to_save(&plain.doc, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts).expect("saves");
    let b = files_to_save(&squeezed, &plain.blobs, "t", "2026-01-01T00:00:00.000Z", &opts).expect("saves packed");
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.name, y.name);
        assert_eq!(x.bytes, y.bytes, "{} is the same bytes", x.name);
    }
    // The saved text reads back as the document's drawings.
    let text = &a.iter().find(|e| e.name == "doc.json").expect("doc.json").bytes;
    let back: serde_json::Value = serde_json::from_slice(text).expect("doc.json is JSON");
    assert_eq!(back["drawings"].as_object().unwrap().len(), 150);
    // resolve_once opens a drawing for the caller and leaves the cache alone.
    packed::clear_cache();
    let stub = &squeezed["drawings"]["v3"];
    assert!(packed::is_stub(stub));
    let one = packed::resolve_once(stub);
    assert_eq!(one["id"], "v3");
    assert_eq!(packed::cache_stats().0, 0, "nothing kept");
}

/// A document read as its text streams past (each drawing repaired and packed in turn) is the document the plain read gives, with
/// the drawings packed; the ones the plain read repairs (lineage, unknown shapes, a repeated id) come out the same.
#[test]
fn reading_drawings_one_at_a_time_gives_the_same_document() {
    let _turn = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    use serde_json::json;
    let build = |extra: serde_json::Value, repeat: bool| {
        let mut drawings = serde_json::Map::new();
        let mut cels = Vec::new();
        for i in 0..150 {
            let id = format!("v{i}");
            let mut shapes: Vec<_> = (0..12).map(|j| json!({"id": format!("s{i}_{j}"), "type": "stroke", "color": "#336699", "opacity": 1, "brush": {"size": 6, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5}, "points": [{"x": 1, "y": 2, "p": 0.5}, {"x": 30.5, "y": 20.25, "p": 0.7}]})).collect();
            if i % 7 == 0 {
                shapes.push(json!({"id": "odd", "type": "banana"}));
            }
            drawings.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": shapes}));
            cels.push(json!({"id": format!("c{i}"), "start": i, "length": 1, "drawingId": id}));
        }
        drawings.insert("cam".into(), json!({"id": "cam", "kind": "camera", "view": {"zoom": 2}}));
        drawings.insert("junk".into(), json!(5));
        let mut raw = json!({"format": "frameling", "version": 3, "lineage": true, "id": "doc", "name": "big", "width": 400, "height": 300, "fps": 12, "length": 150, "animated": true, "background": "#ffffff",
            "layers": [{"id": "l1", "name": "Layer 1", "visible": true, "locked": false, "opacity": 1, "cels": cels, "kind": "vector"}], "drawings": drawings, "clips": [], "markers": [], "swatches": []});
        for (k, v) in extra.as_object().unwrap() {
            raw[k] = v.clone();
        }
        let mut text = raw.to_string();
        if repeat {
            // The same drawing id twice: the last one wins.
            text = text.replacen("\"v1\":{", "\"v1\":{\"id\":\"old\",\"kind\":\"vector\",\"shapes\":[]},\"v1\":{", 1);
        }
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default();
        w.start_file("manifest.json", o).unwrap();
        w.write_all(json!({"format": "frameling", "version": 3}).to_string().as_bytes()).unwrap();
        w.start_file("doc.json", o).unwrap();
        w.write_all(text.as_bytes()).unwrap();
        w.finish().unwrap().into_inner()
    };
    for (name, bytes, stubs_expected) in [
        ("plain", build(json!({}), false), true),
        ("a repeated id", build(json!({}), true), false),
        ("with a variation", build(json!({"artboards": [{"id": "a", "name": "A", "width": 400, "height": 300}, {"id": "b", "name": "B", "width": 400, "height": 300, "variationOf": "a"}]}), false), false),
        ("no lineage", build(json!({"lineage": false}), false), false),
    ] {
        let plain = load_file(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let streamed = fl_format::load::load_file_streaming(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let stubs = streamed.doc["drawings"].as_object().unwrap().values().filter(|d| packed::is_stub(d)).count();
        assert_eq!(stubs > 100, stubs_expected, "{name}: {stubs} drawings packed as they were read");
        assert_eq!(packed::expanded_owned(&streamed.doc), plain.doc, "{name}: the same document");
        assert_eq!(streamed.warnings, plain.warnings, "{name}: the same warnings");
        assert_eq!(streamed.manifest, plain.manifest);
        assert_eq!(streamed.blobs.len(), plain.blobs.len());
        assert_eq!(streamed.doc["drawings"].as_object().unwrap().keys().collect::<Vec<_>>(), plain.doc["drawings"].as_object().unwrap().keys().collect::<Vec<_>>(), "{name}: the same order");
    }
}

/// Big drawings read as the text streams past: the last big one is left open (it packs once the text is let go), an earlier big one
/// is packed, and the document is the one the plain read gives, with a drawing over a megabyte of text squeezed in several pieces.
#[test]
fn a_huge_drawing_is_left_open_until_the_text_is_gone_and_reads_the_same() {
    let _turn = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    use serde_json::json;
    let stroke = |d: usize, j: usize| json!({"id": format!("s{d}_{j}"), "type": "stroke", "color": "#336699", "opacity": 1, "brush": {"size": 6, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.5}, "points": (0..24).map(|k| json!({"x": k as f64 * 3.5 + j as f64, "y": 10.25 + (k % 5) as f64, "p": 0.5})).collect::<Vec<_>>()});
    let mut drawings = serde_json::Map::new();
    let mut cels = Vec::new();
    for (i, n) in [("a", 1500usize), ("small", 3), ("b", 2200), ("c", 1200)] {
        drawings.insert(i.into(), json!({"id": i, "kind": "vector", "shapes": (0..n).map(|j| stroke(i.len() + n, j)).collect::<Vec<_>>()}));
        cels.push(json!({"id": format!("c{i}"), "start": cels.len(), "length": 1, "drawingId": i}));
    }
    let raw = json!({"format": "frameling", "version": 3, "lineage": true, "id": "doc", "name": "big", "width": 400, "height": 300, "fps": 12, "length": 4, "animated": true, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Layer 1", "visible": true, "locked": false, "opacity": 1, "cels": cels, "kind": "vector"}], "drawings": drawings, "clips": [], "markers": [], "swatches": []});
    let text = raw.to_string();
    assert!(text.len() > 3 << 20, "a text of several pieces");
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    w.start_file("manifest.json", o).unwrap();
    w.write_all(json!({"format": "frameling", "version": 3}).to_string().as_bytes()).unwrap();
    w.start_file("doc.json", o).unwrap();
    w.write_all(text.as_bytes()).unwrap();
    let bytes = w.finish().unwrap().into_inner();
    let plain = load_file(&bytes).unwrap();
    let streamed = fl_format::load::load_file_streaming(&bytes).unwrap();
    let ds = streamed.doc["drawings"].as_object().unwrap();
    assert!(packed::is_stub(&ds["a"]) && packed::is_stub(&ds["b"]), "the earlier big ones are packed");
    assert!(!packed::is_stub(&ds["c"]), "the last big one is left open for after the text");
    assert_eq!(packed::expanded_owned(&streamed.doc), plain.doc, "the same document");
    let packed_open = fl_format::load::load_file_packed(&bytes).unwrap();
    assert!(packed::is_stub(&packed_open.doc["drawings"]["c"]), "and the app's open packs it too");
    assert_eq!(packed::expanded_owned(&packed_open.doc), plain.doc);
}
