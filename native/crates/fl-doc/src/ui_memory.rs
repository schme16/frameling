//! What the app remembers between launches out of the shared UI state (`src/core/uiMemory.ts`): the brush, the stroke and fill colours, how
//! playback loops and the onion skin. The rest of the UI is where you are right now and is never kept. Reading checks every field, so an old,
//! damaged or hand-edited file falls back to the starting value for that one field and keeps the rest.

use crate::store::{OnionSettings, UiState};
use fl_format::types::BrushSettings;
use serde_json::{json, Map, Value};

/// The most onion frames either side the header offers.
pub const MAX_ONION_FRAMES: f64 = 8.0;

fn onion_json(o: &OnionSettings) -> Value {
    let mut m = Map::new();
    m.insert("enabled".into(), json!(o.enabled));
    m.insert("before".into(), json!(o.before));
    m.insert("after".into(), json!(o.after));
    m.insert("opacity".into(), json!(o.opacity));
    m.insert("beforeColor".into(), json!(o.before_color));
    m.insert("afterColor".into(), json!(o.after_color));
    m.insert("tint".into(), json!(o.tint));
    if let Some(v) = o.keys_only {
        m.insert("keysOnly".into(), json!(v));
    }
    if let Some(v) = o.boards {
        m.insert("boards".into(), json!(v));
    }
    if let Some(v) = o.across_clips {
        m.insert("acrossClips".into(), json!(v));
    }
    Value::Object(m)
}

/// `rememberedOf`: the kept fields of the UI, as the JSON that is saved.
pub fn remembered_of(ui: &UiState) -> Value {
    json!({
        "color": ui.color,
        "fillColor": ui.fill_color,
        "strokeOn": ui.stroke_on,
        "brush": serde_json::to_value(&ui.brush).unwrap_or(Value::Null),
        "loopPlayback": ui.loop_playback,
        "pingPong": ui.ping_pong == Some(true),
        "onion": onion_json(&ui.onion),
    })
}

fn is_hex(v: &Value) -> bool {
    let Some(s) = v.as_str().and_then(|s| s.strip_prefix('#')) else { return false };
    matches!(s.len(), 3 | 4 | 6 | 8) && s.chars().all(|c| c.is_ascii_hexdigit())
}

fn num(v: Option<&Value>, lo: f64, hi: f64) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite()).map(|n| n.clamp(lo, hi))
}

/// A brush with the fields of `raw` that are the right shape (numbers held to their range) and the rest from `base`.
pub fn brush_from(raw: &Value, base: &BrushSettings) -> Option<Value> {
    let r = raw.as_object()?;
    let mut out = serde_json::to_value(base).ok()?;
    let o = out.as_object_mut()?;
    for (k, lo, hi) in [("size", 1.0, crate::tool_options::TYPED_MAX), ("thinning", -1.0, 1.0), ("smoothing", 0.0, 1.0), ("streamline", 0.0, 1.0), ("taperStart", 0.0, 400.0), ("taperEnd", 0.0, 400.0)] {
        if let Some(n) = num(r.get(k), lo, hi) {
            o.insert(k.into(), json!(n));
        }
    }
    for k in ["capStart", "capEnd"] {
        if let Some(b) = r.get(k).and_then(Value::as_bool) {
            o.insert(k.into(), json!(b));
        }
    }
    // A tip is kept when it reads as one; a brush saved before tips existed has none, so it keeps the one in use.
    if let Some(t) = r.get("tip") {
        match fl_geom::tip::read_tip(t).and_then(|t| serde_json::to_value(t).ok()) {
            Some(t) => {
                o.insert("tip".into(), t);
            }
            None => {
                o.remove("tip");
            }
        }
    }
    Some(out)
}

