//! The pixel brush's "Pen, speed and fade" group, the parts that are plain logic (`src/dab/DynamicsOptions.tsx`, `src/dab/curve.ts`): which
//! settings a pen input can move and with which inputs, reading a setting's route out of the brush and writing it back, and the moves of
//! the response curve editor. The drawing of the controls is in `pen_ui.rs`. The brush stays the JSON the rest of the app keeps, with the
//! routes in `dynamics` as `{from, to, amount, invert, curve}`; a brush without them is a brush with none, so old brushes open as before.

use crate::app::draw::pixel::brush_cmds::{feel_curve, feel_of, route_for, with_route};
use fl_dab::curve::{clean_curve, curve_at, is_straight, MAX_CURVE_POINTS, MIN_GAP};
use fl_dab::dynamics::{FADE_DEFAULT, FADE_MAX, FADE_MIN};
use fl_dab::spec::{clean_taper, TAPER_MAX};
use serde_json::{json, Value};

/// A curve as its points, the first at input 0 and the last at 1.
pub type Points = Vec<[f64; 2]>;

pub fn straight() -> Points {
    vec![[0.0, 0.0], [1.0, 1.0]]
}

/// One setting the pen can move: the words for it and the inputs worth offering.
pub struct Target {
    pub id: &'static str,
    pub label: &'static str,
    pub hint: &'static str,
    pub sources: &'static [&'static str],
}

pub const TARGETS: [Target; 5] = [
    Target { id: "size", label: "Size follows", hint: "What makes the dab bigger or smaller as you draw.", sources: &["pressure", "tilt", "speed", "fade", "random"] },
    Target { id: "flow", label: "Flow follows", hint: "What makes the paint heavier or lighter as you draw.", sources: &["pressure", "tilt", "speed", "fade", "random"] },
    Target { id: "opacity", label: "Opacity follows", hint: "What makes the whole line fainter or stronger as you draw. Unlike flow, going over the same spot does not build it back up.", sources: &["pressure", "tilt", "speed", "fade", "random"] },
    Target { id: "angle", label: "Angle follows", hint: "What turns the tip as you draw.", sources: &["pressure", "tilt", "twist", "speed", "direction", "random"] },
    Target { id: "scatter", label: "Scatter follows", hint: "What lets the dabs wander off the line.", sources: &["pressure", "tilt", "speed", "fade", "random"] },
];

/// The name and the one-line meaning of an input.
pub fn source_words(id: &str) -> (&'static str, &'static str) {
    match id {
        "pressure" => ("Pressure", "How hard the pen presses. A mouse counts as full."),
        "tilt" => ("Tilt", "How far the pen leans over. A mouse counts as upright."),
        "twist" => ("Twist", "How far the pen is turned about its own barrel (pens that can tell)."),
        "speed" => ("Speed", "How fast the hand is moving."),
        "direction" => ("Direction", "Which way the line is heading, round the compass."),
        "fade" => ("Fading out", "Runs out along the stroke, so it starts full and ends at nothing. Set how far under Fade length."),
        "random" => ("Random", "A new random number for every dab."),
        _ => ("Something else", "An input from a brush file."),
    }
}

/// What the Amount slider says for a setting at `pct` percent.
pub fn amount_words(to: &str, pct: f64) -> String {
    let v = pct.round();
    match to {
        "angle" => format!("{}\u{b0} of turn", (v * 3.6).round()),
        "scatter" => format!("{v}% of the size"),
        _ => format!("down to {}%", 100.0 - v),
    }
}

/// The share of the range a route moves when it is first switched on, and the least the slider goes to (as a percent).
pub const AMOUNT_MIN: f64 = 5.0;

/// How one setting is driven now.
#[derive(Clone, Debug, PartialEq)]
pub struct RouteView {
    pub from: String,
    pub amount: f64,
    pub invert: bool,
    /// None for the plain straight line.
    pub curve: Option<Points>,
}

impl RouteView {
    pub fn points(&self) -> Points {
        self.curve.clone().unwrap_or_else(straight)
    }
}

