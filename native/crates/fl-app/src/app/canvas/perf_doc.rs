//! A made-up drawing for timing the timeline: a few hundred frames and a few dozen layers, some of them with symbols that move
//! and tween (so there are property rows to work out), some with long holds and some with a new drawing on every frame.

use serde_json::{json, Map, Value};

pub fn perf_doc(frames: usize, layers: usize) -> Value {
    let mut drawings = Map::new();
    let mut list = Vec::new();
    for li in 0..layers {
        let lid = format!("l{li}");
        let mut cels = Vec::new();
        let step = 1 + li % 5;
        let moving = li % 4 == 0;
        let mut at = 0;
        let mut k = 0;
        while at < frames {
            let len = step.min(frames - at);
            let did = format!("d{li}_{k}");
            let shapes = if moving {
                json!([{ "id": format!("i{li}_{k}"), "type": "instance", "symbolId": "s", "transform": { "x": (k * 3 % 200) as f64, "y": (li * 5) as f64, "scaleX": 1, "scaleY": 1, "rotation": (k * 7 % 90) as f64, "skew": 0 }, "opacity": 1, "play": "loop", "firstFrame": 0 }])
            } else {
                json!([])
            };
            drawings.insert(did.clone(), json!({ "id": did, "kind": "vector", "shapes": shapes }));
            let mut cel = json!({ "id": format!("c{li}_{k}"), "start": at, "length": len, "drawingId": did });
            if moving {
                cel["tween"] = json!({ "ease": "easeInOut" });
            }
            cels.push(cel);
            at += len;
            k += 1;
        }
        let mut layer = json!({ "id": lid, "name": format!("Layer {}", li + 1), "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels });
        if li % 7 == 3 {
            layer["effects"] = json!([{ "id": format!("fx{li}"), "kind": "blur", "on": true, "values": { "radius": 2 }, "keys": [{ "frame": 0, "values": { "radius": 1 } }, { "frame": frames / 2, "values": { "radius": 9 } }] }]);
        }
        list.push(layer);
    }
    json!({
        "format": "frameling", "version": 5, "id": "d_perf", "name": "Perf", "width": 1280, "height": 720, "fps": 24, "length": frames,
        "background": "#ffffff", "layers": list, "drawings": drawings, "clips": [{ "id": "k1", "name": "idle", "start": 0, "end": 99 }, { "id": "k2", "name": "run", "start": 100, "end": 249 }], "markers": [{ "id": "m1", "name": "hit", "frame": 120 }], "swatches": [], "animated": true
    })
}
