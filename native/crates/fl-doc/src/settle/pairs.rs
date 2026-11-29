//! `src/timeline/pairs.ts` and the parts of `src/core/pairs.ts` it uses: keeps the two halves of a pair (a vector layer
//! and a pixel layer) in step. The same keys in the same places with the same holds, and the same cel offset.
//!
//! One settler runs after every change to the document, so every way of changing cels keeps it without each one having
//! to know. The half that changed leads and the other follows. The settler never throws art away that it cannot match:
//! the follower only gets blank keys added, keys moved or stretched with the leader, and its keys removed when the
//! leader's key is gone.
//!
//! Where it differs from the TypeScript: "did this layer's cels change" is asked of the values (the TypeScript asks if
//! the object is the same one), which only differs for a change that puts back an equal copy.

use std::collections::HashMap;

use fl_format::patch::Patch;
use serde_json::{Map, Value, json};

use crate::doc::{BlobCopy, new_drawing_for, uid, unused_drawings};
use crate::draft::Draft;
use crate::edit_core::clone_drawing;
use crate::path;
use crate::store::SettleContext;

// ---------------------------------------------------------------- core/pairs.ts

fn is_draw_kind(kind: Option<&str>) -> bool {
    matches!(kind, Some("vector") | Some("pixel"))
}

fn layers_of(doc: &Value) -> &[Value] {
    crate::doc::layers(doc)
}

fn text<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

/// `pairOf`: the other half of a layer's pair, or None when there is none (a link the other layer does not return counts as none).
pub fn pair_of<'a>(layers: &'a [Value], layer: &Value) -> Option<&'a Value> {
    let want = text(layer, "pair").filter(|s| !s.is_empty())?;
    let o = layers.iter().find(|l| text(l, "id") == Some(want))?;
    if text(o, "pair") != text(layer, "id") || text(o, "id") == text(layer, "id") {
        return None;
    }
    if !is_draw_kind(text(o, "kind")) || !is_draw_kind(text(layer, "kind")) || text(o, "kind") == text(layer, "kind") {
        return None;
    }
    Some(o)
}

fn cels(l: &Value) -> &[Value] {
    l.get("cels").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// `inStep`: true when the two layers have keys in the same places with the same holds.
pub fn in_step(a: &Value, b: &Value) -> bool {
    let (x, y) = (cels(a), cels(b));
    x.len() == y.len() && x.iter().zip(y).all(|(p, q)| f(p, "start") == f(q, "start") && f(p, "length") == f(q, "length"))
}

/// `hasPairs`: true when the document has any pair at all.
pub fn has_pairs(doc: &Value) -> bool {
    layers_of(doc).iter().any(|l| l.get("pair").is_some_and(truthy))
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        _ => true,
    }
}

// ---------------------------------------------------------------- timeline/pairs.ts

/// True while the open artboard is a variation: its layers are patches of the original's, so they are left alone.
fn in_variation(doc: &Value) -> bool {
    let boards = doc.get("artboards").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    if boards.is_empty() {
        return false;
    }
    let shut = |a: &&Value| !a.get("content").is_some_and(truthy);
    let active = doc.get("activeArtboard").filter(|v| !v.is_null());
    let open = boards.iter().find(|a| shut(a) && active.is_some() && a.get("id") == active).or_else(|| boards.iter().find(shut));
    open.is_some_and(|a| a.get("variationOf").is_some_and(truthy))
}

/// The fields of a cel that make two lists of them the same.
fn sig(c: &Value) -> Value {
    let num = |v: Option<&Value>| v.and_then(Value::as_f64).map(Value::from).unwrap_or(Value::from(0.0));
    let off = c.get("offset");
    json!([
        c.get("id").cloned().unwrap_or(Value::Null),
        f(c, "start"),
        f(c, "length"),
        c.get("drawingId").cloned().unwrap_or(Value::Null),
        c.get("autoHold").filter(|v| !v.is_null()).cloned().unwrap_or(Value::Bool(false)),
        num(off.and_then(|o| o.get("x"))),
        num(off.and_then(|o| o.get("y"))),
        c.get("name").filter(|v| !v.is_null()).cloned().unwrap_or(Value::String(String::new())),
        c.get("tween").is_some_and(truthy) as i32,
    ])
}

/// What `mirrorCels` makes.
#[derive(Debug, Clone, PartialEq)]
pub struct Mirrored {
    /// The follower's new cels.
    pub cels: Vec<Value>,
    /// Drawings to add (blank ones for new keys, copies for a key that stopped sharing).
    pub add: Vec<Value>,
}

/// A number the way a JavaScript `Map` keys it (-0 and 0 are the same).
fn key(x: f64) -> u64 {
    (x + 0.0).to_bits()
}

