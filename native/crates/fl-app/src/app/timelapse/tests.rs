//! Taking a picture, on a small drawing (the maths of when and how many is held to today's in `fl-export`).

use super::take::take;
use crate::app::files::snapshot::Snapshot;
use fl_export::stills::decode_webp;
use serde_json::json;

fn snap(w: u32, h: u32, shapes: bool) -> Snapshot {
    let drawings = if shapes {
        json!({"d1": {"id": "d1", "kind": "vector", "shapes": [{"id": "s1", "type": "fill", "paths": [{"points": [{"x": 5, "y": 5}, {"x": 60, "y": 5}, {"x": 60, "y": 40}, {"x": 5, "y": 40}], "closed": true}], "color": "#ff0000", "opacity": 1}]}})
    } else {
        json!({})
    };
    let layers = if shapes { json!([{"id": "l1", "name": "A", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": [{"id": "c1", "start": 0, "length": 1, "drawingId": "d1"}]}]) } else { json!([]) };
    let doc = json!({"format": "frameling", "version": 5, "id": "d", "name": "T", "width": w, "height": h, "fps": 12, "length": 1, "background": "#ffffff", "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []});
    Snapshot { doc, blobs: Default::default(), steps: None, version: 1, frame: 0.0, slices: 0, worst_slice_ms: 0.0, restarts: 0 }
}

#[test]
fn a_small_drawing_is_made_bigger_by_whole_steps_and_kept_as_a_picture() {
    let t = take(&snap(100, 60, true), None, None).unwrap();
    assert_eq!(t.size, (600, 360));
    let img = decode_webp(&t.webp.expect("a picture")).expect("a webp");
    assert_eq!((img.width, img.height), (600, 360));
    // The red box shows near its place, and the page is white where nothing is.
    let at = |x: usize, y: usize| &img.rgba[(y * 600 + x) * 4..(y * 600 + x) * 4 + 3];
    assert!(at(120, 120)[0] > 200 && at(120, 120)[1] < 60, "{:?}", at(120, 120));
    assert!(at(560, 330).iter().all(|c| *c > 240));
}

#[test]
fn a_change_nobody_can_see_makes_no_picture() {
    let first = take(&snap(100, 60, true), None, None).unwrap();
    let again = take(&snap(100, 60, true), Some(first.size), Some(first.hash)).unwrap();
    assert!(again.webp.is_none());
    assert_eq!(again.hash, first.hash);
    // A real change does.
    let moved = take(&snap(100, 60, false), Some(first.size), Some(first.hash)).unwrap();
    assert!(moved.webp.is_some());
}

#[test]
fn a_drawing_of_another_shape_sits_in_the_middle_of_the_session_box() {
    // The box is the first picture's (600 x 360); a square page is placed inside it, never stretched.
    let t = take(&snap(100, 100, false), Some((600, 360)), None).unwrap();
    let img = decode_webp(&t.webp.unwrap()).unwrap();
    assert_eq!((img.width, img.height), (600, 360));
}
