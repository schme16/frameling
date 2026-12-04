//! Symbols and classic tweens, as pure functions on the plain document (`src/core/symbols.ts`, without the drawing
//! parts: posing is in `pose.rs`).
//!
//! - Instance maths: an instance's Transform2D to and from a matrix.
//! - Finding what a symbol holds right now (open for editing or not), and every list of layers in a document.
//! - Editing in place: `enter_symbol` and `exit_symbol` swap the open symbol's layers into `doc.layers`; `root_doc` puts
//!   everything back where it belongs (for saving, exporting and drawing the dimmed scene).
//! - Tweens: pairing instances between two keys, and the in-between of a position, turn, scale and tint.
//!
//! Left out: the commands that make a symbol out of drawn art (`makeSymbol`, `makePixelSymbol`, `makeFramesSymbol`,
//! `duplicateSymbol`), which need the pixel code and the store, and the symbol's picture of itself that
//! `shapeKinds` hands the renderer.

use std::borrow::Cow;
use std::collections::HashMap;

use serde_json::Value;

use crate::doc::uid;
use crate::jv::{self, f, f_or, list, num, obj, s, s_or_empty, with};
use crate::motion_path::{self, locate, table_of, PathTable};
use fl_geom::js::{clamp, hypot, max, min, round};
use fl_geom::jsmath::{atan, atan2, cos, sin, tan};

// ---------------------------------------------------------------- matrices

/// `[a, b, c, d, e, f]`, the canvas setTransform layout.
pub type Mat = [f64; 6];

/// The matrix that changes nothing.
pub const IDENTITY_MAT: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

const RAD: f64 = std::f64::consts::PI / 180.0;

/// `mul`: applies `b` first, then `a`.
pub fn mul(a: &Mat, b: &Mat) -> Mat {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

/// `invert`.
pub fn invert(m: &Mat) -> Mat {
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 || det.is_nan() {
        return IDENTITY_MAT;
    }
    let a = m[3] / det;
    let b = -m[1] / det;
    let c = -m[2] / det;
    let d = m[0] / det;
    [a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])]
}

/// `applyMat`.
pub fn apply_mat(m: &Mat, x: f64, y: f64) -> (f64, f64) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// `identityTransform`.
pub fn identity_transform(x: f64, y: f64) -> Value {
    obj(vec![("x", num(x)), ("y", num(y)), ("scaleX", num(1.0)), ("scaleY", num(1.0)), ("rotation", num(0.0)), ("skew", num(0.0))])
}

/// `transformMatrix`: instance space (symbol space) to the space the instance sits in. `t` is a Transform2D; a missing
/// number counts as `NaN`, as `undefined` does in the sums.
pub fn transform_matrix(t: &Value, origin: (f64, f64)) -> Mat {
    let c = cos(f(t, "rotation") * RAD);
    let sn = sin(f(t, "rotation") * RAD);
    let k = tan(f(t, "skew") * RAD);
    // R * K * S, K = [[1, k], [0, 1]] (skew along x).
    let a = c * f(t, "scaleX");
    let b = sn * f(t, "scaleX");
    let cc = (c * k - sn) * f(t, "scaleY");
    let d = (sn * k + c) * f(t, "scaleY");
    [a, b, cc, d, f(t, "x") - (a * origin.0 + cc * origin.1), f(t, "y") - (b * origin.0 + d * origin.1)]
}

/// The registration point of a symbol (`def.origin`), as a pair.
pub fn origin_of(def: &Value) -> (f64, f64) {
    match def.get("origin") {
        Some(o) => (f(o, "x"), f(o, "y")),
        None => (f64::NAN, f64::NAN),
    }
}

