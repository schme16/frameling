//! Keeping both: what the other version made of something both changed goes on a hidden layer of its own, just above the
//! layer it belongs to, with a note on the canvas. And the words for everything a join had to decide.

use super::join::{layer_lists, list, num, text, Join};
use super::plan::key_of;
use crate::load::js::Obj;
use crate::load::Blobs;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// What goes after a layer's name for the other version's layer.
pub const OTHER: &str = "(other version)";
/// The layer for what no frame shows (a tile's picture).
pub const LOOSE: &str = "Other version";
/// Who the notes are from.
const BY: &str = "Frameling";

struct KeptCel {
    start: f64,
    length: f64,
    drawing: Value,
    /// The whole drawing, not only the shapes that clashed.
    whole: bool,
}

/// The symbol (if in one), the layer (none for what no frame shows), and the kind of layer.
type Group = (Option<String>, Option<String>, String);

fn kind_of(drawing: &Value) -> String {
    text(drawing, "kind").unwrap_or("vector").to_string()
}

/// Every id a document uses, so a new one never meets an old one.
fn ids_of(v: &Value, out: &mut HashSet<String>) {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if k == "id" {
                    if let Value::String(s) = x {
                        out.insert(s.clone());
                    }
                }
                ids_of(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| ids_of(x, out)),
        _ => {}
    }
}

/// An id for the other version of the thing with this id: the same, with an `o` after it (more if that is taken).
fn fresh(taken: &mut HashSet<String>, id: &str) -> String {
    let mut s = format!("{id}o");
    while !taken.insert(s.clone()) {
        s.push('o');
    }
    s
}

fn rename_blobs(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::Object(o) => {
            if o.len() == 1 && o.get("$blob").and_then(Value::as_str) == Some(from) {
                o.insert("$blob".into(), Value::String(to.to_string()));
                return;
            }
            o.values_mut().for_each(|x| rename_blobs(x, from, to));
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rename_blobs(x, from, to)),
        _ => {}
    }
}

fn find_layer<'x>(doc: &'x Value, symbol: &Option<String>, layer: &str) -> Option<&'x Value> {
    layer_lists(doc).into_iter().find(|(s, _)| s == symbol).and_then(|(_, l)| l.iter().find(|x| text(x, "id") == Some(layer)))
}

fn layers_mut<'x>(doc: &'x mut Value, symbol: &Option<String>) -> Option<&'x mut Vec<Value>> {
    let inside = symbol.as_ref().is_some_and(|s| doc.get("symbols").and_then(|m| m.get(s)).and_then(|m| m.get("layers")).is_some_and(Value::is_array));
    let holder = if inside { doc.get_mut("symbols")?.get_mut(symbol.as_ref()?)? } else { doc };
    holder.as_object_mut()?.entry("layers").or_insert_with(|| json!([])).as_array_mut()
}

/// "frame 3", "frames 3, 9 and 12", counted from 1 as the timeline counts.
fn frames(starts: &[f64]) -> String {
    let n: Vec<String> = starts.iter().map(|s| format!("{}", *s as i64 + 1)).collect();
    match n.len() {
        0 => String::new(),
        1 => format!("frame {}", n[0]),
        2..=6 => format!("frames {} and {}", n[..n.len() - 1].join(", "), n[n.len() - 1]),
        _ => format!("frames {} and {} more", n[..6].join(", "), n.len() - 6),
    }
}

fn add_note(doc: &mut Value, taken: &mut HashSet<String>, words: &str, frame: Option<f64>, nth: usize) {
    let (w, h) = (num(doc.get("width")), num(doc.get("height")));
    let mut note = Obj::new();
    note.insert("id".into(), Value::String(fresh(taken, "njoined")));
    note.insert("x".into(), json!((w / 2.0).round()));
    note.insert("y".into(), json!((h / 2.0).round() + 28.0 * nth as f64));
    note.insert("text".into(), Value::String(words.to_string()));
    if let Some(f) = frame {
        note.insert("pin".into(), "frame".into());
        note.insert("frame".into(), json!(f));
    }
    note.insert("by".into(), BY.into());
    if let Some(o) = doc.as_object_mut() {
        if let Some(notes) = o.entry("notes").or_insert_with(|| json!([])).as_array_mut() {
            notes.push(Value::Object(note));
        }
    }
}

