//! The builder's caches (`cache.rs`) must never change a picture: a scene built from them is the scene built without.
use fl_render::cache;
use fl_render::golden::Cases;
use fl_render::{build_scene_blobs, RenderOptions, View};

/// The scene as text, with a bitmap or a picture as its size, its bytes' sum and where it goes (a blob has an id of its own each time).
/// The caches are one for the process, so these tests take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn ops(scene: &fl_render::Scene) -> String {
    let mut out = String::new();
    for op in &scene.ops {
        match op {
            fl_render::Op::Image { image, transform, .. } => out += &format!("Image {}x{} {} {:?}\n", image.width, image.height, image.rgba.iter().map(|b| *b as u64).sum::<u64>(), transform),
            fl_render::Op::Fill { path, rule, paint: fl_render::Paint::Picture(p) } => out += &format!("Fill {path:?} {rule:?} Picture {} {} {}x{} {}\n", p.x, p.y, p.width, p.height, p.rgba.iter().map(|b| *b as u64).sum::<u64>()),
            other => out += &format!("{other:?}\n"),
        }
    }
    format!("{out}{:?}", scene.unsupported)
}

#[test]
fn a_scene_from_the_caches_is_the_scene_without_them() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let cases = Cases::load().unwrap();
    let mut checked = 0;
    for c in &cases.cases {
        let loaded = c.load_doc(&cases).unwrap();
        let doc = &loaded.doc;
        let (w, h) = (doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap());
        let opts = RenderOptions { background: c.options.background.unwrap_or(true), include_hidden: c.options.include_hidden.unwrap_or(false), camera: c.options.camera.unwrap_or(true), ..Default::default() };
        for view in [View::export(w, h, c.scale), View::window(200, 150, (w / 2.0, h / 2.0), 1.7, 1.0)] {
            // Other tests share the process-wide caches, so what is "without" is the same build with the caches emptied first.
            cache::clear();
            let cold = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &view);
            let warm = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &view);
            assert_eq!(ops(&cold), ops(&warm), "{}: the second build differs", c.name);
            // The same shapes under a different view reuse the outlines, and must still come out as a fresh build would.
            let moved = View { transform: [view.transform[0], 0.0, 0.0, view.transform[3], view.transform[4] + 13.5, view.transform[5] - 7.25], ..view };
            let from_outlines = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &moved);
            cache::clear();
            let fresh = build_scene_blobs(doc, &loaded.blobs, c.frame as f64, &opts, &moved);
            assert_eq!(ops(&from_outlines), ops(&fresh), "{}: a moved view from known outlines differs", c.name);
            checked += 1;
        }
    }
    assert!(checked > 100);
}

#[test]
fn a_changed_stroke_is_drawn_changed_and_a_changed_colour_keeps_the_path() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let cases = Cases::load().unwrap();
    let c = cases.case("stroke-pressure").unwrap();
    let mut doc = c.load_doc(&cases).unwrap().doc;
    let view = View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), 1.0);
    let opts = RenderOptions::default();
    cache::clear();
    let a = build_scene_blobs(&doc, &fl_format::load::Blobs::new(), 0.0, &opts, &view);
    // A path in a view is kept once the view has held for a frame (a moving view would only fill the caches), so draw it again.
    build_scene_blobs(&doc, &fl_format::load::Blobs::new(), 0.0, &opts, &view);
    let before = cache::stats();
    doc["drawings"]["v3i"]["shapes"][0]["color"] = serde_json::json!("#123456");
    let b = build_scene_blobs(&doc, &fl_format::load::Blobs::new(), 0.0, &opts, &view);
    assert_eq!(cache::stats().paths, before.paths, "a new colour is not a new path");
    assert_ne!(ops(&a), ops(&b));
    doc["drawings"]["v3i"]["shapes"][0]["points"][0]["x"] = serde_json::json!(40.5);
    let c2 = build_scene_blobs(&doc, &fl_format::load::Blobs::new(), 0.0, &opts, &view);
    assert_eq!(cache::stats().paths, before.paths + 1, "a moved point is a new path");
    assert_ne!(ops(&b), ops(&c2));
}
