//! A plugin panel is described, never drawn by the plugin: a small tree of known parts (text, buttons, sliders...). This checks whatever
//! the plugin sent and keeps only what Frameling knows how to show (`src/plugins/ui-schema.ts`).

use serde_json::{json, Map, Value};

use crate::js::{is_colour6, num, num_string, slice};

const MAX_NODES: usize = 200;
const MAX_DEPTH: usize = 6;

fn txt(v: Option<&Value>, max: usize) -> String {
    match v {
        Some(Value::String(s)) => slice(s, max),
        Some(Value::Number(n)) => num_string(n.as_f64().unwrap_or(f64::NAN)),
        _ => String::new(),
    }
}

fn id_of(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if crate::js::is_id(s) => Some(s.clone()),
        _ => None,
    }
}

fn number(v: Option<&Value>, fallback: f64) -> f64 {
    crate::js::fin(v).unwrap_or(fallback)
}

/// The panel tree, cleaned. Unknown parts are dropped; a broken tree becomes an empty column.
pub fn sanitize_ui(raw: &Value) -> Value {
    let mut count = 0usize;
    match walk(raw, 0, &mut count) {
        None => json!({ "type": "column", "children": [] }),
        Some(root) => match root["type"].as_str() {
            Some("column") | Some("row") => root,
            _ => json!({ "type": "column", "children": [root] }),
        },
    }
}

fn walk(n: &Value, depth: usize, count: &mut usize) -> Option<Value> {
    let m = n.as_object()?;
    *count += 1;
    if *count > MAX_NODES {
        return None;
    }
    let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "column" | "row" => {
            if depth >= MAX_DEPTH {
                return None;
            }
            let children: Vec<Value> = match m.get("children") {
                Some(Value::Array(cs)) => cs.iter().filter_map(|c| walk(c, depth + 1, count)).collect(),
                _ => Vec::new(),
            };
            return Some(json!({ "type": kind, "children": children }));
        }
        "text" => {
            let mut o = Map::new();
            o.insert("type".into(), json!("text"));
            o.insert("text".into(), json!(txt(m.get("text"), 1000)));
            if let Some(s @ ("title" | "muted")) = m.get("style").and_then(Value::as_str) {
                o.insert("style".into(), json!(s));
            }
            return Some(Value::Object(o));
        }
        "divider" => return Some(json!({ "type": "divider" })),
        _ => {}
    }
    let id = id_of(m.get("id"))?;
    let label = txt(m.get("label"), 80);
    match kind {
        "button" => {
            let mut o = Map::new();
            o.insert("type".into(), json!("button"));
            o.insert("id".into(), json!(id));
            o.insert("label".into(), json!(if label.is_empty() { "Go".to_string() } else { label }));
            if crate::js_truthy(m.get("primary")) {
                o.insert("primary".into(), json!(true));
            }
            Some(Value::Object(o))
        }
        "checkbox" => Some(json!({ "type": "checkbox", "id": id, "label": label, "value": crate::js_truthy(m.get("value")) })),
        "slider" => {
            let min = number(m.get("min"), 0.0);
            let max = min.max(number(m.get("max"), 100.0));
            let step = number(m.get("step"), 1.0).max(0.0);
            let value = max.min(min.max(number(m.get("value"), min)));
            Some(json!({ "type": "slider", "id": id, "label": label, "min": num(min), "max": num(max), "step": num(step), "value": num(value) }))
        }
        "number" => {
            let mut o = Map::new();
            o.insert("type".into(), json!("number"));
            o.insert("id".into(), json!(id));
            o.insert("label".into(), json!(label));
            o.insert("value".into(), num(number(m.get("value"), 0.0)));
            for k in ["min", "max", "step"] {
                if let Some(Value::Number(x)) = m.get(k) {
                    // typeof is "number": a NaN or Infinity (null here) was not a number we can keep.
                    o.insert(k.into(), num(x.as_f64().unwrap_or(0.0)));
                }
            }
            Some(Value::Object(o))
        }
        "text-input" => Some(json!({ "type": "text-input", "id": id, "label": label, "value": txt(m.get("value"), 500) })),
        "select" => {
            let mut options: Vec<Value> = Vec::new();
            if let Some(Value::Array(os)) = m.get("options") {
                for o in os.iter().take(100) {
                    match o {
                        Value::Object(om) => {
                            let label_src = match om.get("label") {
                                None | Some(Value::Null) => om.get("value"),
                                x => x,
                            };
                            options.push(json!({ "value": txt(om.get("value"), 80), "label": txt(label_src, 80) }));
                        }
                        Value::String(s) => options.push(json!({ "value": slice(s, 80), "label": slice(s, 80) })),
                        _ => {}
                    }
                }
            }
            let value = txt(m.get("value"), 80);
            let value = if options.iter().any(|o| o["value"] == value.as_str()) { value } else { options.first().and_then(|o| o["value"].as_str()).unwrap_or("").to_string() };
            Some(json!({ "type": "select", "id": id, "label": label, "options": options, "value": value }))
        }
        "color" => {
            let v = match m.get("value") {
                Some(Value::String(s)) if is_colour6(s) => s.clone(),
                _ => "#000000".to_string(),
            };
            Some(json!({ "type": "color", "id": id, "label": label, "value": v }))
        }
        _ => None,
    }
}
