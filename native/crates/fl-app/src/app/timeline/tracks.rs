//! Property tracks for the detailed timeline (`src/timeline/tracks.ts`): what changes on a layer over time, one row per thing
//! (position, zoom, a bone, an effect), with a diamond wherever that thing has a key. Pure, worked out from the document,
//! never stored.
//!
//! Three kinds of key live here. A drawing key (`c:`) is a cel: moving one moves that drawing, so every property row it shows
//! on moves with it (and so does a morph row key: the shape is the drawing). An effect key (`e:`) is one of an effect's own
//! keys, independent of the drawings. A property key (`p:`) is one value on a drawing key: a symbol's position, size, turn,
//! slant, see-through or tint, one bone's pose, or the camera's place, zoom or turn.
//!
//! This is the reading half. Editing the keys (moving, retiming, writing a row's numbers) comes with the editing.

use fl_doc::ease::tween_ease;
use fl_doc::jv::{f, f_or, has, list, s, s_or_empty, truthy};
use fl_doc::symbols::{is_instance, next_key, pair_instances};
use fl_doc::trim_tween::{can_trim, shape_line, trim_of};
use fl_geom::js::{num_to_string, round};
use fl_geom::trim::{clean_trim, trim_words};
use serde_json::{json, Value};
use std::collections::HashSet;

pub type KeyRef = String;

pub fn cel_ref(layer_id: &str, cel_id: &str) -> KeyRef {
    format!("c:{layer_id}:{cel_id}")
}
pub fn fx_ref(layer_id: &str, effect_id: &str, frame: f64) -> KeyRef {
    format!("e:{layer_id}:{effect_id}:{}", num_to_string(frame))
}
pub fn prop_ref(layer_id: &str, prop_id: &str, cel_id: &str) -> KeyRef {
    format!("p:{layer_id}:{prop_id}:{cel_id}")
}

#[derive(Clone, Debug, PartialEq)]
pub enum ParsedRef {
    Cel { layer_id: String, cel_id: String },
    Fx { layer_id: String, effect_id: String, frame: f64 },
    Prop { layer_id: String, prop_id: String, cel_id: String },
}

pub fn parse_ref(r: &str) -> Option<ParsedRef> {
    let p: Vec<&str> = r.split(':').collect();
    match (p.first().copied(), p.len()) {
        (Some("c"), 3) => Some(ParsedRef::Cel { layer_id: p[1].into(), cel_id: p[2].into() }),
        (Some("e"), 4) => js_number(p[3]).filter(|n| n.is_finite()).map(|frame| ParsedRef::Fx { layer_id: p[1].into(), effect_id: p[2].into(), frame }),
        (Some("p"), 4) => Some(ParsedRef::Prop { layer_id: p[1].into(), prop_id: p[2].into(), cel_id: p[3].into() }),
        _ => None,
    }
}

/// `Number(text)`: blank is 0, otherwise the whole text has to be a number.
fn js_number(t: &str) -> Option<f64> {
    let t = t.trim();
    if t.is_empty() { Some(0.0) } else { t.parse::<f64>().ok() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackKey {
    pub frame: f64,
    pub r#ref: KeyRef,
    /// Short words for the tooltip ("x 120, y 40").
    pub value: String,
}

/// Between two keys: in-betweens (with their easing), a shape melt, or an even change (effects).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Tween,
    Shape,
    Even,
}

impl SpanKind {
    pub fn name(self) -> &'static str {
        match self {
            SpanKind::Tween => "tween",
            SpanKind::Shape => "shape",
            SpanKind::Even => "even",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackSpan {
    pub from: f64,
    pub to: f64,
    pub kind: SpanKind,
    pub ease: Option<Value>,
    /// The part of the easing curve the span plays (set when it is made of the pieces of a cut span).
    pub slice: Option<[f64; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Unique within the layer.
    pub id: String,
    pub label: String,
    pub icon: String,
    pub keys: Vec<TrackKey>,
    pub spans: Vec<TrackSpan>,
}

/// `String(Math.round(n * 10) / 10)`.
pub fn r1(n: f64) -> String {
    num_to_string(round(n * 10.0) / 10.0)
}

fn pct(n: f64) -> String {
    num_to_string(round(n * 100.0))
}

pub fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

/// JSON text equality the way `JSON.stringify(a) === JSON.stringify(b)` sees it (a missing value equals a missing value).
fn same_json(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_json(Some(p), Some(q))),
            (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_json(Some(v), Some(w)))),
            _ => a == b,
        },
        _ => false,
    }
}

