//! Pasting keys between vector and pixel layers: what draws the shapes into pixels. The rest of it (the grid, the hardening of the
//! edges, the picture symbol, the ids) is `fl_doc::tl::convert`, held to today's; this is the renderer it asks for.
//!
//! A canvas draws the same shapes a little differently on every machine, so nothing here can match today's byte for byte: what is agreed
//! is the picture after the edges are hardened (an art pixel is more than half covered or it is clear), and `tolerance` in the tests
//! says how many pixels may land the other way: about the ones that straddle an edge.

use fl_doc::symbols::root_doc;
use fl_doc::tl::convert::Raster;
use fl_pixel::palette::{reduce_to_palette, starter_palette, Palette};
use fl_render::scene::{RenderOptions, View};
use fl_render::{build_scene_blobs, render_cpu, CpuOptions};
use serde_json::{json, Value};

/// Draws shapes with the CPU back end of the one renderer.
pub struct CpuRaster {
    pub blobs: fl_format::load::Blobs,
}

impl CpuRaster {
    pub fn new(blobs: &fl_format::load::Blobs) -> CpuRaster {
        CpuRaster { blobs: blobs.clone() }
    }
}

/// `onlyShapes`: the document with one layer that holds just these shapes, so the one renderer draws them (symbols, text and all).
fn only_shapes(doc: &Value, shapes: &[Value]) -> Value {
    // A symbol that is open for editing keeps the scene's own symbols with it; the shapes are the scene's, so look at the root.
    let mut d = root_doc(doc).into_owned();
    let drawing_id = "copy-drawing";
    let layer = json!({"id": "copy-layer", "name": "Copy", "kind": "vector", "visible": true, "locked": false, "opacity": 1,
        "cels": [{"id": "copy-cel", "start": 0, "length": 1, "drawingId": drawing_id}]});
    if let Value::Object(o) = &mut d {
        o.insert("layers".into(), json!([layer]));
        match o.get_mut("drawings") {
            Some(Value::Object(m)) => {
                m.insert(drawing_id.into(), json!({"id": drawing_id, "kind": "vector", "shapes": shapes}));
            }
            _ => {
                o.insert("drawings".into(), json!({ drawing_id: {"id": drawing_id, "kind": "vector", "shapes": shapes} }));
            }
        }
        for k in ["editing", "artboards", "activeArtboard", "camera", "inOut"] {
            o.shift_remove(k);
        }
        o.insert("clips".into(), json!([]));
        o.insert("markers".into(), json!([]));
    }
    d
}

impl Raster for CpuRaster {
    fn draw(&self, doc: &Value, shapes: &[Value], gw: usize, gh: usize, pixel_size: f64) -> Vec<u8> {
        // The picture covers the grid at one picture pixel to an art pixel, the way the page is `pixel_size` units to an art pixel.
        let scale = 1.0 / pixel_size;
        let (w, h) = (((gw as f64 * pixel_size * scale).ceil() as u32).max(1), ((gh as f64 * pixel_size * scale).ceil() as u32).max(1));
        let only = only_shapes(doc, shapes);
        let opts = RenderOptions { background: false, include_hidden: true, camera: false, flatten: 0.03, dither: false, seams: true };
        let view = View { width: w, height: h, transform: [scale, 0.0, 0.0, scale, 0.0, 0.0] };
        let scene = build_scene_blobs(&only, &self.blobs, 0.0, &opts, &view);
        let img = match render_cpu(&scene, CpuOptions::default()) {
            Ok(i) => i,
            Err(_) => return vec![0u8; gw * gh * 4],
        };
        // The picture can come out a pixel off when the page isn't a whole number of art pixels; the grid is the size that counts.
        let (w, h) = (w as usize, h as usize);
        if w == gw && h == gh {
            return img.rgba;
        }
        let mut fixed = vec![0u8; gw * gh * 4];
        for y in 0..gh.min(h) {
            let n = gw.min(w) * 4;
            fixed[y * gw * 4..y * gw * 4 + n].copy_from_slice(&img.rgba[y * w * 4..y * w * 4 + n]);
        }
        fixed
    }

