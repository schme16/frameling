//! A power on a pen control (Procreate raises its opacity controls to a power): read back, and applied to the push.

use fl_dab::dynamics::{Inputs, clean_routes, effects_of};
use fl_dab::rng::Rng;
use serde_json::json;

fn push(route: serde_json::Value, pressure: f64) -> fl_dab::dynamics::Effects {
    let routes = clean_routes(Some(&json!([route])));
    let i = Inputs { pressure: Some(pressure), ..Inputs::default() };
    effects_of(&routes, &i, 150.0, &mut Rng::new(1.0))
}

#[test]
fn a_light_touch_is_lighter_with_a_power_and_a_full_one_is_untouched() {
    let straight = push(json!({ "from": "pressure", "to": "opacity", "amount": 0.5, "invert": false }), 0.2).opacity;
    let powered = push(json!({ "from": "pressure", "to": "opacity", "amount": 0.5, "invert": false, "power": 2 }), 0.2).opacity;
    assert!((straight - 0.6).abs() < 1e-9);
    assert!((powered - 0.36).abs() < 1e-9);
    assert_eq!(push(json!({ "from": "pressure", "to": "flow", "amount": 1, "invert": false, "power": 2 }), 1.0).flow, 1.0);
    // A power is only for opacity and flow.
    assert!((push(json!({ "from": "pressure", "to": "size", "amount": 1, "invert": false, "power": 2 }), 0.5).size - 0.5).abs() < 1e-9);
}

#[test]
fn a_power_is_kept_only_above_one_and_to_four() {
    let p = |v: serde_json::Value| clean_routes(Some(&json!([{ "from": "pressure", "to": "flow", "amount": 1, "invert": false, "power": v }])))[0].power;
    assert_eq!(p(json!(2)), 2.0);
    assert_eq!(p(json!(9)), 4.0);
    assert_eq!(p(json!(1)), 1.0);
    assert_eq!(p(json!("x")), 1.0);
}
