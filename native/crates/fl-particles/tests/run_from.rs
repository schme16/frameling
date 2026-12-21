//! A key cut out of a hold carries on: its emitters run from where the hold had got to (`runFrom` on the key), so cutting a hold
//! doesn't make the particles vanish and start again.

use fl_doc::pose::pose_at;
use serde_json::{json, Value};

fn emitter() -> Value {
    json!({"id": "e", "type": "particles", "transform": {"x": 50, "y": 50, "scaleX": 1, "scaleY": 1, "rotation": 0, "skew": 0}, "emitter": "point", "rate": 20, "life": 2, "speed": 40})
}

fn doc(cels: Value) -> Value {
    json!({"id": "d", "width": 100, "height": 100, "fps": 12, "length": 24,
        "drawings": {"v": {"id": "v", "kind": "vector", "shapes": [emitter()]}},
        "layers": [{"id": "l", "name": "Sparks", "kind": "vector", "visible": true, "locked": false, "opacity": 1, "cels": cels}]})
}

fn time_at(doc: &Value, frame: f64) -> f64 {
    let k = fl_particles::kind::kinds();
    let d = pose_at(&k, doc, &doc["layers"][0], frame, 0).unwrap();
    d["shapes"][0]["posedTime"].as_f64().unwrap()
}

#[test]
fn a_key_cut_from_a_hold_runs_on_from_where_the_hold_was() {
    let whole = doc(json!([{"id": "c", "start": 0, "length": 24, "drawingId": "v"}]));
    let cut = doc(json!([{"id": "c", "start": 0, "length": 9, "drawingId": "v"}, {"id": "c2", "start": 9, "length": 15, "drawingId": "v", "runFrom": 9}]));
    let fresh = doc(json!([{"id": "c", "start": 0, "length": 9, "drawingId": "v"}, {"id": "c2", "start": 9, "length": 15, "drawingId": "v"}]));
    for frame in [9.0, 12.0, 20.0] {
        assert_eq!(time_at(&cut, frame), time_at(&whole, frame), "frame {frame}");
    }
    assert_eq!(time_at(&fresh, 9.0), 0.0, "without it the cut starts again, as files from before did");
}
