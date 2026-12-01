//! What the Drawings panel lists (`src/core/clipScope.ts`): the distinct pictures of the clip you are working in, each once however
//! long it is held, with the names on them. Pure; held to the goldens `timeline-edit/core` has for `clipScope.*`.

use crate::app::canvas::onion::{clip_at_frame, Span};
use fl_doc::jv::{f, has, list, s, s_or_empty};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

/// One drawing on one layer, with its name if it has one.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingRef {
    pub layer_id: String,
    pub layer_name: String,
    pub cel_id: String,
    /// Where it starts.
    pub frame: f64,
    pub name: Option<String>,
}

impl DrawingRef {
    #[cfg(test)]
    pub fn to_value(&self) -> Value {
        let mut v = json!({"layerId": self.layer_id, "layerName": self.layer_name, "celId": self.cel_id, "frame": self.frame});
        if let Some(n) = &self.name {
            v["name"] = Value::String(n.clone());
        }
        v
    }
}

/// One picture of the clip: a frame where something new appears (any layer starts a drawing), up to the next such frame.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyFrame {
    /// The frame it starts on.
    pub frame: f64,
    /// The last frame it holds before the next picture (or the end of the span).
    pub end: f64,
    /// Every drawing that starts here, topmost layer first.
    pub starts: Vec<DrawingRef>,
    /// The named ones among them.
    pub named: Vec<DrawingRef>,
}

impl KeyFrame {
    #[cfg(test)]
    pub fn to_value(&self) -> Value {
        json!({"frame": self.frame, "end": self.end, "starts": self.starts.iter().map(DrawingRef::to_value).collect::<Vec<_>>(), "named": self.named.iter().map(DrawingRef::to_value).collect::<Vec<_>>()})
    }
}

/// `workingClip`: the clip you are working in: the one picked on the timeline, or else the one the playhead is in.
pub fn working_clip<'a>(doc: &'a Value, frame: f64, picked: Option<&str>) -> Option<&'a Value> {
    let p = picked.and_then(|id| list(doc, "clips").iter().find(|c| s(c, "id") == Some(id)));
    p.or_else(|| clip_at_frame(doc, frame, None))
}

/// `keyFrames`: the distinct pictures in a span, each once, however long it is held. Held frames are skipped, so a clip at 100 fps is a
/// handful of pictures and not thousands. With no span it is the whole animation. A picture that was already showing when the span
/// begins (a drawing held in from before the clip) counts as one at the first frame.
pub fn key_frames(doc: &Value, span: Option<Span>) -> Vec<KeyFrame> {
    let len = f(doc, "length");
    let from = span.map_or(0.0, |s| s.start.max(0.0));
    let to = span.map_or(len - 1.0, |s| (len - 1.0).min(s.end));
    if to < from {
        return Vec::new();
    }
    let mut at: Vec<KeyFrame> = Vec::new();
    // Layers whose cels make a picture: visible, and not the camera (a camera move is not a new drawing).
    let layers: Vec<&Value> = list(doc, "layers").iter().filter(|l| has(l, "visible") && s(l, "kind") != Some("camera")).collect();
    // Topmost layer first: layers are listed bottom to top.
    for layer in layers.iter().rev() {
        let mut held = false;
        for c in list(layer, "cels") {
            let start = f(c, "start");
            if start > to {
                break;
            }
            if start < from {
                if start + f(c, "length") > from {
                    held = true;
                }
                continue;
            }
            let name = s(c, "name").filter(|n| !n.is_empty()).map(str::to_string);
            let r = DrawingRef { layer_id: s_or_empty(layer, "id").into(), layer_name: s_or_empty(layer, "name").into(), cel_id: s_or_empty(c, "id").into(), frame: start, name };
            let k = match at.iter().position(|k| k.frame == start) {
                Some(i) => i,
                None => {
                    at.push(KeyFrame { frame: start, end: to, starts: Vec::new(), named: Vec::new() });
                    at.len() - 1
                }
            };
            if r.name.is_some() {
                at[k].named.push(r.clone());
            }
            at[k].starts.push(r);
        }
        // Carried in from before the span: it is on screen at the first frame, so the first frame is a picture.
        if held && !at.iter().any(|k| k.frame == from) {
            at.push(KeyFrame { frame: from, end: to, starts: Vec::new(), named: Vec::new() });
        }
    }
    at.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(std::cmp::Ordering::Equal));
    for i in 0..at.len() {
        at[i].end = if i + 1 < at.len() { at[i + 1].frame - 1.0 } else { to };
    }
    at
}

/// `keyHolds`: whether a picture is on screen at `frame`.
pub fn key_holds(k: &KeyFrame, frame: f64) -> bool {
    frame >= k.frame && frame <= k.end
}

/// `keyLabel`: the name to put under a picture: the active layer's drawing if it is named, else the topmost named one, else none.
pub fn key_label(k: &KeyFrame, active: Option<&str>) -> String {
    let mine = active.and_then(|a| k.named.iter().find(|n| n.layer_id == a));
    mine.or(k.named.first()).and_then(|n| n.name.clone()).unwrap_or_default()
}

/// `keyMatches`: whether a picture matches what was typed in the filter: every word starts a word of one of its names or layers.
pub fn key_matches(k: &KeyFrame, query: &str) -> bool {
    let q = query.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.is_empty() {
        return true;
    }
    let hay: Vec<String> = k.named.iter().flat_map(|n| [n.name.clone().unwrap_or_default(), n.layer_name.clone()]).collect::<Vec<_>>().join(" ").to_lowercase().split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit())).filter(|w| !w.is_empty()).map(str::to_string).collect();
    words.iter().all(|w| hay.iter().any(|h| h.starts_with(w)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn cases() -> Vec<Value> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../goldens/timeline-edit/core.json.gz");
        let bytes = std::fs::read(path).expect("the golden");
        let mut text = String::new();
        flate2::read::GzDecoder::new(&bytes[..]).read_to_string(&mut text).unwrap();
        serde_json::from_str::<Value>(&text).unwrap().as_array().unwrap().iter().filter(|c| s(c, "fn").is_some_and(|n| n.starts_with("clipScope."))).cloned().collect()
    }

    fn span_of(v: &Value) -> Option<Span> {
        v.as_object().map(|_| Span { start: f(v, "start"), end: f(v, "end") })
    }

    fn same(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
            (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
            (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w))),
            _ => a == b,
        }
    }

    #[test]
    fn the_pictures_of_a_clip_match_today() {
        let all = cases();
        assert!(all.len() > 60, "expected the clipScope cases, found {}", all.len());
        for c in &all {
            let doc = &c["doc"];
            let args = c["args"].as_array().unwrap();
            let got = match s_or_empty(c, "fn") {
                "clipScope.keyFrames" => Value::Array(key_frames(doc, span_of(&args[0])).iter().map(KeyFrame::to_value).collect()),
                "clipScope.keyMatches" => Value::Array(key_frames(doc, None).iter().map(|k| Value::Bool(key_matches(k, args[0].as_str().unwrap()))).collect()),
                "clipScope.keyLabel" => Value::Array(key_frames(doc, None).iter().map(|k| Value::String(key_label(k, args[0].as_str()))).collect()),
                "clipScope.workingClip" => working_clip(doc, f(&json!({"v": args[0]}), "v"), args[1].as_str()).and_then(|c| s(c, "id")).map_or(Value::Null, |i| Value::String(i.into())),
                other => panic!("{other}"),
            };
            assert!(same(&got, &c["ret"]), "{} {}: got {got}, today's {}", c["fn"], c["args"], c["ret"]);
        }
    }
}