fn onion_from(raw: &Value, base: &OnionSettings) -> Option<Value> {
    let r = raw.as_object()?;
    let mut out = onion_json(base);
    let o = out.as_object_mut()?;
    if let Some(b) = r.get("enabled").and_then(Value::as_bool) {
        o.insert("enabled".into(), json!(b));
    }
    for (k, lo, hi, round) in [("before", 0.0, MAX_ONION_FRAMES, true), ("after", 0.0, MAX_ONION_FRAMES, true), ("opacity", 0.0, 1.0, false)] {
        if let Some(n) = num(r.get(k), lo, hi) {
            o.insert(k.into(), json!(if round { (n + 0.5).floor() } else { n }));
        }
    }
    for k in ["beforeColor", "afterColor"] {
        if let Some(c) = r.get(k).filter(|c| is_hex(c)) {
            o.insert(k.into(), c.clone());
        }
    }
    for k in ["tint", "keysOnly", "boards"] {
        if let Some(b) = r.get(k).and_then(Value::as_bool) {
            o.insert(k.into(), json!(b));
        }
    }
    Some(out)
}

/// `readRemembered`: what a saved value says, as far as it can be trusted. Only the fields that read right are in the result.
pub fn read_remembered(raw: &Value, base: &UiState) -> Value {
    let mut out = Map::new();
    let Some(r) = raw.as_object() else { return Value::Object(out) };
    if r.get("color").is_some_and(is_hex) {
        out.insert("color".into(), r["color"].clone());
    }
    if r.get("fillColor").is_some_and(|c| c.is_null() || is_hex(c)) {
        out.insert("fillColor".into(), r["fillColor"].clone());
    }
    for k in ["strokeOn", "loopPlayback", "pingPong"] {
        if let Some(b) = r.get(k).and_then(Value::as_bool) {
            out.insert(k.into(), json!(b));
        }
    }
    if let Some(b) = r.get("brush").and_then(|b| brush_from(b, &base.brush)) {
        out.insert("brush".into(), b);
    }
    if let Some(o) = r.get("onion").and_then(|o| onion_from(o, &base.onion)) {
        out.insert("onion".into(), o);
    }
    Value::Object(out)
}

/// `applyRemembered`: the UI with the remembered values put in. `keep_onion_on` false starts with the onion skin off whatever was saved.
pub fn apply_remembered(ui: &mut UiState, saved: &Value, keep_onion_on: bool) {
    if let Some(c) = saved.get("color").and_then(Value::as_str) {
        ui.color = c.to_string();
    }
    if let Some(c) = saved.get("fillColor") {
        ui.fill_color = c.as_str().map(String::from);
    }
    if let Some(b) = saved.get("strokeOn").and_then(Value::as_bool) {
        ui.stroke_on = b;
    }
    if let Some(b) = saved.get("brush").and_then(|b| serde_json::from_value::<BrushSettings>(b.clone()).ok()) {
        ui.brush = b;
    }
    if let Some(b) = saved.get("loopPlayback").and_then(Value::as_bool) {
        ui.loop_playback = b;
    }
    if let Some(b) = saved.get("pingPong").and_then(Value::as_bool) {
        ui.ping_pong = Some(b);
    }
    if let Some(o) = saved.get("onion").and_then(Value::as_object) {
        let s = |k: &str, d: &str| o.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
        let f = |k: &str, d: f64| o.get(k).and_then(Value::as_f64).unwrap_or(d);
        let enabled = o.get("enabled").and_then(Value::as_bool).unwrap_or(false);
        ui.onion = OnionSettings {
            enabled: keep_onion_on && enabled,
            before: f("before", 2.0),
            after: f("after", 1.0),
            opacity: f("opacity", 0.35),
            before_color: s("beforeColor", "#ff6f91"),
            after_color: s("afterColor", "#4fd1a5"),
            tint: o.get("tint").and_then(Value::as_bool).unwrap_or(true),
            keys_only: o.get("keysOnly").and_then(Value::as_bool),
            boards: o.get("boards").and_then(Value::as_bool),
            across_clips: ui.onion.across_clips,
        };
    }
}
