//! A scene built from a document whose drawings are packed comes out the same as one built from the open document.

use fl_format::load::Blobs;
use fl_format::packed;
use fl_render::{build_scene_blobs, RenderOptions, View};
use serde_json::{json, Value};

/// The packed cache is shared by the tests of this file: they take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn doc() -> Value {
    let mut layers = Vec::new();
    let mut drawings = serde_json::Map::new();
    for l in 0..8 {
        let mut cels = Vec::new();
        for k in 0..3 {
            let id = format!("warm-{l}-{k}");
            let pts: Vec<Value> = (0..12).map(|i| json!({"x": 20 + i * 9 + l * 7, "y": 30 + (i * 13 + k * 17) % 90, "p": 0.5})).collect();
            drawings.insert(id.clone(), json!({"id": id, "kind": "vector", "shapes": [{"id": format!("s{l}{k}"), "type": "stroke", "points": pts, "color": "#2a6", "size": 5 + k}]}));
            cels.push(json!({"id": format!("c{l}-{k}"), "start": k * 4, "length": 4, "drawingId": id}));
        }
        // The last layer is hidden.
        layers.push(json!({"id": format!("l{l}"), "name": "L", "kind": "vector", "visible": l != 7, "locked": false, "opacity": 1, "cels": cels}));
    }
    json!({"format": "frameling", "version": 5, "id": "d", "name": "w", "width": 200, "height": 150, "fps": 12, "length": 12, "background": "#ffffff", "layers": layers, "drawings": drawings, "clips": [], "markers": [], "swatches": []})
}

#[test]
fn the_picture_is_the_same_whether_or_not_the_drawings_are_packed() {
    let _own = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let open = doc();
    let mut shut = open.clone();
    assert_eq!(packed::pack_all(&mut shut, 0), 24);
    let view = View::export(200.0, 150.0, 1.0);
    let blobs = Blobs::default();
    for frame in [0.0, 5.0, 9.0, 11.0] {
        let want = build_scene_blobs(&open, &blobs, frame, &RenderOptions::default(), &view);
        packed::clear_cache();
        let got = build_scene_blobs(&shut, &blobs, frame, &RenderOptions::default(), &view);
        assert!(!want.ops.is_empty());
        assert_eq!(format!("{:?}", got.ops), format!("{:?}", want.ops), "frame {frame}");
    }
}