/// `mirrorCels`: what the follower's cels become so that they match the leader's, given how the two looked before the
/// change. A leader key finds its partner by where it started before. Nothing is changed. New drawings that need their
/// own bytes (a copied or blank pixel drawing) are asked for in `copies`.
pub fn mirror_cels(doc: &Value, lead: &Value, follow: &Value, was_lead: &Value, was_follow: &Value, copies: &mut Vec<BlobCopy>) -> Mirrored {
    let was_follow_cels = cels(was_follow);
    let partner_at: HashMap<u64, usize> = was_follow_cels.iter().enumerate().map(|(i, c)| (key(f(c, "start")), i)).collect();
    let prev_by_id: HashMap<&str, &Value> = cels(was_lead).iter().filter_map(|c| text(c, "id").map(|id| (id, c))).collect();
    let mut uses: HashMap<&str, usize> = HashMap::new();
    for c in was_follow_cels {
        if let Some(d) = text(c, "drawingId") {
            *uses.entry(d).or_insert(0) += 1;
        }
    }
    let mut add: Vec<Value> = Vec::new();
    // Which of the follower's drawings goes with each of the leader's, so a drawing the leader shares is shared here too.
    let mut map: HashMap<String, String> = HashMap::new();
    let partner_of = |c: &Value| -> Option<usize> {
        let prev = text(c, "id").and_then(|id| prev_by_id.get(id))?;
        partner_at.get(&key(f(prev, "start"))).copied()
    };
    let prev_drawing = |c: &Value| -> Option<&str> { text(c, "id").and_then(|id| prev_by_id.get(id)).and_then(|p| text(p, "drawingId")) };
    let lead_cels = cels(lead);
    for c in lead_cels {
        if let Some(p) = partner_of(c) {
            let d = text(c, "drawingId");
            if prev_drawing(c) == d {
                if let Some(d) = d {
                    map.entry(d.to_string()).or_insert_with(|| text(&was_follow_cels[p], "drawingId").unwrap_or("").to_string());
                }
            }
        }
    }
    let mut out: Vec<Value> = Vec::new();
    let lead_starts: Vec<f64> = cels(was_lead).iter().map(|c| f(c, "start")).collect();
    // A glide is never cut or squeezed to match: a follower key with one that would have to change is left as it was, and
    // the keys that would land on it are not mirrored there.
    let mut keep: Vec<usize> = Vec::new();
    let hits = |a: &Value, b: &Value| f(a, "start") < f(b, "start") + f(b, "length") && f(b, "start") < f(a, "start") + f(a, "length");
    for c in lead_cels {
        if let Some(p) = partner_of(c) {
            let pc = &was_follow_cels[p];
            if pc.get("tween").is_some_and(truthy) && (f(pc, "start") != f(c, "start") || f(pc, "length") != f(c, "length")) && !keep.contains(&p) {
                keep.push(p);
            }
        }
    }
    for c in lead_cels {
        let p = partner_of(c);
        if p.is_some_and(|p| keep.contains(&p)) {
            continue;
        }
        if keep.iter().any(|&k| hits(&was_follow_cels[k], c)) {
            if let Some(p) = p {
                if !keep.contains(&p) {
                    keep.push(p);
                }
            }
            continue;
        }
        let pc = p.map(|p| &was_follow_cels[p]);
        let drawing_id: String;
        let same_drawing = p.is_some() && prev_drawing(c) == text(c, "drawingId");
        if same_drawing {
            drawing_id = text(pc.unwrap(), "drawingId").unwrap_or("").to_string();
        } else {
            let mapped = text(c, "drawingId").and_then(|d| map.get(d)).filter(|m| !m.is_empty()).cloned();
            if let Some(m) = mapped {
                drawing_id = m;
            } else {
                if let Some(pc) = pc {
                    // The leader's key got a drawing of its own. Keep the follower's art; if others still show it, copy it.
                    let pd = text(pc, "drawingId").unwrap_or("");
                    let src = doc.get("drawings").and_then(|d| d.get(pd)).filter(|s| !s.is_null());
                    drawing_id = match src {
                        Some(src) if uses.get(pd).copied().unwrap_or(0) > 1 => {
                            let copy = clone_drawing(src, copies);
                            let id = text(&copy, "id").unwrap_or("").to_string();
                            add.push(copy);
                            id
                        }
                        _ => pd.to_string(),
                    };
                } else {
                    let blank = new_drawing_for(doc, follow, copies);
                    drawing_id = text(&blank, "id").unwrap_or("").to_string();
                    add.push(blank);
                }
                if let Some(d) = text(c, "drawingId") {
                    map.insert(d.to_string(), drawing_id.clone());
                }
            }
        }
        let mut cel = Map::new();
        let id = match pc.and_then(|p| p.get("id")).filter(|v| !v.is_null()) {
            Some(id) => id.clone(),
            None => Value::String(uid("c")),
        };
        cel.insert("id".into(), id);
        cel.insert("start".into(), c.get("start").cloned().unwrap_or(Value::Null));
        cel.insert("length".into(), c.get("length").cloned().unwrap_or(Value::Null));
        cel.insert("drawingId".into(), Value::String(drawing_id));
        if c.get("autoHold").is_some_and(truthy) {
            cel.insert("autoHold".into(), Value::Bool(true));
        }
        if let Some(o) = c.get("offset").filter(|o| truthy(o)) {
            cel.insert("offset".into(), o.clone());
        }
        // A glide stays with the half that has it, as long as the key is as long as it was.
        if let Some(pc) = pc {
            if let Some(t) = pc.get("tween").filter(|t| truthy(t)) {
                if f(pc, "length") == f(c, "length") {
                    cel.insert("tween".into(), t.clone());
                }
            }
            if let Some(n) = pc.get("name").filter(|n| truthy(n)) {
                cel.insert("name".into(), n.clone());
            }
        }
        out.push(Value::Object(cel));
    }
    out.extend(keep.iter().map(|&k| was_follow_cels[k].clone()));
    // Keys on the follower that had no partner (the two were not in step before) keep their art, unless a mirrored key is on
    // top of them.
    for o in was_follow_cels {
        if lead_starts.contains(&f(o, "start")) {
            continue;
        }
        if out.iter().any(|c| f(c, "start") < f(o, "start") + f(o, "length") && f(o, "start") < f(c, "start") + f(c, "length")) {
            continue;
        }
        out.push(o.clone());
    }
    // A stable sort, as the TypeScript's is.
    out.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
    Mirrored { cels: out, add }
}