/// What a row reads off one drawing key: the things it holds for the row (symbol copies, a drawing, a camera view).
type Holders<'a> = Vec<Option<Vec<std::borrow::Cow<'a, Value>>>>;

/// A row whose keys can be read: its id, words, and how to read and word its numbers off what a drawing key holds.
struct Row<'a> {
    id: String,
    label: String,
    icon: &'static str,
    /// The numbers one holder gives for this row.
    get: Box<dyn Fn(&Value) -> Vec<f64> + 'a>,
    words: Box<dyn Fn(&[f64]) -> String + 'a>,
    holders: Holders<'a>,
}

impl Row<'_> {
    /// All the holders' numbers in a row, or None when a key holds none.
    fn read(&self, list: &[std::borrow::Cow<Value>]) -> Option<Vec<f64>> {
        if list.is_empty() { None } else { Some(list.iter().flat_map(|h| (self.get)(h)).collect()) }
    }
}

/// Keys for one property read off each drawing key: a key wherever the value differs from the key before (the first key with a
/// value always counts). Spans follow the tweens. Returns None when the property never changes.
fn cel_track(layer: &Value, row: &Row, ref_of: &dyn Fn(&Value) -> KeyRef) -> Option<Track> {
    let cels = list(layer, "cels");
    let mut keys: Vec<TrackKey> = Vec::new();
    let mut prev: Option<Vec<f64>> = None;
    let mut changes = 0;
    for (i, cel) in cels.iter().enumerate() {
        let v = row.holders.get(i).and_then(|h| h.as_ref()).and_then(|h| row.read(h));
        let Some(v) = v else {
            prev = None;
            continue;
        };
        let differs = prev.as_ref().is_none_or(|p| !same(p, &v));
        if prev.is_some() && differs {
            changes += 1;
        }
        // A key a cut left on the way along an unbroken tween is not a key of this row: nothing was set here.
        let after = row.holders.get(i + 1).and_then(|h| h.as_ref()).and_then(|h| row.read(h));
        if differs && !prev.as_ref().is_some_and(|p| passes_through(layer, i, p, &v, after.as_deref())) {
            keys.push(TrackKey { frame: f(cel, "start"), r#ref: ref_of(cel), value: (row.words)(&v) });
        }
        prev = Some(v);
    }
    if changes == 0 {
        return None;
    }
    let spans = tween_spans(layer, &keys);
    Some(Track { id: row.id.clone(), label: row.label.clone(), icon: row.icon.to_string(), keys, spans })
}

/// Is the drawing key `i` only a place a property key cut a tween, as far as this row goes? That is so when the key before and
/// this one are the two halves of one cut span (same classic easing, their slices meeting), and this row's value here is exactly
/// what the one uncut span gives at that point of its curve, between the values on the key before and the key after. The motion
/// of the row is then the same with or without the key, so it gets no diamond.
pub fn passes_through(layer: &Value, i: usize, before: &[f64], here: &[f64], after: Option<&[f64]>) -> bool {
    let cels = list(layer, "cels");
    if i == 0 {
        return false;
    }
    let (Some(p), Some(c), Some(after)) = (cels.get(i - 1), cels.get(i), after) else { return false };
    let (Some(a), Some(b)) = (p.get("tween").filter(|t| truthy(Some(t))), c.get("tween").filter(|t| truthy(Some(t)))) else { return false };
    if after.len() != here.len() || before.len() != here.len() {
        return false;
    }
    if next_key(layer, i - 1).is_none() || next_key(layer, i).is_none() {
        return false;
    }
    if s(a, "kind") == Some("shape") || s(b, "kind") == Some("shape") || has(a, "spin") || has(b, "spin") || has(a, "facing") || has(b, "facing") || has(a, "path") || has(b, "path") {
        return false;
    }
    if !same_json(a.get("ease"), b.get("ease")) {
        return false;
    }
    let slice = |t: &Value| -> (f64, f64) {
        match t.get("slice").and_then(Value::as_array) {
            Some(x) if x.len() >= 2 => (x[0].as_f64().unwrap_or(f64::NAN), x[1].as_f64().unwrap_or(f64::NAN)),
            _ => (0.0, 1.0),
        }
    };
    let (s0, s1) = slice(a);
    let (t1, s2) = slice(b);
    if s1 != t1 {
        return false;
    }
    let mut tw = serde_json::Map::new();
    if let Some(e) = a.get("ease") {
        tw.insert("ease".into(), e.clone());
    }
    tw.insert("slice".into(), json!([s0, s2]));
    let e = tween_ease(&Value::Object(tw), (s1 - s0) / (s2 - s0));
    here.iter().enumerate().all(|(k, v)| (v - (before[k] + (after[k] - before[k]) * e)).abs() < 1e-6)
}

/// A span from each key to the next one on the row, when in-betweens run all the way between them.
fn tween_spans(layer: &Value, keys: &[TrackKey]) -> Vec<TrackSpan> {
    let cels = list(layer, "cels");
    let mut spans = Vec::new();
    for w in keys.windows(2) {
        let (a, b) = (w[0].frame, w[1].frame);
        // Every drawing key from a to b has to be tweened into the next for the change to glide.
        let mut c: Option<usize> = cels.iter().rposition(|x| f(x, "start") == a);
        let mut ok = c.is_some();
        let mut ease: Option<Value> = None;
        let mut kind = SpanKind::Tween;
        // Pieces of one cut span join up into the one curve they came from.
        let (mut lo, mut hi) = (0.0, 1.0);
        let mut joined = true;
        let mut first = true;
        while let Some(ci) = c {
            if f(&cels[ci], "start") >= b {
                break;
            }
            let cel = &cels[ci];
            let tw = cel.get("tween").filter(|t| truthy(Some(t)));
            let nk = next_key(layer, ci);
            let (Some(tw), Some(nk)) = (tw, nk) else {
                ok = false;
                break;
            };
            let (x, y) = match tw.get("slice").and_then(Value::as_array) {
                Some(sl) if sl.len() >= 2 => (sl[0].as_f64().unwrap_or(f64::NAN), sl[1].as_f64().unwrap_or(f64::NAN)),
                _ => (0.0, 1.0),
            };
            if first {
                ease = tw.get("ease").cloned();
                lo = x;
            } else if !same_json(tw.get("ease"), ease.as_ref()) || x != hi {
                joined = false;
            }
            hi = y;
            first = false;
            if s(tw, "kind") == Some("shape") {
                kind = SpanKind::Shape;
            }
            c = Some(nk);
        }
        if ok && c.is_some_and(|ci| f(&cels[ci], "start") == b) {
            spans.push(TrackSpan { from: a, to: b, kind, ease, slice: if joined && (lo != 0.0 || hi != 1.0) { Some([lo, hi]) } else { None } });
        }
    }
    spans
}

// ---------------------------------------------------------------- the rows a layer can have

/// The drawing of a cel.
fn drawing_of<'a>(doc: &'a Value, cel: &Value) -> Option<fl_format::packed::Drawing<'a>> {
    fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| !d.is_null())
}