fn routes(brush: &Value) -> Vec<Value> {
    brush.get("dynamics").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The first route that drives a setting, read the way the brush reads it (the amount held to 0 to 1, a curve that is not worth keeping read as
/// none). A brush with no `dynamics` has none.
pub fn route_of(brush: &Value, to: &str) -> Option<RouteView> {
    let rs = routes(brush);
    let r = route_for(&rs, to)?;
    let from = r.get("from").and_then(Value::as_str)?.to_string();
    let amount = r.get("amount").and_then(Value::as_f64).filter(|a| a.is_finite()).map_or(1.0, |a| a.clamp(0.0, 1.0));
    let curve = clean_curve(r.get("curve")).map(|c| c.points);
    Some(RouteView { from, amount, invert: r.get("invert").and_then(Value::as_bool) == Some(true), curve })
}

/// How many further routes drive the same setting (a brush from a file can hold more than the options show; they are kept as they came).
pub fn extra_routes(brush: &Value, to: &str) -> usize {
    routes(brush).iter().filter(|r| r.get("to").and_then(Value::as_str) == Some(to)).count().saturating_sub(1)
}

/// Whether any route in the brush takes its value from this input.
pub fn uses_source(brush: &Value, from: &str) -> bool {
    routes(brush).iter().any(|r| r.get("from").and_then(Value::as_str) == Some(from))
}

/// The `dynamics` list with the setting's input picked (None takes the route away). Amount, the other way round and the curve stay as they were.
pub fn with_source(brush: &Value, to: &str, from: Option<&str>) -> Value {
    let patch = from.map(|f| json!({ "from": f }));
    Value::Array(with_route(&routes(brush), to, patch))
}

pub fn with_amount(brush: &Value, to: &str, amount: f64) -> Value {
    Value::Array(with_route(&routes(brush), to, Some(json!({ "amount": (amount.clamp(0.0, 1.0) * 1000.0).round() / 1000.0 }))))
}

pub fn with_invert(brush: &Value, to: &str, invert: bool) -> Value {
    Value::Array(with_route(&routes(brush), to, Some(json!({ "invert": invert }))))
}

/// The route's curve changed; the plain straight line is written as none, so a brush left even carries nothing extra.
pub fn with_curve(brush: &Value, to: &str, curve: &[[f64; 2]]) -> Value {
    let v = if is_straight(curve) { Value::Null } else { json!(curve) };
    Value::Array(with_route(&routes(brush), to, Some(json!({ "curve": v }))))
}

// ---------------------------------------------------------------- the response curve

fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

/// One point moved. The ends only slide up and down; the others stay between their neighbours (`movePoint`).
pub fn move_point(c: &[[f64; 2]], i: usize, x: f64, y: f64) -> Points {
    let mut p = c.to_vec();
    if i >= p.len() {
        return p;
    }
    let last = p.len() - 1;
    if i == 0 || i == last {
        p[i][1] = r3(clamp01(y));
    } else {
        let (lo, hi) = (p[i - 1][0] + MIN_GAP, p[i + 1][0] - MIN_GAP);
        p[i] = [r3(x.min(hi).max(lo)), r3(clamp01(y))];
    }
    p
}

/// A new point at `x`, sitting on the curve where it is, so adding one changes nothing until it is dragged. None when the curve is full or
/// the spot is crowded (`addPoint`).
pub fn add_point(c: &[[f64; 2]], x: f64) -> Option<(Points, usize)> {
    if c.len() >= MAX_CURVE_POINTS {
        return None;
    }
    let v = clamp01(x);
    let at = c.iter().position(|q| q[0] > v)?;
    if at < 1 || v - c[at - 1][0] < MIN_GAP || c[at][0] - v < MIN_GAP {
        return None;
    }
    let mut p = c.to_vec();
    p.insert(at, [r3(v), r3(curve_at(c, v))]);
    Some((p, at))
}

/// A point taken away. The two ends stay (`removePoint`).
pub fn remove_point(c: &[[f64; 2]], i: usize) -> Points {
    if i == 0 || i + 1 >= c.len() {
        return c.to_vec();
    }
    c.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, q)| *q).collect()
}

