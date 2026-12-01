//! What a drawing remembers about exporting (`src/export/saved.ts`): a few named ways out ("the sprite sheet", "the web video"). Plain
//! maths on `doc.exports`, `{ last: { settings, way? }, ways: [{ id, name, settings }] }`.

use serde_json::{json, Map, Value};

/// A drawing keeps this many named ways.
pub const MAX_WAYS: usize = 12;
pub const MAX_WAY_NAME: usize = 40;

fn plain(raw: &Map<String, Value>, depth: u32) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in raw {
        match v {
            Value::String(_) | Value::Bool(_) | Value::Null => {
                out.insert(k.clone(), v.clone());
            }
            Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => {
                out.insert(k.clone(), v.clone());
            }
            Value::Object(m) if depth < 3 => {
                out.insert(k.clone(), Value::Object(plain(m, depth + 1)));
            }
            _ => {}
        }
    }
    out
}

/// Export settings as they are saved. Whether the loop was set by hand is not remembered: a clip sets it again.
pub fn plain_settings(settings: &Value) -> Value {
    let mut m = settings.as_object().map(|m| plain(m, 0)).unwrap_or_default();
    m.shift_remove("loopTouched");
    Value::Object(m)
}

fn stable(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(stable).collect::<Vec<_>>().join(",")),
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            format!("{{{}}}", keys.iter().map(|k| format!("{}:{}", serde_json::to_string(k).unwrap_or_default(), stable(&m[*k]))).collect::<Vec<_>>().join(","))
        }
        other => other.to_string(),
    }
}

/// The same settings give the same text, whatever order their keys came in.
pub fn same_settings(a: &Value, b: &Value) -> bool {
    stable(a) == stable(b)
}

pub fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_WAY_NAME).collect::<String>().trim().to_string()
}

/// The ways of a drawing's `exports`.
pub fn ways_of(exports: Option<&Value>) -> Vec<Value> {
    exports.and_then(|e| e.get("ways")).and_then(Value::as_array).cloned().unwrap_or_default()
}

/// A way that already has this name (the same name in other letters counts).
pub fn way_named<'a>(ways: &'a [Value], name: &str) -> Option<&'a Value> {
    let n = clean_name(name).to_lowercase();
    ways.iter().find(|w| w.get("name").and_then(Value::as_str).is_some_and(|x| x.to_lowercase() == n))
}

/// Saves the settings as a way. The same name replaces that way's settings; a new name adds one. None when the name is empty or the list is
/// full. Returns the new `exports`.
pub fn with_way(cur: Option<&Value>, name: &str, settings: &Value, new_id: &str) -> Option<Value> {
    let clean = clean_name(name);
    if clean.is_empty() {
        return None;
    }
    let ways = ways_of(cur);
    let plain_now = plain_settings(settings);
    let old = way_named(&ways, &clean).cloned();
    if old.is_none() && ways.len() >= MAX_WAYS {
        return None;
    }
    let id = old.as_ref().and_then(|o| o.get("id")).and_then(Value::as_str).unwrap_or(new_id).to_string();
    let way_name = old.as_ref().and_then(|o| o.get("name")).and_then(Value::as_str).unwrap_or(&clean).to_string();
    let way = json!({"id": id, "name": way_name, "settings": plain_now});
    let next: Vec<Value> = if old.is_some() { ways.iter().map(|w| if w.get("id") == way.get("id") { way.clone() } else { w.clone() }).collect() } else { ways.iter().cloned().chain([way.clone()]).collect() };
    let mut out = cur.and_then(Value::as_object).cloned().unwrap_or_default();
    out.insert("ways".into(), Value::Array(next));
    out.insert("last".into(), json!({"settings": plain_now, "way": id}));
    Some(Value::Object(out))
}

/// Takes a way away. What was last exported stays, no longer marked as that way. None when nothing is left to remember.
pub fn without_way(cur: Option<&Value>, id: &str) -> Option<Value> {
    let cur = cur?;
    let ways = ways_of(Some(cur));
    if !ways.iter().any(|w| w.get("id").and_then(Value::as_str) == Some(id)) {
        return Some(cur.clone());
    }
    let left: Vec<Value> = ways.into_iter().filter(|w| w.get("id").and_then(Value::as_str) != Some(id)).collect();
    let mut next = cur.as_object().cloned().unwrap_or_default();
    if left.is_empty() {
        next.shift_remove("ways");
    } else {
        next.insert("ways".into(), Value::Array(left));
    }
    if next.get("last").and_then(|l| l.get("way")).and_then(Value::as_str) == Some(id) {
        let settings = next["last"]["settings"].clone();
        next.insert("last".into(), json!({"settings": settings}));
    }
    if next.contains_key("last") || next.contains_key("ways") { Some(Value::Object(next)) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_is_saved_updated_and_forgotten() {
        let a = json!({"format": "gif", "scale": 2, "loopTouched": true});
        let ex = with_way(None, "  The   web gif ", &a, "w1").unwrap();
        assert_eq!(ex["ways"][0]["name"], "The web gif");
        assert!(ex["ways"][0]["settings"].get("loopTouched").is_none());
        assert_eq!(ex["last"]["way"], "w1");
        // The same name in other letters updates that way rather than adding one.
        let ex2 = with_way(Some(&ex), "the WEB gif", &json!({"format": "gif", "scale": 4}), "w2").unwrap();
        assert_eq!(ex2["ways"].as_array().unwrap().len(), 1);
        assert_eq!(ex2["ways"][0]["id"], "w1");
        assert_eq!(ex2["ways"][0]["settings"]["scale"], 4);
        let gone = without_way(Some(&ex2), "w1").unwrap();
        assert!(gone.get("ways").is_none());
        assert!(gone["last"].get("way").is_none());
    }

    #[test]
    fn the_list_has_a_limit_and_names_cannot_be_empty() {
        let mut ex: Option<Value> = None;
        for i in 0..MAX_WAYS {
            ex = with_way(ex.as_ref(), &format!("way {i}"), &json!({"format": "png"}), &format!("w{i}"));
        }
        assert!(with_way(ex.as_ref(), "one too many", &json!({"format": "png"}), "x").is_none());
        assert!(with_way(None, "   ", &json!({"format": "png"}), "x").is_none());
        assert!(same_settings(&json!({"a": 1, "b": 2}), &json!({"b": 2, "a": 1})));
    }
}