/// What a packed drawing may hold, read off its stub without opening it (None for an open drawing, or a stub made without the facts).
fn stub_facts(doc: &Value, cel: &Value) -> Option<fl_format::packed::Facts> {
    fl_format::packed::facts_of(doc, s_or_empty(cel, "drawingId"))
}

/// A holder: the document's own value when its drawing is in the open there, a copy of the small part the row reads when the drawing
/// is kept packed.
type Holder<'a> = std::borrow::Cow<'a, Value>;

/// The values `pick` takes from a drawing's shapes: the document's own when the drawing stands in the document, copies otherwise.
fn shape_holders<'a>(d: &fl_format::packed::Drawing<'a>, pick: &dyn Fn(&Value) -> bool) -> Vec<Holder<'a>> {
    match d {
        fl_format::packed::Drawing::Plain(p) => list(p, "shapes").iter().filter(|x| pick(x)).map(std::borrow::Cow::Borrowed).collect(),
        other => list(other, "shapes").iter().filter(|x| pick(x)).cloned().map(std::borrow::Cow::Owned).collect(),
    }
}

/// Instances on each key, paired with the key before so the same thing is compared with itself.
pub fn instance_lists<'a>(doc: &'a Value, layer: &'a Value) -> Holders<'a> {
    let mut prev: Option<Vec<Holder<'a>>> = None;
    list(layer, "cels")
        .iter()
        .map(|c| {
            // A packed drawing that holds no symbol copy is not opened: it gives no items either way.
            let d = if stub_facts(doc, c).is_some_and(|f| !f.instances) { None } else { drawing_of(doc, c).filter(|d| s(d, "kind") == Some("vector")) };
            let items: Vec<Holder<'a>> = d.as_ref().map(|d| shape_holders(d, &|x| is_instance(x))).unwrap_or_default();
            if items.is_empty() {
                prev = None;
                return None;
            }
            let paired: Vec<Holder<'a>> = match &prev {
                Some(p) => {
                    let (pr, it): (Vec<&Value>, Vec<&Value>) = (p.iter().map(|x| &**x).collect(), items.iter().map(|x| &**x).collect());
                    let pairs = pair_instances(&pr, &it);
                    // An instance new on this key goes on the end, so the lists line up.
                    let mut idx: Vec<usize> = pairs.iter().enumerate().filter_map(|(i, x)| x.or(if i < items.len() { Some(i) } else { None })).collect();
                    let have: HashSet<usize> = idx.iter().copied().collect();
                    idx.extend((0..items.len()).filter(|i| !have.contains(i)));
                    idx.into_iter().map(|i| items[i].clone()).collect()
                }
                None => items,
            };
            prev = Some(paired.clone());
            Some(paired)
        })
        .collect()
}

