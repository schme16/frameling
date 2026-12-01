//! The pixel brush's parts (`src/brushes/pixelParts.ts`): what is changed from how a saved pixel brush came, part by part, the way
//! `fl_doc::brush_library::parts_of` does it for the vector Brush. A pixel brush is a dab brush (its tip is Round, Square or Picture),
//! a soft paint tool, or a chalk and charcoal stick. Held to `goldens/pixelrest/parts.json.gz`.

use fl_dab::spec::DabBrush;
use fl_doc::brush_library::Parts;
use serde_json::Value;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn pic_eq(a: &Value, b: &Value) -> bool {
    let key = |p: &Value| (p.get("w").cloned(), p.get("h").cloned(), p.get("keep").and_then(Value::as_bool).unwrap_or(false), p.get("soft").and_then(Value::as_bool).unwrap_or(false), p.get("cells").cloned(), p.get("colours").cloned());
    key(a) == key(b)
}

fn null_or_missing(v: Option<&Value>) -> bool {
    v.is_none_or(Value::is_null)
}

/// Two dab brushes that make the same marks (`sameDab`): numbers within a hair, the picture only counting when a picture tip uses it.
pub fn same_dab(a: &Value, b: &Value) -> bool {
    let (x, y) = (DabBrush::clean(a), DabBrush::clean(b));
    let tip = |v: &Value| v.get("tip").and_then(Value::as_str).unwrap_or("round").to_string();
    let (ta, tb) = (tip(a), tip(b));
    let pic = (ta != "picture" && tb != "picture") || (null_or_missing(a.get("picture")) && null_or_missing(b.get("picture"))) || matches!((a.get("picture"), b.get("picture")), (Some(p), Some(q)) if p.is_object() && q.is_object() && pic_eq(p, q));
    x.tip == y.tip
        && pic
        && close(x.size, y.size)
        && close(x.hardness, y.hardness)
        && close(x.angle, y.angle)
        && close(x.roundness, y.roundness)
        && x.follow == y.follow
        && close(x.spacing, y.spacing)
        && close(x.scatter, y.scatter)
        && close(x.size_jitter, y.size_jitter)
        && close(x.angle_jitter, y.angle_jitter)
        && close(x.flow, y.flow)
        && close(x.opacity, y.opacity)
        && x.aliased == y.aliased
        && x.sharp == y.sharp
        && fl_dab::dynamics::same_routes(&x.dynamics, &y.dynamics)
        && close(x.fade_length, y.fade_length)
        && x.grain == y.grain
        && x.dual == y.dual
        && close(x.wet, y.wet)
        && x.blend == y.blend
        && x.taper == y.taper
}

/// Two pixel brushes that are the same (`sameSpec`).
pub fn same_spec(a: &Value, b: &Value) -> bool {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(String::from);
    let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    match (s(a, "kind").as_deref(), s(b, "kind").as_deref()) {
        (Some("dab"), Some("dab")) => same_dab(&a["dab"], &b["dab"]),
        (Some("soft"), Some("soft")) => s(a, "tool") == s(b, "tool") && n(a, "size") == n(b, "size") && close(n(a, "hardness"), n(b, "hardness")) && close(n(a, "flow"), n(b, "flow")),
        (Some("dry"), Some("dry")) => {
            let (pa, pb) = (s(a, "paper"), s(b, "paper"));
            s(a, "medium") == s(b, "medium") && (pa.is_none() || pb.is_none() || pa == pb) && n(a, "size") == n(b, "size") && close(n(a, "hardness"), n(b, "hardness")) && close(n(a, "press"), n(b, "press"))
        }
        _ => false,
    }
}

/// The tool a pixel brush is drawn with: the Pixel brush for a dab, the soft tool's own for soft paint, Chalk and charcoal for a stick.
pub fn spec_tool(spec: &Value) -> String {
    match spec.get("kind").and_then(Value::as_str) {
        Some("soft") => spec.get("tool").and_then(Value::as_str).unwrap_or("airbrush").to_string(),
        Some("dry") => "charcoal".to_string(),
        _ => crate::app::draw::dab::TOOL_ID.to_string(),
    }
}

fn dab_of(spec: &Value) -> &Value {
    spec.get("dab").unwrap_or(&Value::Null)
}

fn paper_of(d: &Value) -> Option<&str> {
    d.get("grain")?.get("paper")?.as_str()
}

/// The same dab with its tip and paper as another one's, for telling what else changed.
fn without_tip_and_paper(d: &Value, as_: &Value) -> Value {
    let mut out = d.clone();
    for k in ["tip", "picture"] {
        match as_.get(k) {
            Some(v) => out[k] = v.clone(),
            None => {
                if let Some(o) = out.as_object_mut() {
                    o.shift_remove(k);
                }
            }
        }
    }
    if let Some(g) = out.get_mut("grain").and_then(Value::as_object_mut) {
        match paper_of(as_) {
            Some(p) => g.insert("paper".into(), Value::String(p.into())),
            None => g.shift_remove("paper"),
        };
    }
    out
}

