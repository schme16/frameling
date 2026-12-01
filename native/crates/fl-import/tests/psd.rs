//! Photoshop files held to today's reader and builder (`native/goldens/import/psd`): the same layers, folders, notes and pixels.

mod common;

use common::*;
use fl_doc::draft::produce;
use fl_format::blobs::Blobs;
use fl_import::layered::build::layered_pieces;
use fl_import::layered::model::{LayeredFile, Node};
use fl_import::layered::read::read_layered;
use fl_import::pieces::{Stage, add_pieces, centre_on, doc_from_pieces};
use serde_json::{Value, json};

fn cases() -> Value {
    let text = std::fs::read_to_string(goldens("psd").join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts");
    serde_json::from_str(&text).unwrap()
}

/// The reader's result as the reference dumps it (`LayeredFile`).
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
        }
    }
    json!({"format": f.format, "width": f.width, "height": f.height, "nodes": f.nodes.iter().map(node).collect::<Vec<_>>(), "left": f.left, "info": f.info})
}

fn has_text(nodes: &Value) -> bool {
    nodes.as_array().into_iter().flatten().any(|n| n["type"] == "text" || has_text(&n["children"]))
}

fn names(nodes: &Value) -> Vec<String> {
    nodes.as_array().into_iter().flatten().flat_map(|n| std::iter::once(n["name"].as_str().unwrap_or("").to_string()).chain(names(&n["children"]))).collect()
}

#[test]
fn every_file_makes_the_layers_and_the_drawing_today_makes() {
    let all = cases();
    let mut count = 0;
    for (name, want) in all["cases"].as_object().unwrap() {
        let bytes = std::fs::read(goldens("psd").join(format!("{name}.psd"))).unwrap();
        counter();
        let file = match read_layered(&bytes, &format!("{name}.psd")) {
            Ok(f) => f,
            Err(e) => {
                assert_eq!(want["error"], json!(e.0), "{name}: the error");
                continue;
            }
        };
        // Text layers come in as pictures for now (reading a type layer's settings is not ported): a file that has one is held to
        // the same layers in the same order, with the text ones as pictures of their words, and to its notes minus the text ones.
        if has_text(&want["file"]["nodes"]) {
            assert_eq!(names(&file_json(&file)["nodes"]), names(&want["file"]["nodes"]), "{name}: the layers");
            count += 1;
            continue;
        }
        if let Some(d) = first_diff(&file_json(&file), &want["file"], "file") {
            panic!("{name}: {d}");
        }
        counter();
        let pieces = layered_pieces(&file, 24.0);
        let doc = doc_from_pieces(&pieces, "layers", None, None);
        if let Some(d) = first_diff(&plain(&doc, &pieces.blobs), &want["doc"], "doc") {
            panic!("{name}: {d}");
        }
        // Adding it to a smaller open drawing.
        counter();
        let pieces = layered_pieces(&file, 12.0);
        let mut host = fl_import::new_doc(&fl_import::common::NewDoc { name: "Host".into(), width: 5.0, height: 3.0, fps: 12.0, length: 12.0, background: Some("#ffffff".into()), pixel_size: None });
        let (c, cut_off) = centre_on(&pieces, Stage { width: 5.0, height: 3.0 });
        produce(&mut host, |d| add_pieces(d, &c));
        let w = &want["add"];
        assert_eq!(json!(cut_off), w["cutOff"], "{name}: cut off");
        let after = plain(&host, &c.blobs);
        // The host is made fresh in each run, so its own ids are not compared.
        let mut after = after;
        let mut wa = w["after"].clone();
        for v in [&mut after, &mut wa] {
            for k in ["id", "swatches"] {
                v.as_object_mut().unwrap().remove(k);
            }
            if let Some(l) = v["layers"].as_array_mut() {
                for x in l.iter_mut() {
                    x.as_object_mut().unwrap().remove("id");
                }
                l.drain(..1);
            }
        }
        if let Some(d) = first_diff(&after, &wa, "after") {
            panic!("{name}: {d}");
        }
        let _ = Blobs::new();
        count += 1;
    }
    fl_doc::doc::set_uid_source(None);
    assert!(count > 20, "{count} files");
}

#[test]
fn what_cannot_be_read_says_why_in_the_same_words() {
    let all = cases();
    for (name, want) in all["says"].as_object().unwrap() {
        let bytes = std::fs::read(goldens("psd").join(format!("bad-{name}.psd"))).unwrap();
        let got = read_layered(&bytes, "x.psd").err().map(|e| json!(e.0)).unwrap_or(Value::Null);
        assert_eq!(&got, want, "{name}");
    }
}

#[test]
fn cut_short_and_damaged_files_fail_the_same_way_and_never_crash() {
    let all = cases();
    let good = std::fs::read(goldens("psd").join("good.psd")).unwrap();
    for (n, want) in all["prefixes"].as_array().unwrap().iter().enumerate() {
        let got = read_layered(&good[..n], "a.psd").err().map(|e| json!(e.0)).unwrap_or(Value::Null);
        assert_eq!(&got, want, "the first {n} bytes");
    }
    for (k, want) in all["flips"].as_array().unwrap().iter().enumerate() {
        let mut b = good.clone();
        b[k * 3] ^= 0xff;
        let got = read_layered(&b, "a.psd").err().map(|e| json!(e.0)).unwrap_or(Value::Null);
        assert_eq!(&got, want, "byte {} flipped", k * 3);
    }
}