/// The lines that carry a trim anywhere on the layer, on each key, so a line plain on one key still shows its row there.
pub fn trim_lists<'a>(doc: &'a Value, layer: &'a Value) -> Holders<'a> {
    let cels = list(layer, "cels");
    let open = |c: &Value| drawing_of(doc, c).filter(|d| s(d, "kind") == Some("vector"));
    // A packed drawing that carries no trim is left shut for now: it adds no line to the set below.
    let mut drawings: Vec<Option<fl_format::packed::Drawing<'a>>> = cels.iter().map(|c| if stub_facts(doc, c).is_some_and(|f| !f.trims) { None } else { open(c) }).collect();
    let lines: HashSet<String> = drawings.iter().flatten().flat_map(|d| list(d, "shapes").iter().filter(|x| can_trim(x) && trim_of(x).is_some()).map(|sh| shape_line(sh).to_string()).collect::<Vec<_>>()).collect();
    if lines.is_empty() {
        return cels.iter().map(|_| None).collect();
    }
    // The layer has a trim, so every key may show its row: open the ones left shut.
    for (d, c) in drawings.iter_mut().zip(cels) {
        if d.is_none() {
            *d = open(c);
        }
    }
    drawings
        .iter()
        .map(|d| {
            let mine: Vec<Holder<'a>> = d.as_ref().map(|d| shape_holders(d, &|sh| can_trim(sh) && lines.contains(shape_line(sh)))).unwrap_or_default();
            if mine.is_empty() { None } else { Some(mine) }
        })
        .collect()
}

fn pose_holders<'a>(doc: &'a Value, layer: &'a Value) -> Holders<'a> {
    list(layer, "cels")
        .iter()
        .map(|c| {
            // A packed drawing with no pose holds nothing the row reads: its pose is null, as it would be opened.
            if stub_facts(doc, c).is_some_and(|f| !f.pose) {
                return Some(vec![std::borrow::Cow::Owned(json!({"pose": Value::Null}))]);
            }
            drawing_of(doc, c).filter(|d| s(d, "kind") == Some("vector")).map(|d| match d {
                fl_format::packed::Drawing::Plain(p) => vec![std::borrow::Cow::Borrowed(p)],
                // Only the pose is read off it.
                other => vec![std::borrow::Cow::Owned(json!({"pose": other.get("pose").cloned().unwrap_or(Value::Null)}))],
            })
        })
        .collect()
}