/// Puts theirs of every true clash on hidden layers, says so in `clashes`, and leaves a note on each frame it happened on.
pub(super) fn keep_both(j: &Join, doc: &mut Value, blobs: &mut Blobs, clashes: &mut Vec<String>) {
    if j.whole.is_empty() && j.partial.is_empty() && j.displaced.is_empty() {
        return;
    }
    let theirs = &j.b.doc;
    let their_drawings = theirs.get("drawings").and_then(Value::as_object);
    let their = |id: &str| their_drawings.and_then(|m| m.get(id));
    let mut groups: BTreeMap<Group, Vec<KeptCel>> = BTreeMap::new();
    // Frames of theirs that lost their place to ours.
    for (symbol, layer, cels) in &j.displaced {
        let kind = find_layer(theirs, symbol, layer).and_then(|l| text(l, "kind")).unwrap_or("vector").to_string();
        for c in cels {
            if let Some(d) = text(c, "drawingId").and_then(their) {
                groups.entry((symbol.clone(), Some(layer.clone()), kind.clone())).or_default().push(KeptCel { start: num(c.get("start")), length: num(c.get("length")).max(1.0), drawing: d.clone(), whole: true });
            }
        }
    }
    // Drawings both changed, on every frame theirs shows them.
    let mut shown: HashSet<&str> = HashSet::new();
    for (symbol, layers) in layer_lists(theirs) {
        for l in layers {
            let (Some(layer), kind) = (text(l, "id"), text(l, "kind").unwrap_or("vector")) else { continue };
            for c in list(l.get("cels")) {
                let Some(id) = text(c, "drawingId") else { continue };
                let kept = if j.whole.iter().any(|w| w == id) {
                    their(id).map(|d| (d.clone(), true))
                } else {
                    j.partial.iter().find(|(p, _)| p == id).map(|(_, shapes)| (json!({"id": id, "kind": "vector", "shapes": shapes}), false))
                };
                if let Some((drawing, whole)) = kept {
                    shown.insert(id);
                    groups.entry((symbol.clone(), Some(layer.to_string()), kind.to_string())).or_default().push(KeptCel { start: num(c.get("start")), length: num(c.get("length")).max(1.0), drawing, whole });
                }
            }
        }
    }
    // What no frame shows (a tile's picture): a layer of their own, a frame each.
    for id in j.whole.iter().chain(j.partial.iter().map(|(id, _)| id)) {
        if shown.contains(id.as_str()) {
            continue;
        }
        let drawing = match j.partial.iter().find(|(p, _)| p == id) {
            Some((_, shapes)) => json!({"id": id, "kind": "vector", "shapes": shapes}),
            None => match their(id) {
                Some(d) => d.clone(),
                None => continue,
            },
        };
        let cels = groups.entry((None, None, kind_of(&drawing))).or_default();
        cels.push(KeptCel { start: cels.len() as f64, length: 1.0, drawing, whole: true });
    }

    let mut taken = HashSet::new();
    ids_of(doc, &mut taken);
    ids_of(theirs, &mut taken);
    let mut nth = 0;
    for ((symbol, layer, kind), mut cels) in groups {
        // One to a place: a whole drawing before a few shapes of it, the first before the rest.
        cels.sort_by(|x, y| x.start.total_cmp(&y.start).then(y.whole.cmp(&x.whole)));
        let mut end = f64::NEG_INFINITY;
        cels.retain(|c| {
            let free = c.start >= end;
            if free {
                end = c.start + c.length;
            }
            free
        });
        let source = layer.as_ref().and_then(|l| find_layer(theirs, &symbol, l));
        let source_name = source.and_then(|l| text(l, "name")).unwrap_or("Layer").to_string();
        let name = if layer.is_some() { format!("{source_name} {OTHER}") } else { LOOSE.to_string() };
        let mut made = Obj::new();
        made.insert("id".into(), Value::String(fresh(&mut taken, layer.as_deref().unwrap_or("lother"))));
        made.insert("name".into(), Value::String(name.clone()));
        made.insert("kind".into(), Value::String(kind));
        if let Some(size) = source.and_then(|l| l.get("pixelSize")) {
            made.insert("pixelSize".into(), size.clone());
        }
        made.insert("visible".into(), Value::Bool(false));
        made.insert("locked".into(), Value::Bool(false));
        made.insert("opacity".into(), json!(1));
        if let Some(folder) = source.and_then(|l| text(l, "folder")).filter(|f| doc.get("folders").and_then(|m| m.get(*f)).is_some()) {
            made.insert("folder".into(), Value::String(folder.to_string()));
        }
        let mut made_cels = Vec::with_capacity(cels.len());
        let starts: Vec<f64> = cels.iter().map(|c| c.start).collect();
        for c in cels {
            let old = text(&c.drawing, "id").unwrap_or("d").to_string();
            let new = fresh(&mut taken, &old);
            let mut drawing = c.drawing;
            let (from, to) = (format!("drawing:{old}"), format!("drawing:{new}"));
            rename_blobs(&mut drawing, &from, &to);
            if let Some(bytes) = j.b.blobs.get_shared(&from) {
                blobs.insert(to, bytes.clone());
            }
            if let Some(o) = drawing.as_object_mut() {
                o.insert("id".into(), Value::String(new.clone()));
            }
            if let Some(m) = doc.as_object_mut().and_then(|o| o.entry("drawings").or_insert_with(|| json!({})).as_object_mut()) {
                m.insert(new.clone(), drawing);
            }
            made_cels.push(json!({"id": fresh(&mut taken, &format!("c{new}")), "start": c.start, "length": c.length, "drawingId": new}));
        }
        made.insert("cels".into(), Value::Array(made_cels));
        // Just above the layer it belongs to (the end of the list is the top).
        if let Some(layers) = layers_mut(doc, &symbol) {
            let at = layer.as_ref().and_then(|l| layers.iter().position(|x| text(x, "id") == Some(l.as_str()))).map_or(layers.len(), |i| i + 1);
            layers.insert(at, Value::Object(made));
        }
        let inside = symbol.as_ref().and_then(|s| doc.get("symbols")?.get(s)).and_then(|s| text(s, "name")).map(|n| format!("In the symbol \u{2018}{n}\u{2019}: ")).unwrap_or_default();
        let (said, note) = if layer.is_some() {
            (
                format!("{inside}{source_name}, {}: changed in both versions. Yours is in place; the other version is on the hidden layer \u{2018}{name}\u{2019}.", frames(&starts)),
                format!("Both versions changed this ({source_name}, {}). Yours is in place. The other version is on the hidden layer \u{2018}{name}\u{2019}: show it to compare, keep what you want, then delete that layer.", frames(&starts)),
            )
        } else {
            (
                format!("{} that no frame shows (a tile, say) changed in both versions. Yours is in place; the other version is on the hidden layer \u{2018}{name}\u{2019}.", if starts.len() == 1 { "A drawing".to_string() } else { format!("{} drawings", starts.len()) }),
                format!("Both versions changed a drawing no frame shows (a tile, say). Yours is in place. The other version is on the hidden layer \u{2018}{name}\u{2019}, a frame each."),
            )
        };
        clashes.push(said);
        // A frame's note shows on that frame of the main timeline; inside a symbol the note is for the whole page.
        let pin = (symbol.is_none() && layer.is_some()).then(|| starts.first().copied()).flatten();
        add_note(doc, &mut taken, &note, pin, nth);
        nth += 1;
    }
}

