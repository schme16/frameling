//! Options a plugin's exporter shows in the Export dialog (number, choice, switch, text) and the values kept for them
//! (`src/plugins/options.ts`). The plugin only describes them; Frameling draws the controls and passes the checked values on.

use serde_json::{json, Map, Value};

use crate::js::{blank_controls, clean_text, fin, is_id, num, round, slice};

pub const MAX_OPTIONS: usize = 20;

/// The option list, cleaned. Unknown kinds and repeated ids are dropped. Each option is an object with `id`, `label`, `type`, `default`
/// and the fields of its type (`min` `max` `step`, `choices`, `maxLength`), and a `hint` when it has one.
pub fn sanitize_options(raw: Option<&Value>) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let Some(Value::Array(list)) = raw else { return out };
    for o in list {
        if out.len() >= MAX_OPTIONS {
            break;
        }
        let Some(m) = o.as_object() else { continue };
        let Some(id) = m.get("id").and_then(Value::as_str) else { continue };
        if !is_id(id) || out.iter().any(|x| x["id"] == id) {
            continue;
        }
        let label = clean_text(m.get("label"), 60);
        let label = if label.is_empty() { id.to_string() } else { label };
        let hint = clean_text(m.get("hint"), 200);
        let mut base = Map::new();
        base.insert("id".into(), json!(id));
        base.insert("label".into(), json!(label));
        if !hint.is_empty() {
            base.insert("hint".into(), json!(hint));
        }
        let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
        match kind {
            "number" => {
                let min = fin(m.get("min")).unwrap_or(0.0);
                let max = match fin(m.get("max")) {
                    Some(x) if x >= min => x,
                    _ => min.max(100.0),
                };
                let step = match fin(m.get("step")) {
                    Some(s) if s > 0.0 => s,
                    _ => 1.0,
                };
                let def = max.min(min.max(fin(m.get("default")).unwrap_or(min)));
                base.insert("type".into(), json!("number"));
                base.insert("min".into(), num(min));
                base.insert("max".into(), num(max));
                base.insert("step".into(), num(step));
                base.insert("default".into(), num(def));
            }
            "choice" => {
                let mut choices: Vec<Value> = Vec::new();
                if let Some(Value::Array(cs)) = m.get("choices") {
                    for c in cs.iter().take(50) {
                        match c {
                            Value::String(s) => choices.push(json!({ "value": slice(s, 80), "label": slice(s, 80) })),
                            Value::Object(co) => {
                                if let Some(Value::String(v)) = co.get("value") {
                                    // `c.label ?? c.value`: a missing or null label falls back to the value.
                                    let label_src = match co.get("label") {
                                        None | Some(Value::Null) => Some(Value::String(v.clone())),
                                        Some(x) => Some(x.clone()),
                                    };
                                    let l = clean_text(label_src.as_ref(), 80);
                                    let l = if l.is_empty() { slice(v, 80) } else { l };
                                    choices.push(json!({ "value": slice(v, 80), "label": l }));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                if choices.is_empty() {
                    continue;
                }
                let def = match m.get("default") {
                    Some(Value::String(d)) if choices.iter().any(|c| c["value"] == d.as_str()) => d.clone(),
                    _ => choices[0]["value"].as_str().unwrap_or("").to_string(),
                };
                base.insert("type".into(), json!("choice"));
                base.insert("choices".into(), Value::Array(choices));
                base.insert("default".into(), json!(def));
            }
            "switch" => {
                base.insert("type".into(), json!("switch"));
                base.insert("default".into(), json!(crate::js_truthy(m.get("default"))));
            }
            "text" => {
                let max_length = match fin(m.get("maxLength")) {
                    Some(x) => round(x).clamp(1.0, 500.0),
                    None => 100.0,
                } as usize;
                base.insert("type".into(), json!("text"));
                base.insert("maxLength".into(), json!(max_length));
                base.insert("default".into(), json!(clean_text(m.get("default"), max_length)));
            }
            _ => continue,
        }
        out.push(Value::Object(base));
    }
    out
}

/// What each option starts at.
pub fn default_values(options: &[Value]) -> Value {
    let mut m = Map::new();
    for o in options {
        m.insert(o["id"].as_str().unwrap_or("").to_string(), o["default"].clone());
    }
    Value::Object(m)
}

/// `Number(n.toFixed(6))`.
fn fixed6(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap_or(x)
}

/// Checks values against the options: a wrong kind or out-of-range value falls back to the default, unknown ids are dropped.
pub fn clean_values(options: &[Value], raw: Option<&Value>) -> Value {
    let empty = Map::new();
    let src = raw.and_then(Value::as_object).unwrap_or(&empty);
    let mut out = Map::new();
    for o in options {
        let id = o["id"].as_str().unwrap_or("");
        let v = src.get(id);
        let val = match o["type"].as_str().unwrap_or("") {
            "number" => match fin(v) {
                None => o["default"].clone(),
                Some(x) => {
                    let (min, max, step) = (o["min"].as_f64().unwrap_or(0.0), o["max"].as_f64().unwrap_or(0.0), o["step"].as_f64().unwrap_or(1.0));
                    let snapped = min + round((max.min(min.max(x)) - min) / step) * step;
                    num(max.min(min.max(fixed6(snapped))))
                }
            },
            "choice" => match v {
                Some(Value::String(s)) if o["choices"].as_array().is_some_and(|cs| cs.iter().any(|c| c["value"] == s.as_str())) => json!(s),
                _ => o["default"].clone(),
            },
            "switch" => match v {
                Some(Value::Bool(b)) => json!(b),
                _ => o["default"].clone(),
            },
            "text" => match v {
                Some(Value::String(s)) => json!(slice(&blank_controls(s), o["maxLength"].as_u64().unwrap_or(100) as usize)),
                _ => o["default"].clone(),
            },
            _ => Value::Null,
        };
        out.insert(id.to_string(), val);
    }
    Value::Object(out)
}
