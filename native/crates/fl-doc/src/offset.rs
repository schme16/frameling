//! A key's offset: its drawing moved a little without being redrawn (a breathe, a head bob). Pure functions on the plain
//! document (`src/core/offset.ts`).
//!
//! Showing an offset (`offsetDrawing`, which wraps a drawing in a posed group and caches the wrapper) is the renderer's
//! job and lives with it: the posed group is a draw-time thing that never reaches a file. What it needs from here is
//! [`offset_matrix`].

use fl_format::types::{FORMAT_VERSION, OFFSET_FORMAT_VERSION};
use serde_json::Value;

/// How far a key can be moved, in document pixels. Far past any stage, so a typo can't fling a part into space.
pub const OFFSET_LIMIT: f64 = 16384.0;

/// A key's offset, in document pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Offset {
    /// Across.
    pub x: f64,
    /// Down.
    pub y: f64,
}

/// No offset at all.
pub const NO_OFFSET: Offset = Offset { x: 0.0, y: 0.0 };

/// True when the offset moves anything.
pub fn is_moved(o: Option<Offset>) -> bool {
    o.is_some_and(|o| o.x != 0.0 || o.y != 0.0)
}

/// `Math.round`: halves go up.
fn round(n: f64) -> f64 {
    let f = n.floor();
    if n - f >= 0.5 { f + 1.0 } else { f }
}

fn round3(n: f64) -> f64 {
    round(n * 1000.0) / 1000.0
}

fn fix(n: f64) -> f64 {
    if n.is_finite() { round3(n.clamp(-OFFSET_LIMIT, OFFSET_LIMIT)) } else { 0.0 }
}

/// Numbers within the limit, rounded to a thousandth. `None` when they do not move anything.
fn clean_xy(x: f64, y: f64) -> Option<Offset> {
    let o = Offset { x: fix(x), y: fix(y) };
    if o.x != 0.0 || o.y != 0.0 { Some(o) } else { None }
}

/// An offset as it is kept, from whatever a file held: numbers within the limit, rounded to a thousandth. `None` when it
/// is not an object with numbers or does not move anything.
pub fn clean_offset(v: &Value) -> Option<Offset> {
    let o = v.as_object()?;
    let n = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    clean_xy(n("x"), n("y"))
}

/// An offset already held as numbers, kept the same way.
pub fn clean(o: Option<Offset>) -> Option<Offset> {
    o.and_then(|o| clean_xy(o.x, o.y))
}

/// Two offsets added together (either can be missing). `None` when the sum does not move anything.
pub fn add_offsets(a: Option<Offset>, b: Option<Offset>) -> Option<Offset> {
    let (a, b) = (a.unwrap_or(NO_OFFSET), b.unwrap_or(NO_OFFSET));
    clean_xy(a.x + b.x, a.y + b.y)
}

/// The offset part way from `a` to `b` (0 is `a`, 1 is `b`), missing meaning none.
pub fn mix_offsets(a: Option<Offset>, b: Option<Offset>, t: f64) -> Option<Offset> {
    let (a, b) = (a.unwrap_or(NO_OFFSET), b.unwrap_or(NO_OFFSET));
    clean_xy(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// The offset to keep on a pixel layer: whole art pixels, so the art stays on its grid.
pub fn snap_offset(o: Option<Offset>, pixel_size: f64) -> Option<Offset> {
    let Some(o) = o else { return None };
    if pixel_size <= 1.0 {
        return clean(Some(o));
    }
    clean_xy(round(o.x / pixel_size) * pixel_size, round(o.y / pixel_size) * pixel_size)
}

/// JavaScript truthiness of a value (`!layer.rig`).
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A layer whose keys can carry an offset: drawn art (not a camera, a tilemap or a skeleton).
pub fn can_offset(layer: &Value) -> bool {
    let kind = layer.get("kind").and_then(Value::as_str);
    (kind == Some("vector") && !truthy(layer.get("rig"))) || kind == Some("pixel")
}

/// The matrix for an offset, as a canvas transform, or `None` when it does not move anything.
pub fn offset_matrix(off: Option<Offset>) -> Option<[f64; 6]> {
    if is_moved(off) { off.map(|o| [1.0, 0.0, 0.0, 1.0, o.x, o.y]) } else { None }
}

/// The offset a cel has, if any (as it is held, not cleaned).
pub fn offset_of(cel: Option<&Value>) -> Option<Offset> {
    let o = cel?.get("offset")?;
    if !truthy(Some(o)) {
        return None;
    }
    // A missing or odd coordinate is not 0, so it counts as moved (`undefined !== 0`).
    let n = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let (x, y) = (n("x"), n("y"));
    if x != 0.0 || y != 0.0 { Some(Offset { x, y }) } else { None }
}

/// Every cel in the pieces of a document that carry keys (layers, symbols, artboards and what variations change),
/// skipping drawings and pixels.
fn any_offset(v: Option<&Value>, depth: u32) -> bool {
    if depth > 24 {
        return false;
    }
    match v {
        Some(Value::Array(a)) => a.iter().any(|x| any_offset(Some(x), depth + 1)),
        Some(Value::Object(o)) => {
            // A byte array in a file is `{"$blob": ...}`, which the TypeScript sees as a typed array and skips.
            if o.contains_key("$blob") && o.len() == 1 {
                return false;
            }
            if o.get("offset").is_some_and(|x| is_moved(clean_offset(x))) {
                return true;
            }
            o.iter().any(|(k, x)| k != "drawings" && k != "pixels" && any_offset(Some(x), depth + 1))
        }
        _ => false,
    }
}

/// True when any key in the document (stage, symbols, artboards, variations) has an offset.
pub fn uses_cel_offsets(doc: &Value) -> bool {
    any_offset(doc.get("layers"), 0) || any_offset(doc.get("symbols"), 0) || any_offset(doc.get("artboards"), 0)
}

/// The version a document is saved as: the usual one, or the next when it uses a key's offset.
pub fn version_for(doc: &Value) -> u32 {
    if uses_cel_offsets(doc) { OFFSET_FORMAT_VERSION } else { FORMAT_VERSION }
}