/// The name a thing goes by, in quotes, when it has one.
fn named(v: &Value) -> Option<String> {
    text(v, "name").filter(|n| !n.trim().is_empty()).map(|n| format!("\u{2018}{n}\u{2019}"))
}

/// Where a drawing is shown: "‘Ink’, frame 5".
fn where_shown(doc: &Value, drawing: &str) -> Option<String> {
    for (_, layers) in layer_lists(doc) {
        for l in layers {
            if let Some(c) = list(l.get("cels")).iter().find(|c| text(c, "drawingId") == Some(drawing)) {
                return Some(format!("{}, {}", named(l).unwrap_or_else(|| "a layer".into()), frames(&[num(c.get("start"))])));
            }
        }
    }
    None
}

/// A place in the document, in words: "‘Ink’ > name", "a shape on ‘Ink’, frame 5", "frame 3 of ‘Ink’".
fn describe(path: &[String], doc: &Value) -> String {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    if let ["drawings", id, rest @ ..] = p.as_slice() {
        let place = where_shown(doc, id).map(|w| format!(" on {w}")).unwrap_or_default();
        return match rest {
            [] => format!("the drawing{place}"),
            ["shapes"] => format!("the shapes{place}"),
            ["shapes", _] => format!("a shape{place}"),
            [field, ..] => format!("the drawing{place} ({field})"),
        };
    }
    let mut parts: Vec<String> = Vec::new();
    let mut cur = Some(doc);
    for (i, seg) in p.iter().enumerate() {
        let next = match cur {
            Some(Value::Object(m)) => m.get(*seg),
            Some(Value::Array(l)) => l.iter().find(|v| key_of(v).as_deref() == Some(*seg)),
            _ => None,
        };
        let is_thing = matches!(cur, Some(Value::Array(_))) || next.is_some_and(|n| text(n, "id") == Some(*seg));
        if is_thing && i > 0 && p[i - 1] == "cels" {
            parts.pop();
            let layer = parts.pop().unwrap_or_else(|| "a layer".into());
            parts.push(match next {
                Some(c) => format!("{} of {layer}", frames(&[num(c.get("start"))])),
                None => format!("a frame of {layer}"),
            });
        } else if is_thing {
            parts.push(next.and_then(named).unwrap_or_else(|| seg.to_string()));
        } else {
            parts.push(seg.to_string());
        }
        cur = next;
    }
    // "layers > ‘Ink’ > name" reads better without the list's own name.
    parts.retain(|x| !matches!(x.as_str(), "layers" | "symbols" | "folders" | "swatches" | "clips" | "markers" | "notes" | "artboards"));
    if parts.is_empty() {
        p.join(" > ")
    } else {
        parts.join(" > ")
    }
}