/// `decompose`: the transform whose matrix is `m` (any affine matrix has one).
pub fn decompose(m: &Mat, origin: (f64, f64)) -> Value {
    let (a, b, c, d) = (m[0], m[1], m[2], m[3]);
    let rot = atan2(b, a);
    let cs = cos(rot);
    let sn = sin(rot);
    let scale_x = hypot(a, b);
    let scale_y = -sn * c + cs * d;
    let k = if scale_y != 0.0 && !scale_y.is_nan() { (cs * c + sn * d) / scale_y } else { 0.0 };
    let p = apply_mat(m, origin.0, origin.1);
    let tidy = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
    obj(vec![
        ("x", num(p.0)),
        ("y", num(p.1)),
        ("scaleX", num(scale_x)),
        ("scaleY", num(scale_y)),
        ("rotation", num(tidy(rot / RAD))),
        ("skew", num(tidy(atan(k) / RAD))),
    ])
}

// ---------------------------------------------------------------- finding symbols

/// `isInstance`.
pub fn is_instance(shape: &Value) -> bool {
    s(shape, "type") == Some("instance")
}

/// `hasInstances`.
pub fn has_instances(d: Option<&Value>) -> bool {
    d.is_some_and(|d| s(d, "kind") == Some("vector") && list(d, "shapes").iter().any(is_instance))
}

/// What a symbol holds right now.
#[derive(Debug, Clone, Copy)]
pub struct SymbolContent<'a> {
    pub def: &'a Value,
    pub layers: &'a [Value],
    pub length: f64,
}

/// `symbolContent`: a symbol's layers and length as they are right now: while it's open for editing, its live layers
/// are in `doc.layers` (or in the editing frame above, for one opened further out).
pub fn symbol_content<'a>(doc: &'a Value, id: &str) -> Option<SymbolContent<'a>> {
    let def = doc.get("symbols")?.get(id).filter(|d| !d.is_null())?;
    let stack = list(doc, "editing");
    let Some(k) = stack.iter().position(|fr| s(fr, "symbolId") == Some(id)) else {
        return Some(SymbolContent { def, layers: list(def, "layers"), length: f(def, "length") });
    };
    if k == stack.len() - 1 {
        return Some(SymbolContent { def, layers: list(doc, "layers"), length: f(doc, "length") });
    }
    Some(SymbolContent { def, layers: list(&stack[k + 1], "layers"), length: f(&stack[k + 1], "length") })
}

/// `allLayerLists`: every list of layers in the document: the stage's, every symbol's, and whatever editing has set aside.
pub fn all_layer_lists(doc: &Value) -> Vec<Cow<'_, [Value]>> {
    let mut out: Vec<Cow<[Value]>> = vec![Cow::Borrowed(list(doc, "layers"))];
    for fr in list(doc, "editing") {
        out.push(Cow::Borrowed(list(fr, "layers")));
    }
    if let Some(Value::Object(syms)) = doc.get("symbols") {
        for d in syms.values() {
            out.push(Cow::Borrowed(list(d, "layers")));
        }
    }
    for a in list(doc, "artboards") {
        if jv::has(a, "content") {
            out.push(board_layers(doc, a));
        }
    }
    out
}

/// `boardLayers`: the layers an artboard has, whether it is open or not (read only). The open one's are the document's
/// own. With shared layers a closed artboard's are the document's stack holding that artboard's cels.
pub fn board_layers<'a>(doc: &'a Value, a: &'a Value) -> Cow<'a, [Value]> {
    let Some(c) = a.get("content").filter(|c| jv::truthy(Some(c))) else { return Cow::Borrowed(list(doc, "layers")) };
    if jv::has(c, "cels") {
        let root = root_doc(doc);
        let stack: Vec<Value> = list(&root, "layers").to_vec();
        Cow::Owned(crate::shared_layers::layers_with_cels(&stack, c.get("cels")))
    } else {
        Cow::Borrowed(list(c, "layers"))
    }
}

// ---------------------------------------------------------------- editing in place