fn camera_holders<'a>(doc: &'a Value, layer: &'a Value) -> Holders<'a> {
    // A camera drawing is never packed, so its view is the document's own.
    list(layer, "cels").iter().map(|c| fl_format::packed::drawing_plain(doc, s_or_empty(c, "drawingId")).filter(|d| !d.is_null() && s(d, "kind") == Some("camera")).and_then(|d| d.get("view")).map(|v| vec![std::borrow::Cow::Borrowed(v)])).collect()
}

fn tf(sh: &Value, k: &str, d: f64) -> f64 {
    sh.get("transform").map_or(d, |t| f_or(t, k, d))
}

fn row<'a>(id: &str, label: &str, icon: &'static str, holders: Holders<'a>, get: impl Fn(&Value) -> Vec<f64> + 'a, words: impl Fn(&[f64]) -> String + 'a) -> Row<'a> {
    Row { id: id.into(), label: label.into(), icon, get: Box::new(get), words: Box::new(words), holders }
}

/// The ids of the rows a layer's own keys can be edited on, in row order (`layerRows`).
pub fn layer_row_ids(layer: &Value) -> Vec<String> {
    match s(layer, "kind") {
        Some("camera") => vec!["cam-position".into(), "cam-zoom".into(), "cam-rotation".into()],
        Some("vector") => {
            let mut out: Vec<String> = layer.get("rig").map(|r| list(r, "bones")).unwrap_or(&[]).iter().map(|b| format!("bone-{}", s_or_empty(b, "id"))).collect();
            out.extend(["position", "scale", "rotation", "skew", "opacity", "tint", "trim"].map(String::from));
            out
        }
        _ => Vec::new(),
    }
}

/// The rows of a layer whose keys edit on their own: bones, camera, then symbol properties, in row order.
fn layer_rows<'a>(doc: &'a Value, layer: &'a Value) -> Vec<Row<'a>> {
    match s(layer, "kind") {
        Some("camera") => {
            let h = || camera_holders(doc, layer);
            vec![
                row("cam-position", "Where it looks", "camera", h(), |v| vec![f_or(v, "x", f64::NAN), f_or(v, "y", f64::NAN)], |n| format!("x {}, y {}", r1(n[0]), r1(n[1]))),
                row("cam-zoom", "Zoom", "zoom", h(), |v| vec![f_or(v, "zoom", f64::NAN)], |n| format!("{}%", pct(n[0]))),
                row("cam-rotation", "Turn", "rotate", h(), |v| vec![f_or(v, "rotation", f64::NAN)], |n| format!("{} degrees", r1(n[0]))),
            ]
        }
        Some("vector") => {
            let mut out: Vec<Row> = Vec::new();
            for b in layer.get("rig").map(|r| list(r, "bones")).unwrap_or(&[]) {
                let bone = s_or_empty(b, "id").to_string();
                let name = s_or_empty(b, "name").to_string();
                let key = bone.clone();
                out.push(row(
                    &format!("bone-{bone}"),
                    &name,
                    "bone",
                    pose_holders(doc, layer),
                    move |d| {
                        let b = d.get("pose").and_then(|p| p.get(&key));
                        let g = |k: &str, dflt: f64| b.map_or(dflt, |b| f_or(b, k, dflt));
                        vec![g("r", 0.0), g("x", 0.0), g("y", 0.0), g("s", 1.0)]
                    },
                    |v| format!("turned {} degrees{}{}", r1(v[0]), if v[1] != 0.0 || v[2] != 0.0 { format!(", moved {}, {}", r1(v[1]), r1(v[2])) } else { String::new() }, if v[3] != 1.0 { format!(", {}% long", pct(v[3])) } else { String::new() }),
                ));
            }
            let inst = || instance_lists(doc, layer);
            out.push(row("position", "Position", "path", inst(), |s| vec![tf(s, "x", f64::NAN), tf(s, "y", f64::NAN)], |v| format!("x {}, y {}", r1(v[0]), r1(v[1]))));
            out.push(row("scale", "Size", "rect", inst(), |s| vec![tf(s, "scaleX", f64::NAN), tf(s, "scaleY", f64::NAN)], |v| format!("{}% by {}%", pct(v[0]), pct(v[1]))));
            out.push(row("rotation", "Turn", "rotate", inst(), |s| vec![tf(s, "rotation", f64::NAN)], |v| format!("{} degrees", r1(v[0]))));
            out.push(row("skew", "Slant", "shade", inst(), |s| vec![tf(s, "skew", f64::NAN)], |v| format!("{} degrees", r1(v[0]))));
            out.push(row("opacity", "See-through", "eye", inst(), |s| vec![f_or(s, "opacity", f64::NAN)], |v| format!("{}%", pct(v[0]))));
            out.push(row(
                "tint",
                "Tint",
                "palette",
                inst(),
                |s| match s.get("tint").filter(|t| truthy(Some(t))) {
                    Some(t) => vec![f_or(t, "amount", f64::NAN), hex_number(s_or_empty(t, "color"))],
                    None => vec![0.0, 0.0],
                },
                |v| format!("{}%", pct(v[0])),
            ));
            out.push(row(
                "trim",
                "Draw on",
                "draw-on",
                trim_lists(doc, layer),
                |sh| {
                    let t = trim_of(sh);
                    vec![t.map_or(0.0, |t| f_or(t, "start", 0.0)), t.map_or(100.0, |t| f_or(t, "end", 100.0)), t.map_or(0.0, |t| f_or(t, "offset", 0.0))]
                },
                |v| format!("draws {}", trim_words(clean_trim(&json!({ "start": v[0], "end": v[1], "offset": v[2] })).as_ref())),
            ));
            out
        }
        _ => Vec::new(),
    }
}

