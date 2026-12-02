//! Keeping the selection while the playhead moves or after Undo and Redo: a port of `src/core/followSelection.ts`.
//!
//! A new key on a layer is a copy of the one before with new shape ids, so a selection by id would be lost the moment
//! the playhead crosses into it. Each copy remembers where it came from (`origin`), so the same shape is found in every
//! key. Old documents have no `origin`: there the shape at the same place in the list stands in, and a jump over
//! several keys walks through the keys in between.

use fl_format::packed::Drawing;
use serde_json::Value;

use crate::doc::{cel_at, find_layer, layers, num};

/// One selected shape, described so it can be found again in any key.
#[derive(Debug, Clone, PartialEq)]
pub struct Followed {
    pub lineage: String,
    /// Where it sat in the key it was picked in, for documents without lineage.
    pub at: usize,
    pub kind: String,
    /// It had no `origin` of its own.
    pub legacy: bool,
    /// How many shapes that key had.
    pub of: usize,
}

/// What the selection stands for across keys. `shown` is the selection it produced; while the selection is still
/// that, the memory holds (shapes missing from one key come back when the playhead returns).
#[derive(Debug, Clone, PartialEq)]
pub struct FollowMemory {
    pub shown: Vec<String>,
    pub wanted: Vec<Followed>,
    /// Selected ids that are not shapes of the key (kept as they are).
    pub other: Vec<String>,
}

fn shapes(d: &Value) -> &[Value] {
    d.get("shapes").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn sid(s: &Value) -> &str {
    s.get("id").and_then(Value::as_str).unwrap_or("")
}

fn origin(s: &Value) -> Option<&str> {
    s.get("origin").and_then(Value::as_str)
}

/// The id every copy of a shape shares: its `origin`, or its own id when it is the first of its line.
pub fn shape_lineage(s: &Value) -> &str {
    origin(s).unwrap_or_else(|| sid(s))
}

fn describe(d: &Value, selection: &[String]) -> (Vec<Followed>, Vec<String>) {
    let list = shapes(d);
    let mut wanted = Vec::new();
    let mut other = Vec::new();
    for id in selection {
        match list.iter().position(|s| sid(s) == id) {
            None => other.push(id.clone()),
            Some(i) => wanted.push(Followed {
                lineage: shape_lineage(&list[i]).to_string(),
                at: i,
                kind: list[i].get("type").and_then(Value::as_str).unwrap_or("").to_string(),
                legacy: origin(&list[i]).is_none(),
                of: list.len(),
            }),
        }
    }
    (wanted, other)
}

/// The ids of the shapes in `d` that `wanted` stands for (shapes this key has no copy of are left out).
pub fn resolve_followed(d: &Value, wanted: &[Followed], positional: bool) -> Vec<String> {
    let list = shapes(d);
    let mut claimed = vec![false; list.len()];
    let has_lineage = !positional || list.iter().any(|s| origin(s).is_some());
    let mut out = Vec::new();
    for w in wanted {
        let mut i = list.iter().enumerate().position(|(k, s)| !claimed[k] && shape_lineage(s) == w.lineage);
        if i.is_none() && w.legacy && !has_lineage && list.len() == w.of && list.get(w.at).and_then(|s| s.get("type")).and_then(Value::as_str) == Some(w.kind.as_str()) && !claimed[w.at] {
            i = Some(w.at);
        }
        let Some(i) = i else { continue };
        claimed[i] = true;
        out.push(sid(&list[i]).to_string());
    }
    out
}

fn is_vector(d: &Value) -> bool {
    d.get("kind").and_then(Value::as_str) == Some("vector")
}

fn drawing<'a>(doc: &'a Value, cel: &Value) -> Option<Drawing<'a>> {
    fl_format::packed::drawing(doc, cel.get("drawingId")?.as_str()?)
}