/// `rootDoc`: the document as saved: the stage's own layers in place and every symbol holding its own.
pub fn root_doc(doc: &Value) -> Cow<'_, Value> {
    let editing = list(doc, "editing");
    if editing.is_empty() {
        return Cow::Borrowed(doc);
    }
    let mut layers: Value = doc.get("layers").cloned().unwrap_or(Value::Null);
    let mut length: Value = doc.get("length").cloned().unwrap_or(Value::Null);
    let mut symbols = doc.get("symbols").cloned().unwrap_or(Value::Null);
    for fr in editing.iter().rev() {
        let sid = s_or_empty(fr, "symbolId");
        if let Some(def) = symbols.get(sid).filter(|d| !d.is_null()).cloned() {
            let d = with(&with(&def, "layers", layers.clone()), "length", length.clone());
            if let Value::Object(m) = &mut symbols {
                m.insert(sid.to_string(), d);
            }
        }
        layers = fr.get("layers").cloned().unwrap_or(Value::Null);
        length = fr.get("length").cloned().unwrap_or(Value::Null);
    }
    let mut r = doc.clone();
    if let Value::Object(m) = &mut r {
        m.insert("layers".into(), layers);
        m.insert("length".into(), length);
        m.insert("symbols".into(), symbols);
        m.shift_remove("editing");
    }
    Cow::Owned(r)
}

/// `enterSymbol`: opens a symbol for editing (on a draft). The caller moves the playhead and active layer. `at` is the
/// rest of the editing frame (`frame`, `matrix`, and whatever else it keeps). False when there is no such symbol or it is
/// already open.
pub fn enter_symbol(doc: &mut Value, symbol_id: &str, at: &Value) -> bool {
    let Some(def) = doc.get("symbols").and_then(|s| s.get(symbol_id)).filter(|d| !d.is_null()).cloned() else { return false };
    if list(doc, "editing").iter().any(|fr| s(fr, "symbolId") == Some(symbol_id)) {
        return false;
    }
    let mut frame = obj(vec![("symbolId", Value::String(symbol_id.to_string())), ("layers", doc.get("layers").cloned().unwrap_or(Value::Null)), ("length", doc.get("length").cloned().unwrap_or(Value::Null))]);
    if let (Value::Object(fm), Value::Object(extra)) = (&mut frame, at) {
        for (k, v) in extra {
            fm.insert(k.clone(), v.clone());
        }
    }
    let Value::Object(m) = doc else { return false };
    match m.get_mut("editing") {
        Some(Value::Array(a)) => a.push(frame),
        _ => {
            m.insert("editing".into(), Value::Array(vec![frame]));
        }
    }
    m.insert("layers".into(), def.get("layers").cloned().unwrap_or(Value::Null));
    m.insert("length".into(), def.get("length").cloned().unwrap_or(Value::Null));
    if let Some(Value::Object(sy)) = m.get_mut("symbols") {
        if let Some(Value::Object(d)) = sy.get_mut(symbol_id) {
            d.insert("layers".into(), Value::Array(Vec::new()));
        }
    }
    true
}

/// `exitSymbol`: closes the innermost open symbol (on a draft) and returns what was set aside, or None if none was open.
pub fn exit_symbol(doc: &mut Value) -> Option<Value> {
    let Value::Object(m) = doc else { return None };
    let frame = match m.get_mut("editing") {
        Some(Value::Array(a)) => a.pop()?,
        _ => return None,
    };
    let layers = m.get("layers").cloned().unwrap_or(Value::Null);
    let length = m.get("length").cloned().unwrap_or(Value::Null);
    if let Some(Value::Object(sy)) = m.get_mut("symbols") {
        if let Some(Value::Object(d)) = sy.get_mut(s_or_empty(&frame, "symbolId")) {
            d.insert("layers".into(), layers);
            d.insert("length".into(), num(max(1.0, length.as_f64().unwrap_or(f64::NAN))));
        }
    }
    m.insert("layers".into(), frame.get("layers").cloned().unwrap_or(Value::Null));
    m.insert("length".into(), frame.get("length").cloned().unwrap_or(Value::Null));
    if matches!(m.get("editing"), Some(Value::Array(a)) if a.is_empty()) {
        m.shift_remove("editing");
    }
    Some(frame)
}