/// `parseInt(color.replace('#', '').slice(0, 6), 16) || 0`.
fn hex_number(color: &str) -> f64 {
    let t: String = color.replacen('#', "", 1).chars().take(6).collect();
    let digits: String = t.chars().take_while(char::is_ascii_hexdigit).collect();
    if digits.is_empty() { 0.0 } else { u64::from_str_radix(&digits, 16).map_or(0.0, |n| n as f64) }
}

/// The rows of property keys a layer has: those with something that changes, each key moving on its own.
fn row_tracks(doc: &Value, layer: &Value) -> Vec<Track> {
    let id = s_or_empty(layer, "id");
    layer_rows(doc, layer)
        .into_iter()
        .filter(|r| r.holders.iter().any(|l| l.as_ref().is_some_and(|l| !l.is_empty())))
        .filter_map(|r| cel_track(layer, &r, &|c| prop_ref(id, &r.id, s_or_empty(c, "id"))))
        .collect()
}

/// A morph row: the keys that melt into the next one, and the ones they melt into.
fn shape_track(layer: &Value) -> Option<Track> {
    let cels = list(layer, "cels");
    let id = s_or_empty(layer, "id");
    let mut keys: Vec<TrackKey> = Vec::new();
    let mut spans = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for (i, c) in cels.iter().enumerate() {
        let Some(tw) = c.get("tween").filter(|t| s(t, "kind") == Some("shape")) else { continue };
        let n = next_key(layer, i);
        for k in std::iter::once(i).chain(n) {
            if seen.insert(k) {
                keys.push(TrackKey { frame: f(&cels[k], "start"), r#ref: cel_ref(id, s_or_empty(&cels[k], "id")), value: "shape".into() });
            }
        }
        if let Some(n) = n {
            spans.push(TrackSpan { from: f(c, "start"), to: f(&cels[n], "start"), kind: SpanKind::Shape, ease: tw.get("ease").cloned(), slice: None });
        }
    }
    if keys.is_empty() {
        return None;
    }
    keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(std::cmp::Ordering::Equal));
    Some(Track { id: "shape".into(), label: "Shape (morph)".into(), icon: "morph".into(), keys, spans })
}

/// The effect kinds' names, as the Electron app words them (written by `test/native/timeline.gen.test.ts`).
static EFFECTS: &str = include_str!("../../../../../data/timeline/effects.json");

fn effects_table() -> &'static Value {
    static T: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    T.get_or_init(|| serde_json::from_str(EFFECTS).expect("effects.json"))
}

