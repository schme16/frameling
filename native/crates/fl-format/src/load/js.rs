//! Small helpers that behave the way JavaScript does, so the readers can be ported line for line.

use serde_json::{Map, Number, Value};
use std::sync::atomic::{AtomicU64, Ordering};

pub type Obj = Map<String, Value>;

/// A JS number as a JSON value: whole numbers become integers (what the typed model wants), the rest stay floats,
/// and anything that is not finite is `null` (what `JSON.stringify` writes).
pub fn n(v: f64) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    if v == v.trunc() && v.abs() < 9.0e15 {
        return Value::from(v as i64);
    }
    Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

/// `Number.isFinite(v)` on a value that may be anything: the number, or None.
pub fn fin(v: Option<&Value>) -> Option<f64> {
    match v {
        Some(Value::Number(x)) => x.as_f64().filter(|f| f.is_finite()),
        _ => None,
    }
}

/// `typeof v === 'number' && Number.isFinite(v) ? v : d`
pub fn num(v: Option<&Value>, d: f64) -> f64 {
    fin(v).unwrap_or(d)
}

pub fn string(v: Option<&Value>) -> Option<&str> {
    match v {
        Some(Value::String(s)) => Some(s.as_str()),
        _ => None,
    }
}

/// `typeof v === 'string' ? v : d`
pub fn str_or(v: Option<&Value>, d: &str) -> String {
    string(v).unwrap_or(d).to_string()
}

pub fn bool_or(v: Option<&Value>, d: bool) -> bool {
    match v {
        Some(Value::Bool(b)) => *b,
        _ => d,
    }
}

pub fn is_true(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(true)))
}

pub fn is_false(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(false)))
}

pub fn obj(v: Option<&Value>) -> Option<&Obj> {
    match v {
        Some(Value::Object(o)) => Some(o),
        _ => None,
    }
}

pub fn arr(v: Option<&Value>) -> Option<&Vec<Value>> {
    match v {
        Some(Value::Array(a)) => Some(a),
        _ => None,
    }
}

/// `Math.round`: halves go up, and the sign of zero does not matter here.
pub fn round(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4503599627370496.0 {
        return x;
    }
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

pub fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    hi.min(lo.max(v))
}

/// `Number.isInteger`
pub fn is_int(v: f64) -> bool {
    v.is_finite() && v == v.trunc()
}

/// A JS number as text (`String(1e21)` is `1e+21`).
pub fn num_str(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    ryu_js::Buffer::new().format_finite(x).to_string()
}

// ---------------------------------------------------------------- strings (UTF-16 lengths, JS whitespace)

/// The characters `\s` and `String.prototype.trim` treat as white space.
pub fn is_ws(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_ws)
}

/// `s.replace(/\s+/g, ' ')`
pub fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for c in s.chars() {
        if is_ws(c) {
            if !in_ws {
                out.push(' ');
            }
            in_ws = true;
        } else {
            out.push(c);
            in_ws = false;
        }
    }
    out
}

/// `s.slice(0, n)` counting UTF-16 units. A cut through a surrogate pair drops the half (Rust strings cannot hold it).
pub fn slice(s: &str, n: usize) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for c in s.chars() {
        let w = c.len_utf16();
        if units + w > n {
            break;
        }
        units += w;
        out.push(c);
    }
    out
}

pub fn utf16_len(s: &str) -> usize {
    s.chars().map(|c| c.len_utf16()).sum()
}

// ---------------------------------------------------------------- coercions

/// `Number(v)`
pub fn to_number(v: &Value) -> f64 {
    match v {
        Value::Number(x) => x.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => *b as u8 as f64,
        Value::Null => 0.0,
        Value::String(s) => str_to_number(s),
        Value::Array(a) => match a.len() {
            0 => 0.0,
            1 => to_number(&a[0]),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

fn str_to_number(s: &str) -> f64 {
    let t = trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix = |p: &str, r: u32| -> Option<f64> { t.strip_prefix(p).filter(|d| !d.is_empty()).map(|d| u64::from_str_radix(d, r).map(|v| v as f64).unwrap_or(f64::NAN)) };
    for (p, r) in [("0x", 16), ("0X", 16), ("0b", 2), ("0B", 2), ("0o", 8), ("0O", 8)] {
        if let Some(v) = radix(p, r) {
            return v;
        }
    }
    if !t.chars().all(|c| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E')) {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `String(v)` for a value that is not undefined
pub fn to_js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(x) => num_str(x.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { to_js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

// ---------------------------------------------------------------- random ids

static STATE: AtomicU64 = AtomicU64::new(0);

fn next_u64() -> u64 {
    let mut s = STATE.load(Ordering::Relaxed);
    if s == 0 {
        s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(88172645463325252) | 1;
    }
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    STATE.store(s, Ordering::Relaxed);
    s
}

/// `Math.random().toString(36).slice(2, 2 + len)`: `len` base 36 digits.
pub fn rand36(len: usize) -> String {
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    (0..len).map(|_| D[(next_u64() >> 11) as usize % 36] as char).collect()
}

/// `Date.now().toString(36)`
pub fn now36() -> String {
    let mut ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    if ms == 0 {
        return "0".into();
    }
    const D: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while ms > 0 {
        out.push(D[(ms % 36) as usize]);
        ms /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Every number in the tree as JS would hold it (a double): whole ones become integers, big ones lose their extra digits.
pub fn normalise_numbers(v: &mut Value) {
    match v {
        Value::Number(x) => {
            if let Some(f) = x.as_f64() {
                *v = n(f);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(normalise_numbers),
        Value::Object(o) => o.values_mut().for_each(normalise_numbers),
        _ => {}
    }
}

/// An object from key and value pairs.
pub fn make(pairs: Vec<(&str, Value)>) -> Obj {
    let mut o = Obj::new();
    for (k, v) in pairs {
        o.insert(k.to_string(), v);
    }
    o
}