/// The words for the settings both changed (ours kept), the things one deleted and the other changed (kept), and the lists
/// both put in order (ours kept), with one note on the canvas for what was left out of theirs.
pub(super) fn say_the_rest(j: &Join, doc: &mut Value, clashes: &mut Vec<String>) {
    let mut seen: HashSet<String> = HashSet::new();
    let mut dropped: Vec<String> = Vec::new();
    for p in &j.kept_ours {
        let what = describe(p, doc);
        if seen.insert(format!("k{what}")) {
            clashes.push(format!("Both versions changed {what}. Yours was kept."));
            dropped.push(what);
        }
    }
    for p in &j.reordered {
        let what = describe(p, doc);
        if seen.insert(format!("o{what}")) {
            clashes.push(format!("Both versions changed the order of {what}. Yours was kept."));
            dropped.push(format!("the order of {what}"));
        }
    }
    for p in &j.revived {
        let what = describe(p, doc);
        // A frame and its drawing go together: said once.
        let what = what.strip_prefix("the drawing on ").map(|w| w.to_string()).unwrap_or(what);
        let key = what.replace(" of ", ", ");
        if seen.insert(format!("r{key}")) && seen.insert(format!("r{what}")) {
            clashes.push(format!("One version deleted {what} and the other changed it. It was kept."));
        }
    }
    if !dropped.is_empty() {
        let more = dropped.len().saturating_sub(6);
        let mut words = format!("Joined from two versions. Both changed {}", dropped[..dropped.len().min(6)].join("; "));
        if more > 0 {
            words.push_str(&format!("; and {more} more"));
        }
        words.push_str(". Yours was kept.");
        let mut taken = HashSet::new();
        ids_of(doc, &mut taken);
        let nth = list(doc.get("notes")).iter().filter(|n| text(n, "by") == Some(BY)).count();
        add_note(doc, &mut taken, &words, None, nth);
    }
}
