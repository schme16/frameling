//! Custom values on tiles (damage, solid, sound): the tileset lists the names and types, each tile holds its values
//! (`src/tiles/data.ts`, `coerceData` in `src/core/tileFormat.ts`). Plain functions on a tileset value.

use crate::jv::{list, num, s};
use serde_json::{json, Map, Value};

pub const DATA_TYPES: [(&str, &str); 4] = [("bool", "Yes or no"), ("int", "Whole number"), ("float", "Number with decimals"), ("string", "Text")];

/// The value a tile has when none is set.
pub fn data_default(ty: &str) -> Value {
    match ty {
        "bool" => Value::Bool(false),
        "string" => Value::String(String::new()),
        _ => json!(0),
    }
}

/// A number as JavaScript's `String(n)` writes the ones that come up here.
fn js_string(v: &Value) -> Option<String> {
    Some(match v {
        Value::Null => return None,
        Value::String(x) => x.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(x) => {
            let f = x.as_f64()?;
            if f.fract() == 0.0 && f.abs() < 1e21 { format!("{}", f as i64) } else { format!("{f}") }
        }
        other => other.to_string(),
    })
}

/// A value made to fit a type (a number typed into a whole-number value is rounded), or None when it can't be.
pub fn coerce_data(ty: &str, v: &Value) -> Option<Value> {
    match ty {
        "bool" => match v {
            Value::Bool(b) => Some(Value::Bool(*b)),
            Value::String(x) if x == "true" => Some(Value::Bool(true)),
            Value::String(x) if x == "false" => Some(Value::Bool(false)),
            Value::Number(x) if x.as_f64() == Some(1.0) => Some(Value::Bool(true)),
            Value::Number(x) if x.as_f64() == Some(0.0) => Some(Value::Bool(false)),
            _ => None,
        },
        "string" => js_string(v).map(Value::String),
        _ => {
            let n = match v {
                Value::Number(x) => x.as_f64()?,
                Value::String(x) if !x.trim().is_empty() => x.trim().parse::<f64>().ok()?,
                _ => return None,
            };
            if !n.is_finite() {
                return None;
            }
            Some(num(if ty == "int" { super::cells::js_round(n) } else { n }))
        }
    }
}

fn layers_mut(ts: &mut Value) -> Option<&mut Vec<Value>> {
    ts.get_mut("dataLayers").and_then(Value::as_array_mut)
}

fn find_layer<'a>(ts: &'a Value, name: &str) -> Option<&'a Value> {
    list(ts, "dataLayers").iter().find(|l| s(l, "name") == Some(name))
}

/// A tile's value for a name: its own, or the default for the type.
pub fn data_value(ts: &Value, tile: &Value, name: &str) -> Option<Value> {
    let layer = find_layer(ts, name)?;
    Some(tile.get("data").and_then(|d| d.get(name)).cloned().unwrap_or_else(|| data_default(s(layer, "type").unwrap_or("int"))))
}

/// Adds a named value to the tileset. Names are kept unique (a repeat gets a number). Returns the layer's name.
pub fn add_data_layer(ts: &mut Value, name: &str, ty: &str) -> String {
    let base = if name.trim().is_empty() { "value".to_string() } else { name.trim().to_string() };
    let mut nm = base.clone();
    let mut i = 2;
    while find_layer(ts, &nm).is_some() {
        nm = format!("{base} {i}");
        i += 1;
    }
    if ts.get("dataLayers").is_none() {
        ts["dataLayers"] = json!([]);
    }
    layers_mut(ts).expect("just made").push(json!({"name": nm, "type": ty}));
    nm
}

/// Renames a value on the tileset and on every tile that has it.
pub fn rename_data_layer(ts: &mut Value, from: &str, to: &str) -> bool {
    let n = to.trim();
    if find_layer(ts, from).is_none() || n.is_empty() || n == from || find_layer(ts, n).is_some() {
        return false;
    }
    if let Some(l) = layers_mut(ts).and_then(|ls| ls.iter_mut().find(|l| s(l, "name") == Some(from))) {
        l["name"] = json!(n);
    }
    if let Some(tiles) = ts.get_mut("tiles").and_then(Value::as_array_mut) {
        for t in tiles {
            if let Some(Value::Object(d)) = t.get_mut("data") {
                if d.contains_key(from) {
                    let moved: Map<String, Value> = std::mem::take(d).into_iter().map(|(k, v)| (if k == from { n.to_string() } else { k }, v)).collect();
                    *d = moved;
                }
            }
        }
    }
    true
}

/// Changes a value's type; each tile's value is converted, or dropped when it doesn't convert.
pub fn retype_data_layer(ts: &mut Value, name: &str, ty: &str) -> bool {
    let Some(l) = find_layer(ts, name) else { return false };
    if s(l, "type") == Some(ty) {
        return false;
    }
    if let Some(l) = layers_mut(ts).and_then(|ls| ls.iter_mut().find(|l| s(l, "name") == Some(name))) {
        l["type"] = json!(ty);
    }
    if let Some(tiles) = ts.get_mut("tiles").and_then(Value::as_array_mut) {
        for t in tiles {
            let Some(Value::Object(d)) = t.get_mut("data") else { continue };
            let Some(old) = d.get(name).cloned() else { continue };
            match coerce_data(ty, &old) {
                Some(v) => {
                    d.insert(name.to_string(), v);
                }
                None => {
                    d.shift_remove(name);
                }
            }
            if d.is_empty() {
                t.as_object_mut().expect("a tile").shift_remove("data");
            }
        }
    }
    true
}

/// Removes a value from the tileset and from every tile.
pub fn remove_data_layer(ts: &mut Value, name: &str) -> bool {
    let Some(i) = list(ts, "dataLayers").iter().position(|l| s(l, "name") == Some(name)) else { return false };
    let empty = {
        let ls = layers_mut(ts).expect("there are layers");
        ls.remove(i);
        ls.is_empty()
    };
    if empty {
        ts.as_object_mut().expect("a tileset").shift_remove("dataLayers");
    }
    if let Some(tiles) = ts.get_mut("tiles").and_then(Value::as_array_mut) {
        for t in tiles {
            if let Some(Value::Object(d)) = t.get_mut("data") {
                if d.shift_remove(name).is_some() && d.is_empty() {
                    t.as_object_mut().expect("a tile").shift_remove("data");
                }
            }
        }
    }
    true
}

/// Sets a tile's value in the tileset, as `setTileData` does. False when it doesn't fit the type.
pub fn set_tile_data(ts: &mut Value, tile_index: usize, name: &str, raw: &Value) -> bool {
    let Some(l) = find_layer(ts, name) else { return false };
    let Some(v) = coerce_data(s(l, "type").unwrap_or("int"), raw) else { return false };
    let Some(t) = ts.get_mut("tiles").and_then(|t| t.get_mut(tile_index)) else { return false };
    if !t.get("data").is_some_and(Value::is_object) {
        t["data"] = json!({});
    }
    t["data"][name] = v;
    true
}