/// The ready-made feels as `(label, how it feels, points)`, in the order the palette command steps through them.
pub fn feels() -> Vec<(&'static str, &'static str, Points)> {
    (0..crate::app::draw::pixel::brush_cmds::FEELS.len())
        .map(|i| {
            let f = &crate::app::draw::pixel::brush_cmds::FEELS[i];
            (f.1, f.2, curve_points(&feel_curve(i)))
        })
        .collect()
}

fn curve_points(v: &Value) -> Points {
    match v.as_array() {
        Some(a) => a.iter().filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?])).collect(),
        None => straight(),
    }
}

/// Which ready-made feel these points are, if any.
pub fn feel_index(c: &[[f64; 2]]) -> Option<usize> {
    feel_of(Some(&json!(c)))
}

/// The step the arrow keys move a dot by.
pub fn key_step(shift: bool) -> f64 {
    if shift { 0.1 } else { 0.02 }
}

// ---------------------------------------------------------------- fade length and the taper

pub fn fade_length(brush: &Value) -> f64 {
    brush.get("fadeLength").and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(FADE_DEFAULT, |v| v.round().clamp(FADE_MIN, FADE_MAX))
}

/// What the taper sliders show: start and end in brush widths, how thin and how faint the tip gets (0 to 1). None when the line has no taper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TaperView {
    pub start: f64,
    pub end: f64,
    pub size: f64,
    pub opacity: f64,
}

pub fn taper_of(brush: &Value) -> Option<TaperView> {
    clean_taper(brush.get("taper")).map(|t| TaperView { start: t.start, end: t.end, size: t.size, opacity: t.opacity })
}

/// The taper a line gets when it is switched on (the same as the palette command's).
pub fn default_taper() -> Value {
    json!({"start": 4, "end": 4, "size": 1, "opacity": 0})
}