/// `editingMatrix`: symbol space of the open symbol to stage space (identity when nothing is open).
pub fn editing_matrix(doc: &Value) -> Mat {
    let mut m = IDENTITY_MAT;
    for fr in list(doc, "editing") {
        let fm = jv::mat_of(fr.get("matrix")).unwrap_or([f64::NAN; 6]);
        m = mul(&m, &fm);
    }
    m
}

// ---------------------------------------------------------------- making and managing symbols

/// `freeSymbolName`: a name not yet used by another symbol: "Symbol 1", "Symbol 2"... or "<base> copy".
pub fn free_symbol_name(doc: &Value, base: &str) -> String {
    let names: Vec<&str> = match doc.get("symbols") {
        Some(Value::Object(m)) => m.values().filter_map(|d| s(d, "name")).collect(),
        _ => Vec::new(),
    };
    if base != "Symbol" && !names.contains(&base) {
        return base.to_string();
    }
    let mut i = 1;
    loop {
        let n = if base == "Symbol" { format!("Symbol {i}") } else { format!("{base} {}", i + 1) };
        if !names.contains(&n.as_str()) {
            return n;
        }
        i += 1;
    }
}

/// `newInstance`: a plain placed copy of a symbol (a new id).
pub fn new_instance(symbol_id: &str, at: (f64, f64)) -> Value {
    obj(vec![
        ("id", Value::String(uid("s"))),
        ("type", "instance".into()),
        ("symbolId", Value::String(symbol_id.to_string())),
        ("transform", identity_transform(at.0, at.1)),
        ("opacity", num(1.0)),
        ("play", "loop".into()),
        ("firstFrame", num(0.0)),
    ])
}

/// `drawingHasArt` for a vector drawing: something in it (shapes, and not a pose). Pixel drawings need the pixel code
/// and are asked there.
pub fn vector_has_art(d: &Value) -> bool {
    !list(d, "shapes").is_empty() && !jv::has(d, "pose")
}

/// `keysInSpan`: the keys a "symbol from the animation" takes. With picked keys it is the stretch from the first one to the
/// end of the last, with everything the layer has in between. With none picked it is every key on the layer. In time order.
pub fn keys_in_span(layer: &Value, picked: Option<&[String]>) -> Vec<Value> {
    let mut sorted: Vec<&Value> = list(layer, "cels").iter().collect();
    sorted.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    let chosen: Vec<&Value> = match picked {
        Some(p) if !p.is_empty() => sorted.iter().copied().filter(|c| p.iter().any(|x| Some(x.as_str()) == s(c, "id"))).collect(),
        _ => Vec::new(),
    };
    if chosen.is_empty() {
        return sorted.into_iter().cloned().collect();
    }
    let lo = f(chosen[0], "start");
    let hi = chosen.iter().map(|c| f(c, "start") + f(c, "length")).fold(f64::NEG_INFINITY, max);
    sorted.into_iter().filter(|c| f(c, "start") >= lo && f(c, "start") < hi).cloned().collect()
}

/// `symbolUsage`: how many instances of each symbol there are, anywhere (stage, symbols, set-aside layers), in the order
/// they were first found.
pub fn symbol_usage(doc: &Value) -> Vec<(String, f64)> {
    let mut counts: Vec<(String, f64)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for lst in all_layer_lists(doc) {
        for l in lst.iter() {
            for c in list(l, "cels") {
                let did = s_or_empty(c, "drawingId");
                if !seen.insert(did.to_string()) {
                    continue;
                }
                let Some(d) = fl_format::packed::drawing(doc, did).filter(|d| s(d, "kind") == Some("vector")) else { continue };
                let d = &*d;
                for sh in list(d, "shapes") {
                    if is_instance(sh) {
                        let sid = s_or_empty(sh, "symbolId").to_string();
                        match counts.iter_mut().find(|(k, _)| *k == sid) {
                            Some((_, n)) => *n += 1.0,
                            None => counts.push((sid, 1.0)),
                        }
                    }
                }
            }
        }
    }
    counts
}

