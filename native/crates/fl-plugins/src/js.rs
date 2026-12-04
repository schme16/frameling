//! The small JavaScript habits the plugin code relies on (`String.prototype.trim`, `slice` counted in UTF-16 units, `String(v)`), so a
//! plugin's words are cut and cleaned exactly as the Electron app cuts and cleans them.

use serde_json::{Map, Value};

/// JavaScript's white space, which is not quite Rust's: it takes the byte order mark and leaves out the next-line mark.
pub fn js_space(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

/// `s.trim()`.
pub fn trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// `s.slice(0, n)` with `n` counted in UTF-16 units. A letter that would be cut in half is left out.
pub fn slice(s: &str, n: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > n {
            break;
        }
        out.push(c);
    }
    out
}

/// `s.length`.
pub fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The `text(v, max)` helper the checks use: a string trimmed and cut, or "" for anything else.
pub fn text(v: Option<&Value>, max: usize) -> String {
    match v {
        Some(Value::String(s)) => slice(trim(s), max),
        _ => String::new(),
    }
}

/// `v.replace(/[\u0000-\u001f]/g, ' ')`.
pub fn blank_controls(s: &str) -> String {
    s.chars().map(|c| if (c as u32) < 0x20 { ' ' } else { c }).collect()
}

/// `txt(v, max)` of options.ts and runtime.ts's `cleanText`: control characters become spaces, then trimmed and cut.
pub fn clean_text(v: Option<&Value>, max: usize) -> String {
    match v {
        Some(Value::String(s)) => slice(trim(&blank_controls(s)), max),
        _ => String::new(),
    }
}

/// A plain object (not an array, not null).
pub fn obj(v: &Value) -> Option<&Map<String, Value>> {
    v.as_object()
}

/// A finite number.
pub fn fin(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// `Math.round`: halves go up.
pub fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The way JavaScript writes a number.
pub fn num_string(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        format!("{n}")
    }
}

/// `String(v)`, for the words in an error ("...asks for a permission Frameling doesn't know (\"x\")").
pub fn string_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => num_string(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { string_of(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// A number the way JSON.stringify writes it: a whole number has no `.0`.
pub fn num(n: f64) -> Value {
    fl_doc::jv::num(n)
}

/// A string made only of the characters `[A-Za-z0-9_-]`, 1 to 40 of them.
pub fn is_id(s: &str) -> bool {
    let n = s.chars().count();
    (1..=40).contains(&n) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `#rrggbb` or `#rrggbbaa`.
pub fn is_colour8(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() == 7 || b.len() == 9) && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// `#rrggbb`.
pub fn is_colour6(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 7 && b[0] == b'#' && b[1..].iter().all(u8::is_ascii_hexdigit)
}

/// JavaScript's idea of true: not undefined, null, false, 0, NaN or "".
pub fn js_truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}
