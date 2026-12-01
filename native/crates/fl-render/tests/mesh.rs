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