/// `symbolsInside`: symbols nested inside `id` (any depth), in the order found, to refuse a symbol inside itself.
pub fn symbols_inside(doc: &Value, id: &str, out: &mut Vec<String>) {
    let Some(c) = symbol_content(doc, id) else { return };
    for l in c.layers {
        for cel in list(l, "cels") {
            let Some(d) = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| s(d, "kind") == Some("vector")) else { continue };
            let d = &*d;
            for sh in list(d, "shapes") {
                let sid = s_or_empty(sh, "symbolId");
                if is_instance(sh) && !out.iter().any(|o| o == sid) {
                    out.push(sid.to_string());
                    symbols_inside(doc, sid, out);
                }
            }
        }
    }
}

/// `deleteUnusedSymbols`: deletes symbols nothing uses (on a draft). Returns how many went. Open symbols are kept.
pub fn delete_unused_symbols(doc: &mut Value, only: Option<&str>) -> usize {
    let mut n = 0;
    // Removing one can leave another unused (it was only inside the first), so go round until nothing changes.
    loop {
        let used: HashMap<String, f64> = symbol_usage(doc).into_iter().collect();
        let open: Vec<String> = list(doc, "editing").iter().map(|fr| s_or_empty(fr, "symbolId").to_string()).collect();
        let gone: Vec<String> = match doc.get("symbols") {
            Some(Value::Object(m)) => m.keys().filter(|id| used.get(*id).copied().unwrap_or(0.0) == 0.0 && !open.contains(id) && only.is_none_or(|o| o == id.as_str())).cloned().collect(),
            _ => Vec::new(),
        };
        if gone.is_empty() {
            break;
        }
        if let Some(Value::Object(m)) = doc.get_mut("symbols") {
            for id in &gone {
                m.shift_remove(id);
            }
        }
        n += gone.len();
        if only.is_some() {
            break;
        }
    }
    n
}

// ---------------------------------------------------------------- tweens

/// `nextKey`: the key after the cel at index `cel` on its layer, if it starts right where that one ends (only then do
/// in-betweens run).
pub fn next_key(layer: &Value, cel: usize) -> Option<usize> {
    let cels = list(layer, "cels");
    let c = cels.get(cel)?;
    let n = cels.get(cel + 1)?;
    (f(n, "start") == f(c, "start") + f(c, "length")).then_some(cel + 1)
}

/// `pairInstances`: the instances of `to` that pair with those of `from`: same symbol in the same order, else just the
/// same order. Each answer is an index into `to`.
pub fn pair_instances(from: &[&Value], to: &[&Value]) -> Vec<Option<usize>> {
    let mut used = vec![false; to.len()];
    let mut by_symbol: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, x) in to.iter().enumerate() {
        by_symbol.entry(s_or_empty(x, "symbolId")).or_default().push(i);
    }
    let mut seen: HashMap<&str, usize> = HashMap::new();
    from.iter()
        .enumerate()
        .map(|(i, a)| {
            let sid = s_or_empty(a, "symbolId");
            let same_sym = *seen.get(sid).unwrap_or(&0);
            seen.insert(sid, same_sym + 1);
            let cand = by_symbol.get(sid).and_then(|l| l.get(same_sym)).copied();
            let pick = match cand {
                Some(c) if !used[c] => Some(c),
                _ if i < to.len() && !used[i] => Some(i),
                _ => None,
            };
            if let Some(p) = pick {
                used[p] = true;
            }
            pick
        })
        .collect()
}

/// `parseInt(v, 16)`: the leading hex digits (after an optional sign and `0x`), NaN when there are none.
fn parse_int16(v: &str) -> f64 {
    let t = v.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
    let digits: String = t.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let mut x = 0.0;
    for c in digits.chars() {
        x = x * 16.0 + c.to_digit(16).unwrap() as f64;
    }
    if neg { -x } else { x }
}

