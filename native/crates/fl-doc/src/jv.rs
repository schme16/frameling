//! Small readers and builders on plain JSON values, the way the TypeScript reads a plain object: a missing number is
//! `NaN` (what `undefined` turns into in arithmetic), a missing key is simply not there, and a number is written the
//! way `JSON.stringify` writes it. Shared by the posing, camera and shape code.

use fl_format::load::js::n;
use serde_json::{Map, Value};

/// A number at `key`; `NaN` when it is missing or not a number (what `undefined` does in a sum).
pub fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// A number at `key`, or `d` when it is missing or not a number (`x ?? d`).
pub fn f_or(v: &Value, key: &str, d: f64) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(d)
}

/// A string at `key`.
pub fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// A string at `key`, or "" when it is missing.
pub fn s_or_empty<'a>(v: &'a Value, key: &str) -> &'a str {
    s(v, key).unwrap_or("")
}

/// A list at `key`, empty when it is missing.
pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// JavaScript truthiness of a value.
pub fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(x)) => x.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// Truthiness of the value at `key`.
pub fn has(v: &Value, key: &str) -> bool {
    truthy(v.get(key))
}

/// A number as the JSON `JSON.stringify` would write (whole numbers as integers, `NaN` and infinities as null).
pub fn num(x: f64) -> Value {
    n(x)
}

/// An object from pairs, in the order given.
pub fn obj(pairs: Vec<(&str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Value::Object(m)
}

/// `{ ...v, key: value }`: the object with one key set (added at the end when it is new).
pub fn with(v: &Value, key: &str, value: Value) -> Value {
    let mut out = v.clone();
    if let Value::Object(m) = &mut out {
        m.insert(key.to_string(), value);
    }
    out
}

/// A copy with `key` taken out (`delete copy[key]`).
pub fn without(v: &Value, key: &str) -> Value {
    let mut out = v.clone();
    if let Value::Object(m) = &mut out {
        m.shift_remove(key);
    }
    out
}

/// `{ x, y }`.
pub fn xy(x: f64, y: f64) -> Value {
    obj(vec![("x", num(x)), ("y", num(y))])
}

/// A matrix as a list of six numbers.
pub fn mat_value(m: &[f64; 6]) -> Value {
    Value::Array(m.iter().map(|&x| num(x)).collect())
}

/// Six numbers at `key` (a matrix), or None.
pub fn mat_of(v: Option<&Value>) -> Option<[f64; 6]> {
    let a = v?.as_array()?;
    if a.len() < 6 {
        return None;
    }
    let mut m = [0.0; 6];
    for (i, x) in a.iter().take(6).enumerate() {
        m[i] = x.as_f64().unwrap_or(f64::NAN);
    }
    Some(m)
}

/// `Number.prototype.toFixed(digits)`, exactly: the digits come from the number's exact decimal expansion and a half
/// rounds up (Rust's own formatting rounds a tie to even).
pub fn to_fixed(x: f64, digits: usize) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.abs() >= 1e21 || x.is_infinite() {
        return fl_geom::js::num_to_string(x);
    }
    let neg = x < 0.0;
    let exact = format!("{:.*}", digits + 30, x.abs());
    let (whole, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digs: Vec<u8> = whole.bytes().chain(frac.bytes().take(digits)).map(|b| b - b'0').collect();
    let next = frac.as_bytes().get(digits).map_or(0, |b| b - b'0');
    if next >= 5 {
        let mut i = digs.len();
        loop {
            if i == 0 {
                digs.insert(0, 1);
                break;
            }
            i -= 1;
            if digs[i] == 9 {
                digs[i] = 0;
            } else {
                digs[i] += 1;
                break;
            }
        }
    }
    let text: String = digs.iter().map(|d| (b'0' + d) as char).collect();
    let cut = text.len() - digits;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&text[..cut]);
    if digits > 0 {
        out.push('.');
        out.push_str(&text[cut..]);
    }
    out
}

/// `a + (b - a) * t`.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
