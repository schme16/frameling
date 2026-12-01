//! The pixel brush's switches in the palette (`src/dab/commands.ts`): pen pressure, how the pen feels, the paint mode, the taper, the paper
//! grain, the dual tip, colour wobble and wet paint. Each reads and writes the brush the way the options do, so the panel follows.
//! The picture tip's own commands wait for its editor.

use crate::app::ask::{Queue, ToastOpts};
use crate::app::shell::commands::{CommandTable, Handler};
use crate::app::tool_options::ToolState;
use fl_doc::store::{Store, UiPatch};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::rc::Rc;

/// The ready-made pen feels, in the order the command steps through them: id, label, how it feels and the curve (none for even).
pub const FEELS: [(&str, &str, &str, Option<[[f64; 2]; 4]>); 5] = [
    ("straight", "Even", "Straight through: twice the press, twice the effect.", None),
    ("light", "Light touch", "A gentle press already does most of the work, so a light hand still gets a full mark.", Some([[0.0, 0.0], [0.25, 0.5], [0.6, 0.85], [1.0, 1.0]])),
    ("firm", "Firm hand", "Needs a proper press to get going, so a light hand stays small and faint.", Some([[0.0, 0.0], [0.4, 0.15], [0.75, 0.5], [1.0, 1.0]])),
    ("soft-ends", "Soft ends", "Slow to start and slow to finish, quick through the middle.", Some([[0.0, 0.0], [0.3, 0.15], [0.7, 0.85], [1.0, 1.0]])),
    ("ignore-light", "Ignore the lightest", "Nothing happens until the press passes a fifth, which stops tiny accidental marks.", None),
];

/// How much a route pushes when it is first switched on, for each target (`START_AMOUNT`).
pub fn start_amount(to: &str) -> f64 {
    match to {
        "size" | "flow" | "opacity" => 0.7,
        "angle" | "lightness" => 0.25,
        "scatter" => 0.5,
        "mix" => 1.0,
        "hue" => 0.15,
        "saturation" => 0.3,
        _ => 0.5,
    }
}

fn routes(brush: &Value) -> Vec<Value> {
    brush.get("dynamics").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The first route that drives a target, or none.
pub fn route_for<'a>(rs: &'a [Value], to: &str) -> Option<&'a Value> {
    rs.iter().find(|r| r.get("to").and_then(Value::as_str) == Some(to))
}

/// The routes with the one for `to` taken away (`patch` none), changed, or added from a source (`withRoute`).
pub fn with_route(rs: &[Value], to: &str, patch: Option<Value>) -> Vec<Value> {
    let at = rs.iter().position(|r| r.get("to").and_then(Value::as_str) == Some(to));
    match (patch, at) {
        (None, None) => rs.to_vec(),
        (None, Some(i)) => rs.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, r)| r.clone()).collect(),
        (Some(p), None) => {
            let Some(from) = p.get("from").and_then(Value::as_str) else { return rs.to_vec() };
            let mut out = rs.to_vec();
            out.push(json!({"from": from, "to": to, "amount": p.get("amount").and_then(Value::as_f64).unwrap_or_else(|| start_amount(to)), "invert": p.get("invert").and_then(Value::as_bool).unwrap_or(false), "curve": p.get("curve").cloned().unwrap_or(Value::Null)}));
            out
        }
        (Some(p), Some(i)) => {
            let mut out = rs.to_vec();
            if let (Some(o), Some(po)) = (out[i].as_object_mut(), p.as_object()) {
                for (k, v) in po {
                    o.insert(k.clone(), v.clone());
                }
            }
            out
        }
    }
}

fn same_curve(a: Option<&Value>, b: Option<&[[f64; 2]]>) -> bool {
    let pts = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?])).collect::<Vec<_>>());
    let a = a.filter(|v| !v.is_null()).and_then(pts);
    match (a, b) {
        (None, None) => true,
        (Some(x), None) => x.len() == 2 && x[0] == [0.0, 0.0] && x[1] == [1.0, 1.0],
        (None, Some(y)) => y.len() == 2 && y[0] == [0.0, 0.0] && y[1] == [1.0, 1.0],
        (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| (p[0] - q[0]).abs() < 1e-3 && (p[1] - q[1]).abs() < 1e-3),
    }
}

/// Which pen feel a curve is, as an index into `FEELS` (the last one is a curve made of three points, so it is compared by shape).
pub fn feel_of(curve: Option<&Value>) -> Option<usize> {
    const IGNORE: [[f64; 2]; 3] = [[0.0, 0.0], [0.2, 0.0], [1.0, 1.0]];
    (0..FEELS.len()).find(|&i| if i == 4 { same_curve(curve, Some(&IGNORE)) } else { same_curve(curve, FEELS[i].3.as_ref().map(|c| &c[..])) })
}

