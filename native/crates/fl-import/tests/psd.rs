//! Photoshop files held to today's reader and builder (`native/goldens/import/psd`): the same layers, folders, notes and pixels.

mod common;

use common::*;
use fl_doc::draft::produce;
use fl_format::blobs::Blobs;
use fl_import::layered::build::layered_pieces;
use fl_import::layered::model::{LayeredFile, Node};
use fl_import::layered::psdfonts::{FontEnv, settle_text};
use fl_import::layered::read::read_layered;
use fl_text::shape::FontSpec;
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
            Node::Text(t) => {
                let mut o = json!({"type": "text", "name": t.name, "hidden": t.hidden, "opacity": t.opacity, "blend": t.blend, "clip": t.clip, "text": t.text, "font": t.font, "weight": t.weight, "italic": t.italic,
                    "size": t.size, "color": t.color, "align": t.align, "lineHeight": t.line_height, "letterSpacing": t.letter_spacing, "x": t.x, "y": t.y, "rotation": t.rotation, "scaleX": t.scale_x, "fontFile": t.font_file});
                if let Some(w) = t.wrap {
                    o["wrap"] = json!(w);
                }
                o
            }
            Node::Group(g) => json!({"type": "group", "name": g.name, "hidden": g.hidden, "opacity": g.opacity, "blend": g.blend, "children": g.children.iter().map(node).collect::<Vec<_>>()}),
        }
    }
    json!({"format": f.format, "width": f.width, "height": f.height, "nodes": f.nodes.iter().map(node).collect::<Vec<_>>(), "left": f.left, "info": f.info})
}

/// No font but the two Frameling ships, and every letter 10 wide: the same answer on any computer.
fn settled(bytes: &[u8], name: &str, here: &dyn Fn(&str) -> bool, per_letter: f64) -> Result<LayeredFile, fl_import::Problem> {
    let mut f = fl_import::layered::psd::read_psd(bytes)?;
    let _ = name;
    let measure = move |t: &str, _: &FontSpec| t.encode_utf16().count() as f64 * per_letter;
    settle_text(&mut f, &FontEnv { has: here, measure: &measure });
    Ok(f)
}

fn some_here(f: &str) -> bool {
    ["montserrat", "georgia", "courier new", "arial"].contains(&f.to_lowercase().as_str())
}

#[test]
fn every_file_makes_the_layers_and_the_drawing_today_makes() {
    let all = cases();
    let mut count = 0;
    for (name, want) in all["cases"].as_object().unwrap() {
        let bytes = std::fs::read(goldens("psd").join(format!("{name}.psd"))).unwrap();
        counter();
        let file = match settled(&bytes, &format!("{name}.psd"), &|_| false, 10.0) {
            Ok(f) => f,
            Err(e) => {
                assert_eq!(want["error"], json!(e.0), "{name}: the error");
                continue;
            }
        };
        if want.get("fileHere").is_some() {
            let here = settled(&bytes, &format!("{name}.psd"), &some_here, 7.0).unwrap();
            if let Some(d) = first_diff(&file_json(&here), &want["fileHere"], "fileHere") {
                panic!("{name}: {d}");
            }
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
    assert!(count > 25, "{count} files");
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

/// A type layer with a byte spoilt: still words, or the picture of them, and the same notes as today, never a crash.
#[test]
fn a_spoilt_type_layer_reads_the_way_today_reads_it() {
    let all = cases();
    let good = std::fs::read(goldens("psd").join("spoilt.psd")).unwrap();
    let want = all["spoilt"].as_array().unwrap();
    for (k, want) in want.iter().enumerate() {
        let mut b = good.clone();
        b[k * 3] ^= 0xff;
        let got = match settled(&b, "a.psd", &|_| false, 10.0) {
            Err(e) => json!({"error": e.0}),
            Ok(f) => {
                fn kinds(nodes: &[Node]) -> Value {
                    Value::Array(nodes.iter().map(|n| match n {
                        Node::Group(g) => json!([g.name, kinds(&g.children)]),
                        Node::Text(t) => json!(["text", t.name, t.text, t.font, t.size, t.x, t.y]),
                        Node::Layer(l) => json!(["layer", l.name]),
                    }).collect())
                }
                json!({"nodes": kinds(&f.nodes), "left": f.left, "info": f.info})
            }
        };
        if let Some(d) = first_diff(&got, want, "spoilt") {
            panic!("byte {} flipped: {d}", k * 3);
        }
    }
}