fn hex_to_rgb(c: &str) -> [f64; 3] {
    let h = c.replacen('#', "", 1);
    let chars: Vec<char> = h.chars().collect();
    let v: String = if chars.len() == 3 { chars.iter().flat_map(|x| [*x, *x]).collect() } else { chars.iter().take(6).collect() };
    let p = parse_int16(&v);
    let n = if p == 0.0 || p.is_nan() { 0 } else { fl_geom::jsmath::to_i32(p) };
    [((n >> 16) & 255) as f64, ((n >> 8) & 255) as f64, (n & 255) as f64]
}

/// `mixColor`: two colours `t` of the way (t from 0 to 1) as `#rrggbb`.
pub fn mix_color(a: &str, b: &str, t: f64) -> String {
    let x = hex_to_rgb(a);
    let y = hex_to_rgb(b);
    let mut out = String::from("#");
    for i in 0..3 {
        let v = round(jv::lerp(x[i], y[i], max(0.0, min(1.0, t))));
        out.push_str(&format!("{:0>2}", to_hex(v)));
    }
    out
}

fn to_hex(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v < 0.0 {
        return format!("-{:x}", (-v) as u64);
    }
    format!("{:x}", v as u64)
}

/// A point on a motion path with the line's heading there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnPath {
    pub x: f64,
    pub y: f64,
    pub angle: f64,
}

/// `pointOnPath` with the path's table already made: position and heading (degrees) at `t` (0..1, by distance along the
/// line; past the ends it keeps going straight).
pub fn point_on_table(p: &Value, tab: &PathTable, t: f64) -> OnPath {
    match locate(tab, t * tab.total) {
        Some(at) => OnPath { x: at.x, y: at.y, angle: at.angle },
        None => {
            let first = list(p, "points").first();
            OnPath { x: first.map_or(0.0, |q| f_or(q, "x", 0.0)), y: first.map_or(0.0, |q| f_or(q, "y", 0.0)), angle: 0.0 }
        }
    }
}

/// `pointOnPath`.
pub fn point_on_path(p: &Value, t: f64) -> OnPath {
    point_on_table(p, &table_of(p), t)
}

/// A position, turn, scale and skew.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tf {
    pub x: f64,
    pub y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation: f64,
    pub skew: f64,
}

impl Tf {
    /// Read from a Transform2D value (missing numbers are NaN).
    pub fn of(t: &Value) -> Tf {
        Tf { x: f(t, "x"), y: f(t, "y"), scale_x: f(t, "scaleX"), scale_y: f(t, "scaleY"), rotation: f(t, "rotation"), skew: f(t, "skew") }
    }

    /// As a Transform2D value.
    pub fn to_value(&self) -> Value {
        obj(vec![("x", num(self.x)), ("y", num(self.y)), ("scaleX", num(self.scale_x)), ("scaleY", num(self.scale_y)), ("rotation", num(self.rotation)), ("skew", num(self.skew))])
    }
}

/// `tweenTransform`: a position and turn `t` (eased) of the way between two, with the tween's extra spins and motion path applied.
pub fn tween_transform(ta: &Tf, tb: &Tf, tw: &Value, t: f64) -> Tf {
    let spin = f_or(tw, "spin", 0.0) + f_or(tw, "facing", 0.0);
    let mut out = Tf {
        x: jv::lerp(ta.x, tb.x, t),
        y: jv::lerp(ta.y, tb.y, t),
        scale_x: jv::lerp(ta.scale_x, tb.scale_x, t),
        scale_y: jv::lerp(ta.scale_y, tb.scale_y, t),
        rotation: jv::lerp(ta.rotation, tb.rotation, t) + spin * 360.0 * t,
        skew: jv::lerp(ta.skew, tb.skew, t),
    };
    if let Some(path) = tw.get("path").filter(|p| list(p, "points").len() > 1) {
        // Follow the line's shape, bending it so it still starts and ends exactly on the two keys.
        let tab = table_of(path);
        let p0 = point_on_table(path, &tab, 0.0);
        let p1 = point_on_table(path, &tab, 1.0);
        let pt = point_on_table(path, &tab, t);
        out.x = pt.x + jv::lerp(ta.x - p0.x, tb.x - p1.x, t);
        out.y = pt.y + jv::lerp(ta.y - p0.y, tb.y - p1.y, t);
        if jv::has(path, "orient") {
            out.rotation += pt.angle - p0.angle;
        }
    }
    out
}