fn effect_track(layer: &Value, e: &Value, n: usize) -> Option<Track> {
    let keys_in = list(e, "keys");
    if keys_in.is_empty() {
        return None;
    }
    let id = s_or_empty(layer, "id");
    let info = effects_table().get(s_or_empty(e, "kind"));
    let label = info.and_then(|i| s(i, "label")).unwrap_or("").to_string();
    let keys: Vec<TrackKey> = keys_in
        .iter()
        .map(|k| {
            let frame = f(k, "frame");
            let words: Vec<String> = k.get("values").and_then(Value::as_object).into_iter().flatten().take(3).map(|(name, v)| format!("{} {}", info.and_then(|i| i.get("params")).and_then(|p| s(p, name)).unwrap_or(name), r1(v.as_f64().unwrap_or(f64::NAN)))).collect();
            TrackKey { frame, r#ref: fx_ref(id, s_or_empty(e, "id"), frame), value: words.join(", ") }
        })
        .collect();
    let spans = keys.windows(2).map(|w| TrackSpan { from: w[0].frame, to: w[1].frame, kind: SpanKind::Even, ease: None, slice: None }).collect();
    Some(Track { id: format!("fx-{}", s_or_empty(e, "id")), label: if n > 1 { format!("{label} {n}") } else { label }, icon: "effects".into(), keys, spans })
}

/// Every property row a layer has, in a steady order. Empty when nothing on it changes over time.
pub fn layer_tracks(doc: &Value, layer: &Value) -> Vec<Track> {
    let mut tracks = row_tracks(doc, layer);
    if s(layer, "kind") == Some("vector") {
        tracks.extend(shape_track(layer));
    }
    let mut count: std::collections::HashMap<&str, usize> = Default::default();
    for e in list(layer, "effects") {
        let n = count.entry(s_or_empty(e, "kind")).or_insert(0);
        *n += 1;
        tracks.extend(effect_track(layer, e, *n));
    }
    tracks
}

/// [`layer_tracks`] for the layers `which` of the document, in that order. The layers are independent, so with enough of them they are
/// worked out on all the cores (the answer is the same as one after another).
pub fn tracks_of_layers(doc: &Value, layers: &[Value], which: &[usize]) -> Vec<Vec<Track>> {
    use rayon::prelude::*;
    /// Fewer layers than this are quicker one after another than the hand-over to other threads.
    const PARALLEL_FROM: usize = 4;
    if which.len() < PARALLEL_FROM {
        return which.iter().map(|&i| layer_tracks(doc, &layers[i])).collect();
    }
    which.par_iter().map(|&i| layer_tracks(doc, &layers[i])).collect()
}

/// Every key ref on a layer's own row (its drawing keys).
pub fn layer_key_refs(layer: &Value) -> Vec<KeyRef> {
    let id = s_or_empty(layer, "id");
    list(layer, "cels").iter().map(|c| cel_ref(id, s_or_empty(c, "id"))).collect()
}

/// The frame a key sits on right now, or None when it's gone.
pub fn key_frame(doc: &Value, key: &str) -> Option<f64> {
    let p = parse_ref(key)?;
    let layers = list(doc, "layers");
    let find = |id: &str| layers.iter().find(|l| s(l, "id") == Some(id));
    match p {
        ParsedRef::Cel { layer_id, cel_id } | ParsedRef::Prop { layer_id, cel_id, .. } => list(find(&layer_id)?, "cels").iter().find(|c| s(c, "id") == Some(cel_id.as_str())).map(|c| f(c, "start")),
        ParsedRef::Fx { layer_id, effect_id, frame } => {
            let e = list(find(&layer_id)?, "effects").iter().find(|x| s(x, "id") == Some(effect_id.as_str()))?;
            list(e, "keys").iter().any(|k| f(k, "frame") == frame).then_some(frame)
        }
    }
}