/// The brush's taper with one field changed (the others stay, whatever else a brush file put there). Start and end are held to the longest
/// the format allows.
pub fn with_taper_field(brush: &Value, key: &str, v: f64) -> Value {
    let mut t = brush.get("taper").filter(|t| t.is_object()).cloned().unwrap_or_else(default_taper);
    let v = match key {
        "start" | "end" => r3(v.clamp(0.0, TAPER_MAX)),
        _ => r3(v.clamp(0.0, 1.0)),
    };
    t[key] = json!(v);
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brush_with(routes: Value) -> Value {
        json!({"size": 6, "dynamics": routes})
    }

    #[test]
    fn an_old_brush_without_routes_has_none_and_reads_as_nothing() {
        let old = json!({"size": 6, "spacing": 0.25});
        assert_eq!(route_of(&old, "size"), None);
        assert_eq!(extra_routes(&old, "size"), 0);
        assert!(!uses_source(&old, "fade"));
        assert_eq!(fade_length(&old), FADE_DEFAULT);
        assert_eq!(taper_of(&old), None);
        // Picking nothing on a brush with no routes leaves it with none.
        assert_eq!(with_source(&old, "size", None), json!([]));
    }

    #[test]
    fn picking_an_input_makes_a_route_at_the_usual_amount_and_nothing_takes_it_away() {
        let b = json!({});
        let on = with_source(&b, "size", Some("pressure"));
        let b = json!({"dynamics": on});
        let r = route_of(&b, "size").unwrap();
        assert_eq!((r.from.as_str(), r.amount, r.invert, r.curve.clone()), ("pressure", 0.7, false, None));
        let b2 = json!({"dynamics": with_source(&b, "angle", Some("direction"))});
        assert_eq!(route_of(&b2, "angle").unwrap().amount, 0.25);
        assert_eq!(route_of(&b2, "size").unwrap().from, "pressure");
        let gone = json!({"dynamics": with_source(&b2, "size", None)});
        assert_eq!(route_of(&gone, "size"), None);
        assert!(route_of(&gone, "angle").is_some(), "the others stay");
    }

    #[test]
    fn changing_the_input_keeps_the_amount_the_flip_and_the_bend() {
        let b = brush_with(json!([{"from": "pressure", "to": "flow", "amount": 0.4, "invert": true, "curve": [[0, 0], [0.4, 0.15], [0.75, 0.5], [1, 1]]}]));
        let b = json!({"dynamics": with_source(&b, "flow", Some("speed"))});
        let r = route_of(&b, "flow").unwrap();
        assert_eq!((r.from.as_str(), r.amount, r.invert), ("speed", 0.4, true));
        assert_eq!(r.curve.unwrap().len(), 4);
    }

    #[test]
    fn amount_and_the_other_way_round_are_written_and_read_back() {
        let b = json!({"dynamics": with_source(&json!({}), "scatter", Some("speed"))});
        let b = json!({"dynamics": with_amount(&b, "scatter", 0.35)});
        let b = json!({"dynamics": with_invert(&b, "scatter", true)});
        let r = route_of(&b, "scatter").unwrap();
        assert_eq!((r.amount, r.invert), (0.35, true));
        // A route written with no amount reads as the whole range, as the brush reads it.
        let bare = brush_with(json!([{"from": "tilt", "to": "size"}]));
        assert_eq!(route_of(&bare, "size").unwrap().amount, 1.0);
    }

    #[test]
    fn a_bent_curve_is_stored_and_an_even_one_is_left_out() {
        let b = json!({"dynamics": with_source(&json!({}), "size", Some("pressure"))});
        let bent = [[0.0, 0.0], [0.25, 0.5], [0.6, 0.85], [1.0, 1.0]];
        let b = json!({"dynamics": with_curve(&b, "size", &bent)});
        assert_eq!(route_of(&b, "size").unwrap().curve, Some(bent.to_vec()));
        let b = json!({"dynamics": with_curve(&b, "size", &straight())});
        assert_eq!(route_of(&b, "size").unwrap().curve, None);
        assert_eq!(b["dynamics"][0]["curve"], Value::Null);
    }

    #[test]
    fn what_is_written_is_what_the_brush_engine_reads() {
        let mut b = json!({"size": 6});
        b["dynamics"] = with_source(&b, "size", Some("pressure"));
        b["dynamics"] = with_curve(&b, "size", &[[0.0, 0.0], [0.4, 0.15], [0.75, 0.5], [1.0, 1.0]]);
        b["dynamics"] = with_amount(&b, "size", 0.5);
        b["dynamics"] = with_invert(&b, "size", true);
        let d = fl_dab::spec::DabBrush::clean(&b);
        assert_eq!(d.dynamics.len(), 1);
        let r = &d.dynamics[0];
        assert_eq!((r.amount, r.invert), (0.5, true));
        assert_eq!(r.curve.as_ref().unwrap().points.len(), 4);
        // The curve really bends the input: a firm hand keeps a light press small.
        assert!(r.curve.as_ref().unwrap().shape(0.4) < 0.2);
    }

    #[test]
    fn more_routes_for_one_setting_are_counted_and_kept() {
        let b = brush_with(json!([{"from": "pressure", "to": "size"}, {"from": "speed", "to": "size"}, {"from": "random", "to": "hue"}]));
        assert_eq!(extra_routes(&b, "size"), 1);
        let d = with_amount(&b, "size", 0.2);
        assert_eq!(d.as_array().unwrap().len(), 3);
        assert_eq!(d[1]["from"], json!("speed"));
    }

    #[test]
    fn moving_a_point_keeps_the_ends_at_their_ends_and_the_rest_between_neighbours() {
        let c = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        assert_eq!(move_point(&c, 0, 0.3, 0.2), vec![[0.0, 0.2], [0.5, 0.5], [1.0, 1.0]]);
        assert_eq!(move_point(&c, 2, 0.3, 2.0), vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]);
        assert_eq!(move_point(&c, 1, 3.0, 0.9)[1], [0.98, 0.9]);
        assert_eq!(move_point(&c, 1, -3.0, -1.0)[1], [0.02, 0.0]);
        assert_eq!(move_point(&c, 9, 0.5, 0.5), c);
    }

    #[test]
    fn adding_a_point_sits_on_the_line_and_stops_when_full_or_crowded() {
        let (p, i) = add_point(&straight(), 0.3).unwrap();
        assert_eq!((p.len(), i), (3, 1));
        assert_eq!(p[1], [0.3, 0.3]);
        assert!(add_point(&straight(), 0.0).is_none());
        assert!(add_point(&p, 0.31).is_none(), "too close to the one there");
        let mut full = straight();
        for k in 1..MAX_CURVE_POINTS - 2 {
            full = add_point(&full, k as f64 / MAX_CURVE_POINTS as f64).unwrap().0;
        }
        assert_eq!(full.len(), MAX_CURVE_POINTS - 1);
        let (eight, _) = add_point(&full, 0.95).unwrap();
        assert_eq!(eight.len(), MAX_CURVE_POINTS);
        assert!(add_point(&eight, 0.5625).is_none(), "up to eight and no more");
    }

    #[test]
    fn removing_a_point_leaves_the_ends() {
        let c = vec![[0.0, 0.0], [0.5, 0.8], [1.0, 1.0]];
        assert_eq!(remove_point(&c, 1), straight());
        assert_eq!(remove_point(&c, 0), c);
        assert_eq!(remove_point(&c, 2), c);
    }

    #[test]
    fn the_ready_made_feels_are_known_by_their_points_and_a_changed_one_is_not() {
        let all = feels();
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].0, "Even");
        for (i, f) in all.iter().enumerate() {
            assert_eq!(feel_index(&f.2), Some(i), "{}", f.0);
        }
        let (moved, _) = add_point(&straight(), 0.5).unwrap();
        let moved = move_point(&moved, 1, 0.5, 0.9);
        assert_eq!(feel_index(&moved), None);
    }

    #[test]
    fn the_taper_reads_and_writes_field_by_field_and_keeps_what_a_file_put_there() {
        let b = json!({"taper": {"start": 4, "end": 4, "size": 1, "opacity": 0, "shape": 2}});
        let v = taper_of(&b).unwrap();
        assert_eq!((v.start, v.end, v.size, v.opacity), (4.0, 4.0, 1.0, 0.0));
        let t = with_taper_field(&b, "end", 12.5);
        assert_eq!(t["end"], json!(12.5));
        assert_eq!(t["shape"], json!(2), "the rest stays");
        assert_eq!(with_taper_field(&b, "start", 999.0)["start"], json!(TAPER_MAX));
        assert_eq!(with_taper_field(&b, "size", 3.0)["size"], json!(1.0));
        // Switched on from nothing it starts as the command's taper.
        assert_eq!(with_taper_field(&json!({}), "opacity", 0.5)["start"], json!(4));
        // A taper that does nothing reads as none.
        assert_eq!(taper_of(&json!({"taper": {"start": 0, "end": 0, "size": 1, "opacity": 0}})), None);
    }

    #[test]
    fn the_fade_length_is_held_to_what_the_format_allows() {
        assert_eq!(fade_length(&json!({"fadeLength": 5})), FADE_MIN);
        assert_eq!(fade_length(&json!({"fadeLength": 99999})), FADE_MAX);
        assert_eq!(fade_length(&json!({"fadeLength": 321.4})), 321.0);
    }

    #[test]
    fn every_setting_and_input_has_words() {
        for t in &TARGETS {
            assert!(!t.label.is_empty() && !t.hint.is_empty());
            for s in t.sources {
                assert_ne!(source_words(s).0, "Something else", "{s}");
            }
        }
        assert_eq!(amount_words("size", 70.0), "down to 30%");
        assert_eq!(amount_words("angle", 25.0), "90\u{b0} of turn");
        assert_eq!(amount_words("scatter", 50.0), "50% of the size");
    }
}