/// Which half leads when both changed and no longer agree: the vector one.
fn leader_of<'a>(a: &'a Value, b: &'a Value) -> (&'a Value, &'a Value) {
    if text(a, "kind") == Some("vector") { (a, b) } else { (b, a) }
}

fn changed_layers(patches: &[Patch]) -> bool {
    patches.iter().any(|p| p.path.first().is_some_and(|s| s.is_key("layers")))
}

struct Job<'a> {
    follow: &'a str,
    m: Mirrored,
}

/// `settlePairs`: after a change, the half that did not change follows the half that did. None when nothing needs doing.
pub fn settle_pairs(doc: &Value, ctx: &SettleContext) -> Option<Box<dyn FnOnce(&mut Draft)>> {
    // The cheap questions first: the layers have to have changed, and there has to be a pair.
    if !changed_layers(ctx.patches) || !has_pairs(doc) || in_variation(doc) {
        return None;
    }
    let before = ctx.before.get();
    let was_layers = layers_of(before);
    let layers = layers_of(doc);
    let mut jobs: Vec<Job> = Vec::new();
    let mut copies: Vec<BlobCopy> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for a in layers {
        let Some(aid) = text(a, "id") else { continue };
        if !a.get("pair").is_some_and(truthy) || seen.contains(&aid) {
            continue;
        }
        let Some(b) = pair_of(layers, a) else { continue };
        let bid = text(b, "id").unwrap_or("");
        seen.push(aid);
        seen.push(bid);
        let wa = was_layers.iter().find(|l| text(l, "id") == Some(aid));
        let wb = was_layers.iter().find(|l| text(l, "id") == Some(bid));
        // A pair that was only just made is built in step.
        let (Some(wa), Some(wb)) = (wa, wb) else { continue };
        if text(wa, "pair") != Some(bid) || text(wb, "pair") != Some(aid) {
            continue;
        }
        let ca = a.get("cels") != wa.get("cels");
        let cb = b.get("cels") != wb.get("cels");
        if !ca && !cb {
            continue;
        }
        if ca && cb && in_step(a, b) {
            continue;
        }
        let (lead, follow) = if ca && cb { leader_of(a, b) } else if ca { (a, b) } else { (b, a) };
        // A locked half is left as it is.
        if follow.get("locked").is_some_and(truthy) {
            continue;
        }
        let (was_lead, was_follow) = if std::ptr::eq(lead, a) { (wa, wb) } else { (wb, wa) };
        let m = mirror_cels(doc, lead, follow, was_lead, was_follow, &mut copies);
        let same = m.add.is_empty() && m.cels.len() == cels(follow).len() && m.cels.iter().zip(cels(follow)).all(|(x, y)| sig(x) == sig(y));
        if same {
            continue;
        }
        jobs.push(Job { follow: text(follow, "id").unwrap_or(""), m });
    }
    if jobs.is_empty() {
        return None;
    }
    let todo: Vec<(String, Mirrored)> = jobs.into_iter().map(|j| (j.follow.to_string(), j.m)).collect();
    ctx.blob_copies.borrow_mut().extend(copies);
    Some(Box::new(move |d: &mut Draft| {
        for (follow_id, m) in todo {
            let at = layers_of(d.doc()).iter().position(|l| text(l, "id") == Some(follow_id.as_str()));
            let Some(at) = at else { continue };
            if !m.add.is_empty() {
                if let Some(Value::Object(drawings)) = d.at(&path!["drawings"]) {
                    for dr in m.add {
                        if let Some(id) = text(&dr, "id").map(str::to_string) {
                            drawings.insert(id, dr);
                        }
                    }
                }
            }
            if let Some(l) = d.at(&path!["layers", at]) {
                l["cels"] = Value::Array(m.cels);
            }
        }
        let unused = unused_drawings(d.doc());
        if !unused.is_empty() {
            if let Some(Value::Object(drawings)) = d.at(&path!["drawings"]) {
                for id in unused {
                    drawings.shift_remove(&id);
                }
            }
        }
    }))
}