/// The next feel after the curve now in hand (`pixelbrush.feel`), wrapping round.
pub fn next_feel(now: Option<&Value>) -> usize {
    (feel_of(now).map_or(0, |i| i + 1)) % FEELS.len()
}

pub fn feel_curve(i: usize) -> Value {
    if i == 4 {
        return json!([[0.0, 0.0], [0.2, 0.0], [1.0, 1.0]]);
    }
    FEELS[i].3.map_or(Value::Null, |c| json!(c))
}

/// The next paint mode in the brush's list, wrapping round (`stepBlend`).
pub fn next_blend(now: &str) -> &'static str {
    let list = &fl_dab::blend::BRUSH_BLENDS;
    let i = list.iter().position(|(n, _)| *n == now).unwrap_or(0);
    list[(i + 1) % list.len()].0
}

fn has_route(t: &ToolState, to: &str, from: Option<&str>) -> bool {
    route_for(&routes(&t.brush), to).is_some_and(|r| from.is_none_or(|f| r.get("from").and_then(Value::as_str) == Some(f)))
}

pub fn register(table: &mut CommandTable, store: &Rc<RefCell<Store>>, tools: &Rc<RefCell<ToolState>>, asks: &Queue) {
    let tell = {
        let q = asks.clone();
        move |m: &str| {
            q.toast(m, ToastOpts { duration_ms: Some(1800), ..Default::default() });
        }
    };
    // `run` changes the brush and says what it did; `checked` says whether it is on.
    let mut cmd = |id: &str, run: Rc<dyn Fn(&mut ToolState) -> Option<String>>, checked: Option<Rc<dyn Fn(&ToolState) -> bool>>| {
        let (ts, st, tell) = (tools.clone(), store.clone(), tell.clone());
        let on_pixel = store.clone();
        let mut h = Handler::new(move || {
            if let Ok(mut s) = st.try_borrow_mut() {
                if s.ui().tool != "pixel-brush" {
                    s.set_ui(UiPatch { tool: Some("pixel-brush".into()), ..Default::default() });
                }
            }
            let said = ts.try_borrow_mut().ok().and_then(|mut t| run(&mut t));
            if let Some(m) = said {
                tell(&m);
            }
        })
        .enabled(move || on_pixel.try_borrow().map(|s| crate::app::draw::on_pixel_layer(&s)).unwrap_or(true));
        if let Some(c) = checked {
            let (ts2, st2) = (tools.clone(), store.clone());
            h = h.checked(move || st2.try_borrow().map(|s| s.ui().tool == "pixel-brush").unwrap_or(false) && ts2.try_borrow().map(|t| c(&t)).unwrap_or(false));
        }
        table.register(id, h);
    };

    cmd(
        "pixelbrush.pen",
        Rc::new(|t| {
            let on = has_route(t, "size", Some("pressure"));
            let r = with_route(&routes(&t.brush), "size", if on { None } else { Some(json!({"from": "pressure"})) });
            t.set_brush_fields(&[("dynamics", json!(r))]);
            Some(if on { "Pressure no longer changes the size." } else { "Press harder for a bigger mark. A mouse paints at full size." }.into())
        }),
        Some(Rc::new(move |t| has_route(t, "size", Some("pressure")))),
    );
    cmd(
        "pixelbrush.feel",
        Rc::new(|t| {
            let rs = routes(&t.brush);
            let mine: Vec<&Value> = rs.iter().filter(|r| r.get("from").and_then(Value::as_str) == Some("pressure")).collect();
            if mine.is_empty() {
                let r = with_route(&rs, "size", Some(json!({"from": "pressure", "curve": feel_curve(1)})));
                t.set_brush_fields(&[("dynamics", json!(r))]);
                return Some("Pen pressure now changes the size, with a light touch.".into());
            }
            let next = next_feel(mine[0].get("curve"));
            let r: Vec<Value> = rs
                .iter()
                .map(|r| {
                    let mut r = r.clone();
                    if r.get("from").and_then(Value::as_str) == Some("pressure") {
                        r["curve"] = feel_curve(next);
                    }
                    r
                })
                .collect();
            t.set_brush_fields(&[("dynamics", json!(r))]);
            Some(format!("Pen feel: {}. {}", FEELS[next].1, FEELS[next].2))
        }),
        None,
    );
    cmd(
        "pixelbrush.blend",
        Rc::new(|t| {
            let next = next_blend(t.brush.get("blend").and_then(Value::as_str).unwrap_or("normal"));
            t.set_brush_fields(&[("blend", json!(next))]);
            Some(if next == "normal" { "Paint mode: paint over what is there.".to_string() } else { {
                let term = fl_doc::tl::blend::BLEND_MODES.iter().find(|b| b.0 == next).map_or("", |b| b.2);
                format!("Paint mode: {} ({}).", fl_doc::tl::blend::blend_label(next), term)
            } })
        }),
        None,
    );
    cmd(
        "pixelbrush.fade",
        Rc::new(|t| {
            let on = has_route(t, "size", Some("fade"));
            let r = with_route(&routes(&t.brush), "size", if on { None } else { Some(json!({"from": "fade", "amount": 1.0})) });
            t.set_brush_fields(&[("dynamics", json!(r))]);
            Some(if on { "Strokes stay one size." } else { "Strokes now thin to a point." }.into())
        }),
        Some(Rc::new(move |t| has_route(t, "size", Some("fade")))),
    );
    let set = |k: &'static str, on_value: Value| -> Rc<dyn Fn(&mut ToolState) -> Option<String>> {
        Rc::new(move |t| {
            let on = t.brush.get(k).is_some_and(|v| !v.is_null());
            t.set_brush_fields(&[(k, if on { Value::Null } else { on_value.clone() })]);
            None
        })
    };
    let has = |k: &'static str| -> Option<Rc<dyn Fn(&ToolState) -> bool>> { Some(Rc::new(move |t| t.brush.get(k).is_some_and(|v| !v.is_null()))) };
    cmd("pixelbrush.grain", set("grain", json!({"depth": 0.8, "scale": 1, "moving": false})), has("grain"));
    cmd("pixelbrush.taper", set("taper", json!({"start": 4, "end": 4, "size": 1, "opacity": 0})), has("taper"));
    cmd("pixelbrush.dual", set("dual", json!({"tip": "round", "size": 3, "density": 0.4, "cut": false})), has("dual"));
    cmd(
        "pixelbrush.wobble",
        Rc::new(|t| {
            let on = has_route(t, "hue", None);
            let rs = with_route(&routes(&t.brush), "hue", if on { None } else { Some(json!({"from": "random", "amount": 0.1})) });
            let rs = with_route(&rs, "lightness", if on { None } else { Some(json!({"from": "random", "amount": 0.25})) });
            t.set_brush_fields(&[("dynamics", json!(rs))]);
            None
        }),
        Some(Rc::new(move |t| has_route(t, "hue", None))),
    );
    cmd(
        "pixelbrush.wet",
        Rc::new(|t| {
            let on = t.brush.get("wet").and_then(Value::as_f64).unwrap_or(0.0) > 0.0;
            t.set_brush_fields(&[("wet", json!(if on { 0.0 } else { 0.7 }))]);
            None
        }),
        Some(Rc::new(|t| t.brush.get("wet").and_then(Value::as_f64).unwrap_or(0.0) > 0.0)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_route_is_added_changed_and_taken_away_by_its_target() {
        let none: Vec<Value> = vec![];
        let on = with_route(&none, "size", Some(json!({"from": "pressure"})));
        assert_eq!(on.len(), 1);
        assert_eq!(on[0]["amount"], json!(0.7));
        assert_eq!(on[0]["invert"], json!(false));
        let changed = with_route(&on, "size", Some(json!({"amount": 0.2})));
        assert_eq!(changed[0]["amount"], json!(0.2));
        assert_eq!(changed[0]["from"], json!("pressure"));
        assert!(with_route(&changed, "size", None).is_empty());
        assert!(with_route(&none, "size", Some(json!({"amount": 0.3}))).is_empty(), "no source means no route");
    }

    #[test]
    fn the_feels_step_round_and_are_known_by_their_curve() {
        assert_eq!(next_feel(None), 1);
        assert_eq!(feel_of(Some(&feel_curve(2))), Some(2));
        assert_eq!(feel_of(Some(&feel_curve(4))), Some(4));
        assert_eq!(next_feel(Some(&feel_curve(4))), 0);
        assert_eq!(feel_of(Some(&json!([[0.0, 0.0], [0.5, 0.9], [1.0, 1.0]]))), None);
    }

    #[test]
    fn paint_modes_step_round_the_brush_list() {
        assert_eq!(next_blend("normal"), "multiply");
        assert_eq!(next_blend("luminosity"), "normal");
        assert_eq!(next_blend("nonsense"), "multiply");
    }
}