    fn to_palette(&self, doc: &Value, pixels: Vec<u8>) -> (Vec<u8>, usize) {
        let p = doc.get("palette").and_then(Palette::from_json).unwrap_or_else(starter_palette);
        reduce_to_palette(&pixels, &p.rgb(), Some(&p.alpha()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_doc::tl::pixels::harden_edges;

    fn doc() -> Value {
        json!({"id": "d", "width": 64, "height": 48, "fps": 12, "length": 4, "background": "#ffffff", "layers": [], "drawings": {}})
    }

    fn polygon(points: &[(f64, f64)]) -> Value {
        let pts: Vec<Value> = points.iter().map(|(x, y)| json!({"x": x, "y": y})).collect();
        json!({"id": "f1", "type": "fill", "paths": [{"points": pts, "closed": true}], "color": "#cc3344", "opacity": 1})
    }

    fn drawn(shapes: &[Value], gw: usize, gh: usize, ps: f64) -> Vec<u8> {
        let r = CpuRaster::new(&fl_format::load::Blobs::new());
        let d = r.draw(&doc(), shapes, gw, gh, ps);
        assert_eq!(d.len(), gw * gh * 4, "exactly the grid, whatever the page size");
        harden_edges(&d, 128).0
    }

    fn solid(px: &[u8], gw: usize, x: usize, y: usize) -> bool {
        px[(y * gw + x) * 4 + 3] == 255
    }

    #[test]
    fn a_square_on_the_grid_fills_exactly_its_art_pixels() {
        // 64 x 48 page in 8 unit art pixels: an 8 x 6 grid. A square over pixels 2 to 4 across and 1 to 2 down.
        let px = drawn(&[polygon(&[(16.0, 8.0), (40.0, 8.0), (40.0, 24.0), (16.0, 24.0)])], 8, 6, 8.0);
        for y in 0..6 {
            for x in 0..8 {
                assert_eq!(solid(&px, 8, x, y), (2..5).contains(&x) && (1..3).contains(&y), "pixel {x},{y}");
            }
        }
        // The colour of what is solid is the shape's own.
        assert_eq!(&px[((1 * 8 + 2) * 4)..((1 * 8 + 2) * 4 + 4)], &[0xcc, 0x33, 0x44, 255]);
    }

    #[test]
    fn an_edge_between_art_pixels_goes_with_what_covers_more_than_half() {
        // The left edge is 3 units into a pixel of 8: 5/8 covered, so it is in. The right edge is 2 units in: 2/8, so it is out.
        let px = drawn(&[polygon(&[(3.0, 0.0), (18.0, 0.0), (18.0, 48.0), (3.0, 48.0)])], 8, 6, 8.0);
        assert!(solid(&px, 8, 0, 0), "5/8 covered");
        assert!(solid(&px, 8, 1, 0));
        assert!(!solid(&px, 8, 2, 0), "2/8 covered");
    }

    #[test]
    fn a_disc_agrees_with_the_true_disc_except_where_the_edge_runs_through_the_pixel() {
        // The agreed tolerance: a canvas and this one draw an edge a little differently, so an art pixel whose middle is within
        // three quarters of a pixel of the edge may go either way. Every other pixel has to match the true disc.
        let (gw, gh, ps) = (32usize, 24usize, 2.0);
        let (cx, cy, r) = (32.0, 24.0, 17.3);
        let pts: Vec<(f64, f64)> = (0..180).map(|i| (cx + r * (i as f64 / 180.0 * std::f64::consts::TAU).cos(), cy + r * (i as f64 / 180.0 * std::f64::consts::TAU).sin())).collect();
        let px = drawn(&[polygon(&pts)], gw, gh, ps);
        let (mut either, mut wrong) = (0, 0);
        for y in 0..gh {
            for x in 0..gw {
                let (mx, my) = ((x as f64 + 0.5) * ps, (y as f64 + 0.5) * ps);
                let off = ((mx - cx).hypot(my - cy) - r) / ps;
                if off.abs() <= 0.75 {
                    either += 1;
                } else if solid(&px, gw, x, y) != (off < 0.0) {
                    wrong += 1;
                }
            }
        }
        assert_eq!(wrong, 0, "no pixel away from the edge may be wrong");
        assert!(either > 20, "the test looked at the edge ({either} pixels)");
        // And near the edge it is mostly right: more than 90 in 100 of the edge pixels agree with the true disc.
        let mut near_ok = 0;
        for y in 0..gh {
            for x in 0..gw {
                let (mx, my) = ((x as f64 + 0.5) * ps, (y as f64 + 0.5) * ps);
                let off = ((mx - cx).hypot(my - cy) - r) / ps;
                if off.abs() <= 0.75 && solid(&px, gw, x, y) == (off < 0.0) {
                    near_ok += 1;
                }
            }
        }
        assert!(near_ok * 100 > either * 90, "{near_ok} of {either} edge pixels agree");
    }

    #[test]
    fn a_page_that_is_not_a_whole_number_of_pixels_still_gives_the_grid() {
        // 64 wide in 6 unit pixels is 10.67: the grid is 11 across.
        let px = drawn(&[polygon(&[(0.0, 0.0), (64.0, 0.0), (64.0, 48.0), (0.0, 48.0)])], 11, 8, 6.0);
        assert_eq!(px.len(), 11 * 8 * 4);
        assert!(solid(&px, 11, 0, 0) && solid(&px, 11, 9, 7));
    }

    #[test]
    fn a_locked_palette_moves_every_colour_to_a_colour_of_the_palette() {
        let r = CpuRaster::new(&fl_format::load::Blobs::new());
        let mut d = doc();
        d["palette"] = json!({"name": "Two", "colors": ["#000000", "#ffffff"], "ramps": []});
        let (out, changed) = r.to_palette(&d, vec![250, 240, 245, 255, 5, 9, 12, 255]);
        assert_eq!(changed, 2);
        assert_eq!(&out[0..4], &[255, 255, 255, 255]);
        assert_eq!(&out[4..8], &[0, 0, 0, 255]);
    }
}

#[cfg(test)]
mod paste_tests {
    use super::super::commands::{copy_keys, paste_keys};
    use super::super::Hub;
    use crate::app::ask::Queue;
    use fl_doc::choices::Choices;
    use fl_doc::jv::{f, list, s_or_empty};
    use fl_doc::owners::Owners;
    use fl_doc::store::{Store, UiPatch};
    use serde_json::json;

    fn blob_shape(x: f64) -> serde_json::Value {
        let pts: Vec<_> = (0..24).map(|k| { let a = k as f64 / 24.0 * std::f64::consts::TAU; json!({"x": x + 80.0 * a.cos(), "y": 200.0 + 80.0 * a.sin()}) }).collect();
        json!({"id": "s1", "type": "fill", "paths": [{"points": pts, "closed": true}], "color": "#cc3344", "opacity": 1})
    }

    #[test]
    fn a_drawing_copied_from_a_vector_layer_lands_on_a_pixel_layer_as_pixels_you_can_see() {
        let doc = json!({"id": "d", "width": 640, "height": 400, "fps": 12, "length": 16, "background": "#ffffff",
            "layers": [
                {"id": "P", "name": "Pixels", "kind": "pixel", "pixelSize": 8, "visible": true, "locked": false, "opacity": 1, "cels": []},
                {"id": "V", "name": "Drawing", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 8, "drawingId": "d1"}]}],
            "drawings": {"d1": {"id": "d1", "kind": "vector", "shapes": [blob_shape(150.0)]}}});
        let mut store = Store::new(doc);
        fl_doc::settle::add_app_settlers(&mut store);
        let choices = Choices::new(Owners::new(), None);
        for d in crate::app::shell::data::load_catalogue().1 {
            choices.register_choice(d);
        }
        let hub = Hub::new(choices, Queue::new(false));
        store.set_ui(UiPatch { active_layer_id: Some(Some("V".into())), frame: Some(0.0), ..Default::default() });
        copy_keys(&mut store, &hub, &["c:V:c1".to_string()]).expect("copied");
        store.set_ui(UiPatch { active_layer_id: Some(Some("P".into())), frame: Some(10.0), ..Default::default() });
        paste_keys(&mut store, &hub, false, false);
        let layer = &list(store.doc(), "layers")[0];
        assert_eq!(list(layer, "cels").len(), 1, "a key landed on the pixel layer");
        let d = &store.doc()["drawings"][s_or_empty(&list(layer, "cels")[0], "drawingId")];
        assert_eq!(s_or_empty(d, "kind"), "pixel");
        assert!(f(d, "width") > 5.0 && f(d, "height") > 5.0, "a block of pixels: {d}");
        let key = d["pixels"]["$blob"].as_str().unwrap();
        let bytes = store.blobs.get(key).expect("its bytes are in the store");
        assert_eq!(bytes.len(), (f(d, "width") * f(d, "height") * 4.0) as usize);
        assert!(bytes.chunks(4).any(|p| p[3] == 255 && p[0] > 150), "red, solid pixels");
        // And it draws: the one renderer shows the red pixels on the page at that frame.
        use fl_render::{build_scene_blobs, render_cpu, CpuOptions};
        let opts = fl_render::scene::RenderOptions { background: true, ..Default::default() };
        let view = fl_render::scene::View { width: 640, height: 400, transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
        let scene = build_scene_blobs(store.doc(), &store.blobs, 10.0, &opts, &view);
        let img = render_cpu(&scene, CpuOptions::default()).unwrap();
        let red = img.rgba.chunks(4).filter(|p| p[0] > 180 && p[1] < 90 && p[2] < 100).count();
        assert!(red > 5000, "the pasted pixels show on the page ({red} red pixels)");
    }
}
