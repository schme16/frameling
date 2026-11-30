//! Compositing seen from outside: blend modes, clipping and masks on layers that carry pixel drawings (bitmaps), and a pixel-mixed
//! blend (Subtract) inside a fading folder, drawn the same on both back ends.

use fl_render::golden::{self, Cases, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, View};
use serde_json::{json, Value};

const AGREE: Tolerance = Tolerance { max_channel: 24, max_share: 0.002 };

fn scene(doc: &Value, blobs: &fl_format::load::Blobs) -> fl_render::Scene {
    build_scene_blobs(doc, blobs, 0.0, &RenderOptions::default(), &View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), 1.0))
}

fn variants(doc: &Value) -> Vec<(&'static str, Value)> {
    let mut out = Vec::new();
    for (name, f) in [
        ("subtract", Box::new(|l: &mut Value| l["blend"] = json!("subtract")) as Box<dyn Fn(&mut Value)>),
        ("multiply", Box::new(|l: &mut Value| l["blend"] = json!("multiply"))),
        ("add", Box::new(|l: &mut Value| l["blend"] = json!("add"))),
        ("clip", Box::new(|l: &mut Value| l["clipToBelow"] = json!(true))),
        ("mask", Box::new(|l: &mut Value| l["mask"] = json!("show"))),
    ] {
        let mut d = doc.clone();
        // The top layer is the pixel one in the pixel cases.
        let n = d["layers"].as_array().unwrap().len();
        f(&mut d["layers"][n - 1]);
        out.push((name, d));
    }
    out
}

#[test]
fn pixel_layers_take_blends_clips_and_masks_on_both_back_ends() {
    let cases = Cases::load().unwrap();
    let c = cases.case("pixel-layer-opacity").unwrap();
    let loaded = c.load_doc(&cases).unwrap();
    let plain = render_cpu(&scene(&loaded.doc, &loaded.blobs), CpuOptions::default()).unwrap();
    let mut gpu = GpuRenderer::new().unwrap();
    for (name, doc) in variants(&loaded.doc) {
        let sc = scene(&doc, &loaded.blobs);
        let cpu = render_cpu(&sc, CpuOptions::default()).unwrap();
        if matches!(name, "subtract" | "mask") {
            assert_ne!(cpu, plain, "{name} changed nothing");
        }
        if let Some(g) = gpu.as_mut() {
            let img = g.render(&sc).unwrap();
            let r = golden::compare(&cpu, &img, &AGREE).unwrap();
            assert!(r.passes(&AGREE), "{name}: GPU and CPU differ: {}", r.line());
        }
    }
}

#[test]
fn a_pixel_blend_inside_a_fading_folder_is_laid_on_with_the_folders_opacity() {
    // A flat red under a folder (at half opacity) that holds a Subtract layer of flat grey: the folder is one picture, the
    // subtract is mixed inside it against nothing (so it is the grey itself), then the picture goes on at half strength.
    let rect = |id: &str, c: &str| json!({ "id": id, "type": "path", "paths": [{ "closed": true, "points": [{"x":0,"y":0},{"x":16,"y":0},{"x":16,"y":16},{"x":0,"y":16}] }], "fill": c, "stroke": null, "opacity": 1 });
    let layer = |id: &str, d: &str, extra: Value| {
        let mut l = json!({ "id": id, "name": id, "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{ "id": format!("c{id}"), "start": 0, "length": 1, "drawingId": d }] });
        for (k, v) in extra.as_object().unwrap() {
            l[k] = v.clone();
        }
        l
    };
    let doc = json!({
        "format": "frameling", "version": 5, "id": "x", "name": "x", "width": 16, "height": 16, "fps": 12, "length": 1, "background": null, "clips": [], "markers": [], "swatches": [],
        "folders": { "f": { "id": "f", "name": "f", "visible": true, "opacity": 0.5 } },
        "layers": [layer("under", "a", json!({})), layer("sub", "b", json!({ "folder": "f", "blend": "subtract" }))],
        "drawings": { "a": { "id": "a", "kind": "vector", "shapes": [rect("r", "#ff0000")] }, "b": { "id": "b", "kind": "vector", "shapes": [rect("g", "#404040")] } }
    });
    let blobs = fl_format::load::Blobs::new();
    let sc = scene(&doc, &blobs);
    let cpu = render_cpu(&sc, CpuOptions::default()).unwrap();
    // Inside the folder the grey is alone, so it shows as #404040 at half strength over red: (255+64)/2 and 64/2.
    let p = &cpu.rgba[(8 * 16 + 8) * 4..][..4];
    assert!((p[0] as i32 - 160).abs() <= 1 && (p[1] as i32 - 32).abs() <= 1 && (p[2] as i32 - 32).abs() <= 1 && p[3] == 255, "{p:?}");
    if let Some(mut g) = GpuRenderer::new().unwrap() {
        let img = g.render(&sc).unwrap();
        assert!(golden::compare(&cpu, &img, &AGREE).unwrap().passes(&AGREE));
    }
}
