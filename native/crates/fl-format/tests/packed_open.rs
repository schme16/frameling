//! Opening a stub in place gives the same drawing whether the cache holds it open or not.

use fl_format::packed::{pack, resolve, unpack, unpack_in_place};
use serde_json::{json, Value};

fn drawing() -> Value {
    let shapes: Vec<Value> = (0..60).map(|n| json!({"id": format!("s{n}"), "type": "stroke", "color": "#102030", "points": (0..20).map(|k| json!({"x": k as f64 * 1.5, "y": (n + k) as f64, "p": 0.5})).collect::<Vec<_>>()})).collect();
    json!({"id": "d1", "kind": "vector", "shapes": shapes})
}

#[test]
fn a_stub_opens_the_same_from_the_cache_or_from_its_text() {
    let d = drawing();
    let stub = pack(&d).expect("big enough to pack");
    // Cold: read from the text.
    let mut cold = stub.clone();
    unpack_in_place(&mut cold);
    assert_eq!(cold, unpack(&stub).unwrap());
    // Warm: looked at first, so the cache holds it open.
    drop(resolve(&stub));
    let mut warm = stub.clone();
    unpack_in_place(&mut warm);
    assert_eq!(warm, cold);
    assert_eq!(warm, d);
}