/// `tweenInstance`: where an instance is, `t` (eased) of the way from key `a` to key `b`.
pub fn tween_instance(a: &Value, b: Option<&Value>, tw: &Value, t: f64) -> Value {
    let Some(b) = b else { return a.clone() };
    let out = tween_transform(&Tf::of(&a["transform"]), &Tf::of(&b["transform"]), tw, t);
    let (ta, tb) = (a.get("tint").filter(|x| jv::truthy(Some(x))), b.get("tint").filter(|x| jv::truthy(Some(x))));
    let tint = if ta.is_some() || tb.is_some() {
        let color_of = |x: Option<&Value>| x.and_then(|x| s(x, "color")).map(str::to_string);
        let ca = color_of(ta).or_else(|| color_of(tb)).unwrap_or_default();
        let cb = color_of(tb).or_else(|| color_of(ta)).unwrap_or_default();
        let amount = |x: Option<&Value>| x.map_or(0.0, |x| f_or(x, "amount", 0.0));
        Some(obj(vec![("color", Value::String(mix_color(&ca, &cb, t))), ("amount", num(jv::lerp(amount(ta), amount(tb), t)))]))
    } else {
        a.get("tint").cloned()
    };
    let mut res = with(a, "transform", out.to_value());
    res = with(&res, "opacity", num(clamp(jv::lerp(f(a, "opacity"), f(b, "opacity"), t), 0.0, 1.0)));
    match tint {
        Some(v) => with(&res, "tint", v),
        None => jv::without(&res, "tint"),
    }
}

/// `tweenProgress`: eased progress of a tweened key at `frame`, with the key it runs to, or None when no in-betweens run there.
pub fn tween_progress(layer: &Value, cel: usize, frame: f64) -> Option<(f64, usize)> {
    let c = list(layer, "cels").get(cel)?;
    let tw = c.get("tween").filter(|t| jv::truthy(Some(t)))?;
    let next = next_key(layer, cel)?;
    let raw = (frame - f(c, "start")) / f(c, "length");
    Some((crate::ease::tween_ease(tw, raw), next))
}

// ---------------------------------------------------------------- posed things

/// `layersHaveLook`: true when any of these layers changes how layers combine (the same test as effects/model layerHasLook).
pub fn layers_have_look(layers: &[Value]) -> bool {
    layers.iter().any(|l| {
        let blend = s(l, "blend");
        (jv::has(l, "blend") && blend != Some("normal"))
            || list(l, "effects").iter().any(|e| e.get("on") != Some(&Value::Bool(false)))
            || jv::has(l, "clipToBelow")
            || jv::has(l, "mask")
            || jv::has(l, "folder")
    })
}

/// `isPosed`: an instance that has been posed (it carries its drawn matrix and layers).
pub fn is_posed(shape: &Value) -> bool {
    is_instance(shape) && shape.get("posed").is_some()
}

/// `symbolFrame`: which of its own frames an instance shows, `local` frames after its key began.
pub fn symbol_frame(inst: &Value, local: f64, length: f64) -> f64 {
    let n = max(1.0, length);
    let first_raw = round(f(inst, "firstFrame"));
    let first = max(0.0, min(n - 1.0, if first_raw == 0.0 || first_raw.is_nan() { 0.0 } else { first_raw }));
    match s(inst, "play") {
        Some("single") => first,
        Some("once") => min(n - 1.0, first + max(0.0, local)),
        _ => (((first + local) % n) + n) % n,
    }
}

/// Re-exported so the pose code reads the same as the TypeScript.
pub use motion_path::PathPoint;
