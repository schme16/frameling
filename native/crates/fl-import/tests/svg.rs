//! SVG files held to today's reader (`native/goldens/import/svg`): the same shapes, layers, notes and errors, and the same drawing made from them.

mod common;

use common::*;
use fl_import::pieces::{Stage, VectorLayerIn, doc_from_pieces, vector_pieces};
use fl_import::svg::convert::{SvgImport, import_svg, svg_text_of};
use serde_json::{Value, json};

fn cases() -> Value {
    let text = std::fs::read_to_string(goldens("svg").join("cases.json")).expect("run the generator: NATIVE_GOLDENS=1 npx vitest run test/native/imports.gen.test.ts");
    serde_json::from_str(&text).unwrap()
}

fn svg_json(s: &SvgImport) -> Value {
    json!({
        "width": s.width, "height": s.height,
        "layers": s.layers.iter().map(|l| json!({"name": l.name, "visible": l.visible, "shapes": l.shapes})).collect::<Vec<_>>(),
        "left": s.left, "info": s.info,
        "counts": {"shapes": s.counts.shapes, "groups": s.counts.groups, "text": s.counts.text, "gradients": s.counts.gradients},
    })
}

fn layers_in(s: &SvgImport) -> Vec<VectorLayerIn> {
    s.layers.iter().map(|l| VectorLayerIn { name: l.name.clone(), visible: l.visible, opacity: None, locked: false, shapes: l.shapes.clone() }).collect()
}

#[test]
fn every_svg_makes_the_shapes_and_the_drawing_today_makes() {
    let all = cases();
    let mut count = 0;
    for (name, want) in all["cases"].as_object().unwrap() {
        let text = std::fs::read_to_string(goldens("svg").join(format!("{name}.svg"))).unwrap();
        counter();
        let svg = match import_svg(&text, "Drawing") {
            Ok(s) => s,
            Err(e) => {
                assert_eq!(want["error"], json!(e.0), "{name}: the error");
                continue;
            }
        };
        if let Some(d) = first_diff(&svg_json(&svg), &want["svg"], "svg") {
            panic!("{name}: {d}");
        }
        let size = Stage { width: svg.width, height: svg.height };
        counter();
        let pieces = vector_pieces(&layers_in(&svg), size, None, 24.0);
        let doc = doc_from_pieces(&pieces, "svg", None, None);
        if let Some(d) = first_diff(&plain(&doc, &pieces.blobs), &want["doc"], "doc") {
            panic!("{name}: {d}");
        }
        counter();
        let into = vector_pieces(&layers_in(&svg), size, Some(Stage { width: 120.0, height: 80.0 }), 12.0);
        let v = json!({"width": into.width, "height": into.height, "layers": into.layers, "drawings": into.drawings, "folders": into.folders, "scale": into.scale});
        let w = &want["into"];
        for key in ["width", "height", "layers", "drawings"] {
            if let Some(d) = first_diff(&v[key], &w[key], &format!("into.{key}")) {
                panic!("{name}: {d}");
            }
        }
        counter();
        let small = vector_pieces(&layers_in(&svg), size, Some(Stage { width: 20.0, height: 10.0 }), 12.0);
        for (key, got) in [("layers", Value::Array(small.layers.clone())), ("drawings", Value::Object(small.drawings.clone()))] {
            if let Some(d) = first_diff(&got, &want["small"][key], &format!("small.{key}")) {
                panic!("{name}: {d}");
            }
        }
        count += 1;
    }
    assert!(count > 25, "{count} files");
}

#[test]
fn what_cannot_be_read_says_why_in_the_same_words() {
    let all = cases();
    for (name, want) in all["bad"].as_object().unwrap() {
        let text = match name.as_str() {
            "html" => "<html><body>hi</body></html>",
            "long" => "<aVeryLongElementNameIndeedItIsLongerThanThirty/>",
            "empty" => "",
            "spaces" => "   ",
            "unclosed" => "<svg><g><rect></svg>",
            "mismatch" => "<svg><g></rect></svg>",
            "openend" => "<svg width=\"3\"",
            "noquote" => "<svg width=3></svg>",
            "comment" => "<svg><!-- never",
            "cdata" => "<svg><![CDATA[ never",
            "pi" => "<svg><? never",
            "doctype" => "<!DOCTYPE svg",
            "lone" => "<svg><",
            "close" => "<svg></svg",
            "text" => "hello",
            other => panic!("a case with no text: {other}"),
        };
        let got = import_svg(text, "Drawing").err().map(|e| json!(e.0)).unwrap_or(Value::Null);
        assert_eq!(&got, want, "{name}");
    }
}

#[test]
fn packed_and_wide_files_read_as_text() {
    let all = cases();
    let t = &all["texts"];
    let packed = std::fs::read(goldens("svg").join("packed.svgz")).unwrap();
    assert_eq!(json!(svg_text_of(&packed).unwrap()), t["packed"]);
    let wide = std::fs::read(goldens("svg").join("wide.svg")).unwrap();
    assert_eq!(json!(svg_text_of(&wide).unwrap()), t["wide"]);
    assert_eq!(json!(svg_text_of(&[0x1f, 0x8b, 1, 2, 3]).err().unwrap().0), t["damaged"]);
}