fn tip_differs(was: &Value, live: &Value) -> bool {
    let t = |v: &Value| v.get("tip").and_then(Value::as_str).unwrap_or("round").to_string();
    if t(was) != t(live) {
        return true;
    }
    // The picture is only compared when a picture tip is in use.
    if t(was) != "picture" {
        return false;
    }
    !same_dab(&serde_json::json!({"tip": "picture", "picture": was["picture"]}), &serde_json::json!({"tip": "picture", "picture": live["picture"]}))
}

/// Which parts of `live` differ from `was`, the pixel brush as it came. Nothing can be said without a saved brush of the same kind.
pub fn pixel_parts_of(was: Option<&Value>, live: Option<&Value>) -> Parts {
    let (Some(was), Some(live)) = (was, live) else { return Parts::default() };
    let kind = |v: &Value| v.get("kind").and_then(Value::as_str).unwrap_or("").to_string();
    if kind(was) != kind(live) {
        return Parts::default();
    }
    match kind(was).as_str() {
        "dab" => {
            let (w, l) = (dab_of(was), dab_of(live));
            let tip = tip_differs(w, l);
            let had = |d: &Value| d.get("grain").is_some_and(|g| !g.is_null());
            let paper = (had(w) || had(l)) && paper_of(w) != paper_of(l);
            let other = !same_dab(&without_tip_and_paper(l, w), w);
            Parts { changed: tip || paper || other, tip, stick: false, other, paper }
        }
        "dry" => {
            let stick = was.get("medium") != live.get("medium");
            let mut l2 = live.clone();
            l2["medium"] = was["medium"].clone();
            let other = !same_spec(&l2, was);
            Parts { changed: stick || other, tip: false, stick, other, paper: false }
        }
        _ => {
            let other = !same_spec(live, was);
            Parts { changed: other, tip: false, stick: false, other, paper: false }
        }
    }
}

/// The pixel brush with its tip (Round, Square or Picture, and the picture) put back as it came. Only a dab brush has one.
pub fn with_pixel_tip_of(live: &Value, was: &Value) -> Value {
    if live["kind"] != "dab" || was["kind"] != "dab" {
        return live.clone();
    }
    let mut out = live.clone();
    for k in ["tip", "picture"] {
        match was["dab"].get(k) {
            Some(v) => out["dab"][k] = v.clone(),
            None => {
                if let Some(o) = out["dab"].as_object_mut() {
                    o.shift_remove(k);
                }
            }
        }
    }
    out
}

/// The pixel brush with its stick put back as it came. Only chalk and charcoal has one.
pub fn with_pixel_stick_of(live: &Value, was: &Value) -> Value {
    if live["kind"] != "dry" || was["kind"] != "dry" {
        return live.clone();
    }
    let mut out = live.clone();
    out["medium"] = was["medium"].clone();
    out
}

/// The pixel brush with only its own paper put back as it came (its grain's paper). Only a dab brush with a grain has one.
pub fn with_pixel_paper_of(live: &Value, was: &Value) -> Value {
    if live["kind"] != "dab" || was["kind"] != "dab" || live["dab"].get("grain").is_none_or(Value::is_null) {
        return live.clone();
    }
    let mut out = live.clone();
    if let Some(g) = out["dab"]["grain"].as_object_mut() {
        match paper_of(&was["dab"]) {
            Some(p) => g.insert("paper".into(), Value::String(p.into())),
            None => g.shift_remove("paper"),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn golden() -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/pixelrest/parts.json.gz");
        let mut s = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).expect("the golden is there")).read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn flags(p: &Parts) -> Value {
        serde_json::json!({"changed": p.changed, "tip": p.tip, "stick": p.stick, "other": p.other, "paper": p.paper})
    }

    #[test]
    fn what_changed_and_what_goes_back_is_what_today_says() {
        let g = golden();
        let cases = g["cases"].as_array().unwrap();
        assert!(cases.len() > 20);
        for (i, c) in cases.iter().enumerate() {
            let live = (!c["live"].is_null()).then(|| &c["live"]);
            assert_eq!(flags(&pixel_parts_of(Some(&c["was"]), live)), c["parts"], "case {i}");
            let Some(live) = live else { continue };
            for (k, got) in [("tip", with_pixel_tip_of(live, &c["was"])), ("stick", with_pixel_stick_of(live, &c["was"])), ("paper", with_pixel_paper_of(live, &c["was"]))] {
                assert!(same_spec(&got, &c[k]) || got == c[k], "case {i} {k}");
            }
        }
    }
}