fn resolve_across(doc: &Value, layer: &Value, a: Option<usize>, b: usize, db: &Value, wanted: &[Followed]) -> Vec<String> {
    let positional = doc.get("lineage").and_then(Value::as_bool) != Some(true);
    let direct = resolve_followed(db, wanted, positional);
    if !positional || direct.len() == wanted.len() {
        return direct;
    }
    let cels = layer.get("cels").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    // Sorted by start, keeping the order of equal starts, as Array.prototype.sort does.
    let mut order: Vec<usize> = (0..cels.len()).collect();
    order.sort_by(|&x, &y| num(&cels[x], "start").partial_cmp(&num(&cels[y], "start")).unwrap_or(std::cmp::Ordering::Equal));
    let i = a.and_then(|a| order.iter().position(|&k| k == a));
    let j = order.iter().position(|&k| k == b);
    let (Some(i), Some(j)) = (i, j) else { return direct };
    if i.abs_diff(j) < 2 {
        return direct;
    }
    let stops: Vec<usize> = if i < j { order[i + 1..j].to_vec() } else { order[j + 1..i].iter().rev().copied().collect() };
    let mut steps: Vec<Drawing> = Vec::new();
    for c in stops {
        if let Some(d) = drawing(doc, &cels[c]) {
            if is_vector(&d) && !steps.last().is_some_and(|l| std::ptr::eq(&**l, &*d)) {
                steps.push(d);
            }
        }
    }
    let mut out: Vec<String> = Vec::new();
    for w in wanted {
        let own = resolve_followed(db, std::slice::from_ref(w), positional).into_iter().next();
        let mut id = own.filter(|o| !out.contains(o));
        if id.is_none() {
            let mut cur = w.clone();
            for d in &steps {
                if let Some(hit) = resolve_followed(d, std::slice::from_ref(&cur), positional).into_iter().next() {
                    cur = describe(d, &[hit]).0.remove(0);
                }
            }
            id = resolve_followed(db, &[cur], positional).into_iter().find(|x| !out.contains(x));
        }
        if let Some(id) = id {
            out.push(id);
        }
    }
    out
}

/// The layer `layer_id` names, or the top one.
fn layer_or_top<'a>(doc: &'a Value, layer_id: Option<&str>) -> Option<&'a Value> {
    find_layer(doc, layer_id).or_else(|| layers(doc).last())
}

/// `undefined` when there is no layer, `null` when the frame has no vector key.
fn vector_at<'a>(doc: &'a Value, layer_id: Option<&str>, frame: f64) -> Option<Option<Drawing<'a>>> {
    let layer = layer_or_top(doc, layer_id)?;
    let Some(cel) = cel_at(layer, frame) else { return Some(None) };
    Some(drawing(doc, &layer["cels"][cel]).filter(|d| is_vector(d)))
}

/// The selection to use on frame `to` instead of `selection`, or None when it stays as it is.
pub fn follow_selection(doc: &Value, layer_id: Option<&str>, selection: &[String], from: f64, to: f64, memory: Option<&FollowMemory>) -> Option<(Vec<String>, FollowMemory)> {
    if from == to {
        return None;
    }
    let layer = layer_or_top(doc, layer_id)?;
    let a = cel_at(layer, from);
    let b = cel_at(layer, to);
    if let (Some(a), Some(b)) = (a, b) {
        if layer["cels"][a].get("drawingId") == layer["cels"][b].get("drawingId") {
            return None;
        }
    }
    let mem = match memory {
        Some(m) if m.shown == selection => m.clone(),
        _ => {
            let da = vector_at(doc, layer_id, from).flatten()?;
            if selection.is_empty() {
                return None;
            }
            let (wanted, other) = describe(&da, selection);
            FollowMemory { shown: selection.to_vec(), wanted, other }
        }
    };
    if mem.wanted.is_empty() {
        return None;
    }
    let db = vector_at(doc, layer_id, to).flatten();
    let mut next = match (db, b) {
        (Some(db), Some(b)) => resolve_across(doc, layer, a, b, &db, &mem.wanted),
        _ => Vec::new(),
    };
    next.extend(mem.other.iter().cloned());
    if next == selection {
        return None;
    }
    let memory = FollowMemory { shown: next.clone(), ..mem };
    Some((next, memory))
}

/// The part of `selection` that still exists after Undo or Redo: shapes on the key showing at `frame` on any layer.
pub fn existing_selection(doc: &Value, layer_id: Option<&str>, frame: f64, selection: &[String]) -> Vec<String> {
    if selection.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<Drawing> = Vec::new();
    found.extend(vector_at(doc, layer_id, frame).flatten());
    for l in layers(doc) {
        if let Some(c) = cel_at(l, frame) {
            found.extend(drawing(doc, &l["cels"][c]).filter(|d| is_vector(d)));
        }
    }
    let here: std::collections::HashSet<&str> = found.iter().flat_map(|d| shapes(d)).map(sid).collect();
    selection.iter().filter(|id| here.contains(id.as_str())).cloned().collect()
}
