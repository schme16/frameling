//! A big pixel layer kept on the card as a texture (`layers.rs`): sent whole the first time, then only the rectangles a stroke
//! changed, in either direction (the stroke and its Undo), and always drawn as the CPU draws it. Skips when this machine has no
//! adapter: `xvfb-run -a cargo test -p fl-render --test layers -- --nocapture` (`FL_GPU_ADAPTER=llvmpipe` for the software one).

use std::sync::Arc;

use fl_format::load::Blobs;
use fl_render::golden::{self, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, GpuRenderer, RenderOptions, Scene, View};
use serde_json::{json, Value};

const W: u32 = 1200;
const H: u32 = 900;
const AGREE: Tolerance = Tolerance { max_channel: 3, max_share: 0.0005 };

fn doc(key: &str) -> Value {
    json!({
        "format": "frameling", "version": 5, "id": "d", "name": "p", "width": W, "height": H, "fps": 12, "length": 1, "background": "#ffffff",
        "layers": [{"id": "l1", "name": "Pixels", "kind": "pixel", "visible": true, "locked": false, "opacity": 1, "pixelSize": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "p1"}]}],
        "drawings": {"p1": {"id": "p1", "kind": "pixel", "width": W, "height": H, "pixels": {"$blob": key}}},
        "clips": [], "markers": [], "swatches": []
    })
}

fn base() -> Vec<u8> {
    (0..W * H).flat_map(|i| [(i % 251) as u8, (i / W) as u8, 90, 255]).collect()
}

/// `bytes` with a rectangle painted.
fn painted(bytes: &[u8], r: [u32; 4], c: [u8; 4]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let i = ((y * W + x) * 4) as usize;
            out[i..i + 4].copy_from_slice(&c);
        }
    }
    out
}

fn scene(doc: &Value, blobs: &Blobs, view: &View) -> Scene {
    build_scene_blobs(doc, blobs, 0.0, &RenderOptions::default(), view)
}

fn same_as_cpu(gpu: &mut GpuRenderer, sc: &Scene, what: &str) {
    let cpu = render_cpu(sc, CpuOptions::default()).unwrap();
    let img = gpu.render(sc).unwrap();
    let r = golden::compare(&cpu, &img, &AGREE).unwrap();
    assert!(r.passes(&AGREE), "{what}: {}", r.line());
}

#[test]
fn a_big_layer_goes_whole_once_then_only_what_changed_both_ways() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    println!("GPU: {}", gpu.adapter);
    let mut blobs = Blobs::new();
    blobs.insert("a".into(), base());
    let a = blobs.get_shared("a").unwrap().clone();
    // A window a little smaller than the page, so a part is in view.
    let view = View::window(800, 600, (600.0, 450.0), 1.0, 1.0);
    let sc = scene(&doc("a"), &blobs, &view);
    gpu.render_wait(&sc).unwrap();
    let s = gpu.layers_sent();
    assert_eq!((s.whole, s.patched, s.kept), (1, 0, 0), "the first time it goes whole");
    assert_eq!(s.bytes, (W * H * 4) as usize);
    same_as_cpu(&mut gpu, &sc, "first");

    // The same scene again: nothing to send.
    gpu.render_wait(&sc).unwrap();
    assert_eq!((gpu.layers_sent().kept, gpu.layers_sent().bytes), (1, 0));

    // A stroke: two rectangles changed.
    let rects = vec![[300, 200, 556, 456], [600, 300, 700, 340]];
    let b_bytes = painted(&painted(&a, rects[0], [200, 30, 30, 255]), rects[1], [30, 200, 30, 255]);
    blobs.insert_derived("b".into(), Arc::new(b_bytes), "a", W, H, rects.clone());
    let sc = scene(&doc("b"), &blobs, &view);
    gpu.render_wait(&sc).unwrap();
    let s = gpu.layers_sent();
    assert_eq!((s.whole, s.patched), (0, 1), "only the changed rectangles go");
    assert_eq!(s.bytes, (256 * 256 + 100 * 40) * 4);
    same_as_cpu(&mut gpu, &sc, "after a stroke");

    // Undo: back to the first version, again only those rectangles.
    let sc = scene(&doc("a"), &blobs, &view);
    gpu.render_wait(&sc).unwrap();
    let s = gpu.layers_sent();
    assert_eq!((s.whole, s.patched), (0, 1));
    assert_eq!(s.bytes, (256 * 256 + 100 * 40) * 4);
    same_as_cpu(&mut gpu, &sc, "after undo");

    // A version the card has no link for is sent whole.
    blobs.insert("c".into(), painted(&a, [0, 0, 10, 10], [1, 2, 3, 255]));
    let sc = scene(&doc("c"), &blobs, &view);
    gpu.render_wait(&sc).unwrap();
    assert_eq!((gpu.layers_sent().whole, gpu.layers_sent().patched), (1, 0));
    same_as_cpu(&mut gpu, &sc, "unlinked");
}

#[test]
fn two_versions_of_one_layer_in_one_scene_each_get_their_own_texture() {
    let Some(mut gpu) = GpuRenderer::new().expect("open the GPU") else {
        println!("SKIPPED: no GPU adapter on this machine");
        return;
    };
    let mut blobs = Blobs::new();
    blobs.insert("a".into(), base());
    let a = blobs.get_shared("a").unwrap().clone();
    let r = [100, 100, 400, 400];
    blobs.insert_derived("b".into(), Arc::new(painted(&a, r, [255, 0, 0, 255])), "a", W, H, vec![r]);
    // Two layers drawing the two versions at once (an onion skin of the old one).
    let mut d = doc("a");
    let mut second = d["layers"][0].clone();
    second["id"] = json!("l2");
    second["opacity"] = json!(0.5);
    second["cels"] = json!([{"id": "c2", "start": 0, "length": 1, "drawingId": "p2"}]);
    d["layers"].as_array_mut().unwrap().push(second);
    d["drawings"]["p2"] = json!({"id": "p2", "kind": "pixel", "width": W, "height": H, "pixels": {"$blob": "b"}});
    let view = View::window(1200, 900, (600.0, 450.0), 1.0, 1.0);
    let sc = scene(&d, &blobs, &view);
    gpu.render_wait(&sc).unwrap();
    assert_eq!(gpu.layers_sent().whole, 2, "one texture each, the second not taken from the first");
    same_as_cpu(&mut gpu, &sc, "both versions");
    gpu.render_wait(&sc).unwrap();
    assert_eq!((gpu.layers_sent().kept, gpu.layers_sent().bytes), (2, 0));
}
