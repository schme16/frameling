//! Bent drawings (the skinned sleeve of the kitchen sink): at rest the mesh draws the same picture as the art does without it,
//! and with the bones posed the arm is somewhere else, with no gap between the triangles.

use fl_render::golden::{self, Cases, Tolerance};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions, RenderOptions, View};
use serde_json::Value;

fn draw(doc: &Value, blobs: &fl_format::load::Blobs, frame: f64) -> golden::Image {
    let view = View::export(doc["width"].as_f64().unwrap(), doc["height"].as_f64().unwrap(), 1.0);
    let scene = build_scene_blobs(doc, blobs, frame, &RenderOptions::default(), &view);
    assert!(scene.unsupported.is_empty(), "{:?}", scene.unsupported);
    render_cpu(&scene, CpuOptions::default()).unwrap()
}

fn sleeve(doc: &mut Value) -> &mut Value {
    doc["layers"].as_array_mut().unwrap().iter_mut().find(|l| l["name"] == "Sleeve (bends)").unwrap()
}

#[test]
fn a_mesh_at_rest_draws_what_the_art_draws() {
    let cases = Cases::load().unwrap();
    let loaded = cases.case("kitchen-sink-f0").unwrap().load_doc(&cases).unwrap();
    let with_mesh = draw(&loaded.doc, &loaded.blobs, 0.0);
    let mut plain = loaded.doc.clone();
    sleeve(&mut plain).as_object_mut().unwrap().remove("bind");
    let without = draw(&plain, &loaded.blobs, 0.0);
    let r = golden::compare(&without, &with_mesh, &Tolerance { max_channel: 48, max_share: 0.0005 }).unwrap();
    assert!(r.mean_diff < 0.05, "a mesh at rest changed the picture: mean {:.3}, max {}", r.mean_diff, r.max_diff);
}

#[test]
fn a_posed_mesh_moves_the_arm_and_leaves_no_gap() {
    let cases = Cases::load().unwrap();
    let loaded = cases.case("kitchen-sink-f0").unwrap().load_doc(&cases).unwrap();
    let rest = draw(&loaded.doc, &loaded.blobs, 0.0);
    let bent = draw(&loaded.doc, &loaded.blobs, 18.0);
    let r = golden::compare(&rest, &bent, &Tolerance { max_channel: 0, max_share: 1.0 }).unwrap();
    assert!(r.share_differing > 0.01, "the arm did not move ({:.4} of the picture differs)", r.share_differing);
    // The sleeve is solid purple (#9575f0 or so) with an ink outline: no background colour shows between its triangles.
    let bg = &bent.rgba[(10 * bent.width as usize + 300) * 4..][..4];
    let mut holes = 0;
    for y in 0..bent.height as usize {
        for x in 0..bent.width as usize {
            let p = &bent.rgba[(y * bent.width as usize + x) * 4..][..4];
            // A pixel the colour of the page with purple on both sides of it, across and down.
            let near = |dx: isize, dy: isize| {
                let (nx, ny) = (x as isize + dx, y as isize + dy);
                if nx < 0 || ny < 0 || nx >= bent.width as isize || ny >= bent.height as isize {
                    return false;
                }
                let q = &bent.rgba[(ny as usize * bent.width as usize + nx as usize) * 4..][..4];
                q[2] > q[0] && q[0] > 100 && q[2] > 200 && q[1] < 150
            };
            if p == bg && near(-1, 0) && near(1, 0) && near(0, -1) && near(0, 1) {
                holes += 1;
            }
        }
    }
    assert_eq!(holes, 0, "pixels of the page show through the sleeve");
}

/// A heavy sleeve: the drawing gets enough plain strokes to be drawn from a picture at rest.
fn heavy(doc: &mut Value, count: usize) {
    let id = sleeve(doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let shapes = doc["drawings"][&id]["shapes"].as_array_mut().unwrap();
    for i in 0..count {
        let (x, y) = (112.0 + (i % 40) as f64 * 2.5, 68.0 + (i / 40) as f64 * 3.0);
        shapes.push(serde_json::json!({"id": format!("hs{i}"), "type": "stroke", "points": [x, y, 0.5, x + 3.0, y + 1.0, 0.5, x + 6.0, y, 0.5], "brush": {"size": 2, "thinning": 0.5, "smoothing": 0.5, "streamline": 0.4, "taperStart": 0, "taperEnd": 0, "capStart": true, "capEnd": true}, "realPressure": true, "color": "#6a4fd0", "opacity": 1}));
    }
}

static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_bent_layer_drawn_from_its_own_drawing_looks_like_the_copy_in_a_group() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let cases = Cases::load().unwrap();
    let loaded = cases.case("kitchen-sink-f0").unwrap().load_doc(&cases).unwrap();
    let mut heavy_doc = loaded.doc.clone();
    heavy(&mut heavy_doc, 90);
    for doc in [&loaded.doc, &heavy_doc] {
        for frame in [0.0, 12.0, 18.0] {
            fl_render::mesh::set_direct(false);
            let copied = draw(doc, &loaded.blobs, frame);
            fl_render::mesh::set_direct(true);
            let direct = draw(doc, &loaded.blobs, frame);
            assert!(copied.rgba == direct.rgba, "frame {frame}: drawing the bent layer from its own drawing changed the picture");
        }
    }
}

#[test]
fn a_stamp_lets_a_heavy_drawings_picture_be_reused_and_a_new_stamp_checks_the_drawing() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let cases = Cases::load().unwrap();
    let loaded = cases.case("kitchen-sink-f0").unwrap().load_doc(&cases).unwrap();
    let mut doc = loaded.doc.clone();
    // A drawing no other test has made a picture of.
    heavy(&mut doc, 91);
    let made = || fl_render::mesh::MADE.load(std::sync::atomic::Ordering::Relaxed);
    let start = made();
    let g = fl_render::mesh::doc_stamp(41);
    let first = draw(&doc, &loaded.blobs, 12.0);
    let again = draw(&doc, &loaded.blobs, 18.0);
    assert_eq!(made() - start, 1, "one picture serves every frame of the same document");
    assert!(first.rgba != again.rgba);
    drop(g);
    // An edit to the drawing under a new stamp is seen (the picture is made again), and the same drawing under a new stamp is not made again.
    let id = sleeve(&mut doc)["cels"][0]["drawingId"].as_str().unwrap().to_string();
    let same = draw(&doc, &loaded.blobs, 12.0);
    assert!(same.rgba == first.rgba);
    assert_eq!(made() - start, 1, "no stamp: the drawing is compared with the one the picture was made from, and it is the same");
    doc["drawings"][&id]["shapes"][0]["opacity"] = serde_json::json!(0.2);
    let _g = fl_render::mesh::doc_stamp(42);
    let edited = draw(&doc, &loaded.blobs, 12.0);
    assert_eq!(made() - start, 2, "an edited drawing gets a picture of its own");
    assert!(edited.rgba != first.rgba, "the edit shows");
}
