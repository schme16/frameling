//! Two versions of a drawing, joined into one (`frameling --git-merge`).
//!
//! Both versions started from the same drawing (the base). Whatever only one of them changed is taken from that one; that is
//! most of any merge, and it is decided thing by thing, by id: a layer, a frame, a shape, a swatch, a note. A pixel drawing
//! is one thing (its picture is not joined dot by dot). A shape both versions changed is joined when they changed different
//! things about it (one moved it, one recoloured it).
//!
//! A true clash (the same shape changed two ways, the same frame painted twice, two frames put in the same place) keeps
//! both: ours stays where it is, and theirs goes on a hidden layer just above, named after the layer with "(other version)",
//! with a note on the canvas saying so (`keep.rs`). For a setting both changed (a name, a colour, the speed) ours is kept.
//! Nothing is ever written that Frameling cannot open: the result goes through the normal writer and the normal reader.

use super::plan::{key_of, keyed, plan, Plan, Take};
use crate::load::js::Obj;
use crate::load::{load_file, Blobs, FileProblem, Loaded};
use crate::save::{save_file, SaveOptions};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The joined file, and what there is to say about it.
pub struct Joined {
    pub file: Vec<u8>,
    /// What both versions changed, in plain words, a sentence each. Empty when the two joined cleanly.
    pub clashes: Vec<String>,
    /// Small repairs the reader made to the joined drawing.
    pub warnings: Vec<String>,
}

/// Joins `ours` and `theirs`, which both started from `base` (none when each side made the file afresh). `app` is the
/// version to write in the manifest.
pub fn join_files(base: Option<&[u8]>, ours: &[u8], theirs: &[u8], app: &str) -> Result<Joined, FileProblem> {
    let a = load_file(ours)?;
    let b = load_file(theirs)?;
    let o = base.filter(|x| !x.is_empty()).and_then(|x| load_file(x).ok());
    let (doc, blobs, clashes) = join(o.as_ref(), &a, &b);
    let created = [&a, &b].iter().find_map(|l| l.manifest.get("created").and_then(Value::as_str)).unwrap_or("1980-01-01T00:00:00.000Z").to_string();
    // Written, read back, and written again with ours' little picture. The reader mends whatever a join left untidy and
    // fills in what a layer made here leaves out, and it knows which pictures are redrawn from which (a variation's), which
    // the writer stores by. So the second writing is the file a save in the app would leave unchanged.
    let first = save_file(&doc, &blobs, app, &created, &SaveOptions::default())?;
    let back = load_file(&first)?;
    let preview = super::text::entry(ours, "preview.png");
    let file = save_file(&back.doc, &back.blobs, app, &created, &SaveOptions { preview: preview.as_deref(), ..SaveOptions::default() })?;
    Ok(Joined { file, clashes, warnings: back.warnings })
}

/// The joined document and its pixels, with a sentence for each thing both versions changed.
pub fn join(o: Option<&Loaded>, a: &Loaded, b: &Loaded) -> (Value, Blobs, Vec<String>) {
    let (Some(ao), Some(bo)) = (a.doc.as_object(), b.doc.as_object()) else {
        return (a.doc.clone(), copy_blobs(&a.doc, &a.blobs), Vec::new());
    };
    let mut j = Join::new(o, a, b);
    let mut path = Vec::new();
    let mut doc = Value::Object(j.object(o.and_then(|o| o.doc.as_object()), ao, bo, &mut path));
    j.mend(&mut doc);
    let mut blobs = Blobs::new();
    let mut clashes = Vec::new();
    super::keep::keep_both(&j, &mut doc, &mut blobs, &mut clashes);
    super::keep::say_the_rest(&j, &mut doc, &mut clashes);
    j.gather_blobs(&doc, &mut blobs, &mut clashes);
    (doc, blobs, clashes)
}

fn copy_blobs(doc: &Value, from: &Blobs) -> Blobs {
    let mut keys = Vec::new();
    blob_keys(doc, &mut keys);
    let mut out = Blobs::new();
    for k in keys {
        if let Some(bytes) = from.get_shared(k) {
            out.insert(k.to_string(), bytes.clone());
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Src {
    Ours,
    Theirs,
    Base,
}

pub(super) struct Join<'v> {
    pub o: Option<&'v Loaded>,
    pub a: &'v Loaded,
    pub b: &'v Loaded,
    /// The drawings each side changed or added (pixels counted).
    changed_a: HashSet<String>,
    changed_b: HashSet<String>,
    /// Which version each drawing's pixels come from, where it is not ours.
    source: HashMap<String, Src>,
    /// Where both changed a setting and ours was kept.
    pub kept_ours: Vec<Vec<String>>,
    /// What one deleted and the other changed: kept.
    pub revived: Vec<Vec<String>>,
    /// Lists both put in a new order: ours was kept.
    pub reordered: Vec<Vec<String>>,
    /// Drawings both changed that cannot be joined: ours stays, theirs is kept whole.
    pub whole: Vec<String>,
    /// Vector drawings where both changed the same shapes: theirs of those shapes.
    pub partial: Vec<(String, Vec<Value>)>,
    /// Frames of theirs that would sit on top of ours: the symbol (if in one), the layer, their frames.
    pub displaced: Vec<(Option<String>, String, Vec<Value>)>,
}

pub(super) fn list(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map_or(&[], |l| l.as_slice())
}

pub(super) fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

pub(super) fn text<'x>(v: &'x Value, key: &str) -> Option<&'x str> {
    v.get(key).and_then(Value::as_str)
}

/// The keys of the byte arrays a value points at (`{"$blob": key}`).
pub(super) fn blob_keys<'x>(v: &'x Value, out: &mut Vec<&'x str>) {
    match v {
        Value::Object(o) => {
            if o.len() == 1 {
                if let Some(Value::String(k)) = o.get("$blob") {
                    out.push(k);
                    return;
                }
            }
            o.values().for_each(|x| blob_keys(x, out));
        }
        Value::Array(a) => a.iter().for_each(|x| blob_keys(x, out)),
        _ => {}
    }
}

/// The same drawing: the same words and the same pixels.
fn same_drawing(x: Option<(&Value, &Blobs)>, y: Option<(&Value, &Blobs)>) -> bool {
    match (x, y) {
        (None, None) => true,
        (Some((x, xb)), Some((y, yb))) => {
            if x != y {
                return false;
            }
            let mut keys = Vec::new();
            blob_keys(x, &mut keys);
            keys.iter().all(|k| xb.get(k) == yb.get(k))
        }
        _ => false,
    }
}

fn drawings_of(l: &Loaded) -> Option<&Obj> {
    l.doc.get("drawings").and_then(Value::as_object)
}

/// The frame shows one of these drawings.
fn uses(cel: &Value, drawings: &HashSet<String>) -> bool {
    text(cel, "drawingId").is_some_and(|d| drawings.contains(d))
}

/// One of the layer's frames shows one of these drawings.
fn shows(layer: &Value, drawings: &HashSet<String>) -> bool {
    list(layer.get("cels")).iter().any(|c| uses(c, drawings))
}

fn overlapping(cels: &[Value]) -> bool {
    cels.windows(2).any(|w| num(w[0].get("start")) + num(w[0].get("length")).max(1.0) > num(w[1].get("start")))
}

/// Every layer list of a document: its own (no symbol), and each symbol's.
pub(super) fn layer_lists(doc: &Value) -> Vec<(Option<String>, &[Value])> {
    let mut out = vec![(None, list(doc.get("layers")))];
    if let Some(symbols) = doc.get("symbols").and_then(Value::as_object) {
        for (id, s) in symbols {
            out.push((Some(id.clone()), list(s.get("layers"))));
        }
    }
    out
}

/// Every word in a document that could name a drawing: all its strings and keys, but not a drawing's own id.
fn names_in(doc: &Value) -> HashSet<&str> {
    fn walk<'x>(v: &'x Value, out: &mut HashSet<&'x str>) {
        match v {
            Value::String(s) => {
                out.insert(s);
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            Value::Object(o) => {
                for (k, x) in o {
                    out.insert(k);
                    walk(x, out);
                }
            }
            _ => {}
        }
    }
    let mut out = HashSet::new();
    for (k, v) in doc.as_object().into_iter().flatten() {
        if k != "drawings" {
            walk(v, &mut out);
            continue;
        }
        for d in v.as_object().into_iter().flat_map(|m| m.values()) {
            for (dk, dv) in d.as_object().into_iter().flatten() {
                if dk != "id" {
                    walk(dv, &mut out);
                }
            }
        }
    }
    out
}

/// A thing both versions changed, where they changed different things about it: each change taken. None when they changed
/// the same thing two ways.
fn apart(o: &Value, a: &Value, b: &Value) -> Option<Value> {
    let (o, a, b) = (o.as_object()?, a.as_object()?, b.as_object()?);
    let mut out = Obj::new();
    for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(k.as_str()))) {
        let (ov, av, bv) = (o.get(k), a.get(k), b.get(k));
        let v = if av == bv || bv == ov {
            av
        } else if av == ov {
            bv
        } else {
            return None;
        };
        if let Some(v) = v {
            out.insert(k.clone(), v.clone());
        }
    }
    Some(Value::Object(out))
}

impl<'v> Join<'v> {
    fn new(o: Option<&'v Loaded>, a: &'v Loaded, b: &'v Loaded) -> Self {
        let was = |id: &str| o.and_then(|o| drawings_of(o)?.get(id).map(|d| (d, &o.blobs)));
        let changed = |l: &'v Loaded| -> HashSet<String> { drawings_of(l).into_iter().flatten().filter(|(id, d)| !same_drawing(Some((*d, &l.blobs)), was(id))).map(|(id, _)| id.clone()).collect() };
        Join { o, a, b, changed_a: changed(a), changed_b: changed(b), source: HashMap::new(), kept_ours: Vec::new(), revived: Vec::new(), reordered: Vec::new(), whole: Vec::new(), partial: Vec::new(), displaced: Vec::new() }
    }

    fn note_plan(&mut self, plan: &Plan, path: &[String]) {
        for k in &plan.revived {
            let mut p = path.to_vec();
            p.push(k.clone());
            self.revived.push(p);
        }
        if plan.order_clash {
            self.reordered.push(path.to_vec());
        }
    }

    /// Two objects, field by field. Ours' fields in ours' order; what only theirs has goes after the field it followed there.
    fn object(&mut self, o: Option<&'v Obj>, a: &'v Obj, b: &'v Obj, path: &mut Vec<String>) -> Obj {
        let mut out: Vec<(String, Value)> = Vec::with_capacity(a.len());
        for (k, av) in a {
            path.push(k.clone());
            if let Some(v) = self.field(o.and_then(|o| o.get(k)), Some(av), b.get(k), path) {
                out.push((k.clone(), v));
            }
            path.pop();
        }
        let mut prev: Option<&String> = None;
        for (k, bv) in b {
            if !a.contains_key(k) {
                path.push(k.clone());
                if let Some(v) = self.field(o.and_then(|o| o.get(k)), None, Some(bv), path) {
                    let at = prev.and_then(|p| out.iter().position(|(x, _)| x == p)).map_or(out.len(), |i| i + 1);
                    out.insert(at, (k.clone(), v));
                }
                path.pop();
            }
            prev = Some(k);
        }
        out.into_iter().collect()
    }

    /// One field: the parts of a document that are joined in a way of their own, and everything else.
    fn field(&mut self, o: Option<&'v Value>, a: Option<&'v Value>, b: Option<&'v Value>, path: &mut Vec<String>) -> Option<Value> {
        let obj = |v: Option<&'v Value>| v.and_then(Value::as_object);
        let p: Vec<&str> = path.iter().map(String::as_str).collect();
        match p.as_slice() {
            ["drawings"] => Some(Value::Object(self.drawings(obj(o), obj(a), obj(b)))),
            ["layers"] | ["symbols", _, "layers"] => Some(Value::Array(self.layers(list(o), list(a), list(b), path))),
            [.., "layers", _, "cels"] => Some(Value::Array(self.cels(list(o), list(a), list(b), path))),
            // A symbol's words can be the same on both sides while a drawing inside it is not: always look inside.
            ["symbols"] | ["symbols", _] => match (obj(a), obj(b)) {
                (Some(x), Some(y)) => Some(Value::Object(self.object(obj(o), x, y, path))),
                _ => self.m3(o, a, b, path),
            },
            _ => self.m3(o, a, b, path),
        }
    }

    /// The plain three-way join of one value: what only one side changed is taken from it.
    fn m3(&mut self, o: Option<&'v Value>, a: Option<&'v Value>, b: Option<&'v Value>, path: &mut Vec<String>) -> Option<Value> {
        if a == b || b == o {
            return a.cloned();
        }
        if a == o {
            return b.cloned();
        }
        match (a, b) {
            (Some(Value::Object(x)), Some(Value::Object(y))) => Some(Value::Object(self.object(o.and_then(Value::as_object), x, y, path))),
            (Some(Value::Array(x)), Some(Value::Array(y))) if keyed(x) && keyed(y) && o.is_none_or(|o| o.as_array().is_some_and(|l| keyed(l))) => Some(Value::Array(self.things(list(o), x, y, path))),
            // Deleted on one side, changed on the other: the change is kept.
            (None, Some(v)) | (Some(v), None) => {
                self.revived.push(path.clone());
                Some(v.clone())
            }
            _ => {
                self.kept_ours.push(path.clone());
                a.cloned()
            }
        }
    }

    /// A list of things with ids.
    fn things(&mut self, o: &'v [Value], a: &'v [Value], b: &'v [Value], path: &mut Vec<String>) -> Vec<Value> {
        let changed = |x: &Value, was: &Value| x != was;
        let plan = plan(o, a, b, &changed, &changed);
        self.note_plan(&plan, path);
        let mut out = Vec::with_capacity(plan.takes.len());
        for (key, take) in plan.takes {
            match take {
                Take::One(v) => out.push(v.clone()),
                Take::Both(was, x, y) => {
                    path.push(key);
                    if let Some(v) = self.m3(was, Some(x), Some(y), path) {
                        out.push(v);
                    }
                    path.pop();
                }
            }
        }
        out
    }

    /// A list that cannot be joined thing by thing: one side's, whole.
    fn whole_list(&mut self, o: &'v [Value], a: &'v [Value], b: &'v [Value], path: &[String]) -> Vec<Value> {
        if a == b || b == o {
            a.to_vec()
        } else if a == o {
            b.to_vec()
        } else {
            self.kept_ours.push(path.to_vec());
            a.to_vec()
        }
    }

    /// Layers. A layer counts as changed when a drawing on it was, so a layer one side deleted while the other drew on it stays.
    fn layers(&mut self, o: &'v [Value], a: &'v [Value], b: &'v [Value], path: &mut Vec<String>) -> Vec<Value> {
        if !(keyed(o) && keyed(a) && keyed(b)) {
            return self.whole_list(o, a, b, path);
        }
        let plan = {
            let (ca, cb) = (&self.changed_a, &self.changed_b);
            plan(o, a, b, &|l, was| l != was || shows(l, ca), &|l, was| l != was || shows(l, cb))
        };
        self.note_plan(&plan, path);
        let mut out = Vec::with_capacity(plan.takes.len());
        for (key, take) in plan.takes {
            match take {
                Take::One(v) => out.push(v.clone()),
                Take::Both(was, x, y) => match (x.as_object(), y.as_object()) {
                    (Some(xo), Some(yo)) => {
                        path.push(key);
                        out.push(Value::Object(self.object(was.and_then(Value::as_object), xo, yo, path)));
                        path.pop();
                    }
                    _ => out.push(x.clone()),
                },
            }
        }
        out
    }

    /// A layer's frames. A frame counts as changed when its drawing was. Two frames in the same place cannot both stay: ours
    /// do, as they were, and what theirs added or moved is kept for a layer of its own.
    fn cels(&mut self, o: &'v [Value], a: &'v [Value], b: &'v [Value], path: &mut Vec<String>) -> Vec<Value> {
        if !(keyed(o) && keyed(a) && keyed(b)) {
            return self.whole_list(o, a, b, path);
        }
        let said = (self.revived.len(), self.kept_ours.len(), self.reordered.len());
        let plan = {
            let (ca, cb) = (&self.changed_a, &self.changed_b);
            plan(o, a, b, &|c, was| c != was || uses(c, ca), &|c, was| c != was || uses(c, cb))
        };
        self.note_plan(&plan, path);
        let mut out = Vec::with_capacity(plan.takes.len());
        for (key, take) in plan.takes {
            match take {
                Take::One(v) => out.push(v.clone()),
                Take::Both(was, x, y) => {
                    path.push(key);
                    if let Some(v) = self.m3(was, Some(x), Some(y), path) {
                        out.push(v);
                    }
                    path.pop();
                }
            }
        }
        out.sort_by(|x, y| num(x.get("start")).total_cmp(&num(y.get("start"))));
        if !overlapping(&out) {
            return out;
        }
        self.revived.truncate(said.0);
        self.kept_ours.truncate(said.1);
        self.reordered.truncate(said.2);
        let find = |l: &'v [Value], k: &str| l.iter().find(|c| key_of(c).as_deref() == Some(k));
        let theirs: Vec<Value> = b
            .iter()
            .filter(|c| {
                let k = key_of(c).unwrap_or_default();
                let was = find(o, &k);
                match find(a, &k) {
                    // Not on ours: new on theirs, or one ours deleted that theirs went on working on.
                    None => was.is_none_or(|w| *c != w || uses(c, &self.changed_b)),
                    // On both: theirs moved it somewhere ours did not.
                    Some(ours) => *c != ours && was.is_none_or(|w| *c != w),
                }
            })
            .cloned()
            .collect();
        let n = path.len();
        let symbol = (n >= 5 && path[n - 5] == "symbols").then(|| path[n - 4].clone());
        self.displaced.push((symbol, path[n - 2].clone(), theirs));
        a.to_vec()
    }

    /// The drawings, each as one thing with its pixels.
    fn drawings(&mut self, o: Option<&'v Obj>, a: Option<&'v Obj>, b: Option<&'v Obj>) -> Obj {
        let (ob, ab, bb) = (self.o.map(|l| &l.blobs), &self.a.blobs, &self.b.blobs);
        let get = |m: Option<&'v Obj>, k: &str| m.and_then(|m| m.get(k));
        let ids: Vec<&'v String> = a.into_iter().flat_map(|m| m.keys()).chain(b.into_iter().flat_map(|m| m.keys()).filter(|k| get(a, k).is_none())).collect();
        let mut out = Obj::with_capacity(ids.len());
        for id in ids {
            let (od, ad, bd) = (get(o, id), get(a, id), get(b, id));
            let (ou, au, bu) = (od.zip(ob), ad.map(|d| (d, ab)), bd.map(|d| (d, bb)));
            let v = if same_drawing(au, bu) || same_drawing(bu, ou) {
                ad.cloned()
            } else if same_drawing(au, ou) {
                self.source.insert(id.clone(), Src::Theirs);
                bd.cloned()
            } else {
                match (ad, bd) {
                    (None, Some(y)) => {
                        self.revived.push(vec!["drawings".into(), id.clone()]);
                        self.source.insert(id.clone(), Src::Theirs);
                        Some(y.clone())
                    }
                    (Some(x), None) => {
                        self.revived.push(vec!["drawings".into(), id.clone()]);
                        Some(x.clone())
                    }
                    (Some(x), Some(y)) => Some(self.drawing(id, od, x, y)),
                    (None, None) => None,
                }
            };
            if let Some(v) = v {
                out.insert(id.clone(), v);
            }
        }
        out
    }

    /// A drawing both versions changed.
    fn drawing(&mut self, id: &str, o: Option<&'v Value>, a: &'v Value, b: &'v Value) -> Value {
        let joined = match (text(a, "kind"), text(b, "kind")) {
            (Some("vector"), Some("vector")) => self.vector(id, o, a, b),
            (Some("tilemap"), Some("tilemap")) => self.tiles(id, o, a, b),
            _ => None,
        };
        joined.unwrap_or_else(|| {
            self.whole.push(id.to_string());
            a.clone()
        })
    }

    /// Every field of a drawing but `special`, which the caller has joined already.
    fn rest_of(&mut self, id: &str, o: Option<&'v Obj>, a: &'v Obj, b: &'v Obj, special: &str, joined: Value) -> Value {
        let mut joined = Some(joined);
        let mut path = vec!["drawings".to_string(), id.to_string(), String::new()];
        let mut made = Obj::with_capacity(a.len());
        for (k, v, ours) in a.iter().map(|(k, v)| (k, v, true)).chain(b.iter().filter(|(k, _)| !a.contains_key(k.as_str())).map(|(k, v)| (k, v, false))) {
            if k == special {
                if let Some(j) = joined.take() {
                    made.insert(k.clone(), j);
                }
                continue;
            }
            path[2] = k.clone();
            let was = o.and_then(|o| o.get(k));
            let got = if ours { self.m3(was, Some(v), b.get(k), &mut path) } else { self.m3(was, None, Some(v), &mut path) };
            if let Some(got) = got {
                made.insert(k.clone(), got);
            }
        }
        Value::Object(made)
    }

    /// A vector drawing, shape by shape. A shape both changed is joined when the changes are to different things about it;
    /// otherwise ours stays and theirs is kept for the other layer.
    fn vector(&mut self, id: &str, o: Option<&'v Value>, a: &'v Value, b: &'v Value) -> Option<Value> {
        let (ao, bo) = (a.as_object()?, b.as_object()?);
        let oo = o.and_then(Value::as_object);
        let (os, xs, ys) = (list(oo.and_then(|m| m.get("shapes"))), list(ao.get("shapes")), list(bo.get("shapes")));
        if !(keyed(os) && keyed(xs) && keyed(ys)) {
            return None;
        }
        let changed = |x: &Value, was: &Value| x != was;
        let plan = plan(os, xs, ys, &changed, &changed);
        self.note_plan(&plan, &["drawings".to_string(), id.to_string(), "shapes".to_string()]);
        let mut clashing = Vec::new();
        let mut shapes = Vec::with_capacity(plan.takes.len());
        for (_, take) in plan.takes {
            shapes.push(match take {
                Take::One(v) => v.clone(),
                Take::Both(was, x, y) => {
                    if x == y || was == Some(y) {
                        x.clone()
                    } else if was == Some(x) {
                        y.clone()
                    } else if let Some(v) = was.and_then(|w| apart(w, x, y)) {
                        v
                    } else {
                        clashing.push(y.clone());
                        x.clone()
                    }
                }
            });
        }
        if !clashing.is_empty() {
            self.partial.push((id.to_string(), clashing));
        }
        Some(self.rest_of(id, oo, ao, bo, "shapes", Value::Array(shapes)))
    }

    /// A tile map of the same size on both sides, cell by cell. One cell set two ways and the map is not joined at all.
    fn tiles(&mut self, id: &str, o: Option<&'v Value>, a: &'v Value, b: &'v Value) -> Option<Value> {
        let o = o?;
        let size = |v: &Value| (v.get("columns").cloned(), v.get("rows").cloned());
        if size(o) != size(a) || size(o) != size(b) {
            return None;
        }
        let cells = |v: &'v Value| v.get("cells").and_then(Value::as_array);
        let (oc, ac, bc) = (cells(o)?, cells(a)?, cells(b)?);
        if oc.len() != ac.len() || oc.len() != bc.len() {
            return None;
        }
        let mut joined = Vec::with_capacity(ac.len());
        for i in 0..ac.len() {
            joined.push(if ac[i] == bc[i] || bc[i] == oc[i] {
                ac[i].clone()
            } else if ac[i] == oc[i] {
                bc[i].clone()
            } else {
                return None;
            });
        }
        Some(self.rest_of(id, o.as_object(), a.as_object()?, b.as_object()?, "cells", Value::Array(joined)))
    }

    /// Puts right what joining thing by thing can leave: a frame whose drawing went with the other side's delete gets the
    /// drawing back, and a drawing nothing shows any more (its frame lost its place to one of ours) is taken out.
    fn mend(&mut self, doc: &mut Value) {
        let mut wanted: Vec<String> = Vec::new();
        for (_, layers) in layer_lists(doc) {
            for l in layers {
                wanted.extend(list(l.get("cels")).iter().filter_map(|c| text(c, "drawingId")).map(str::to_string));
            }
        }
        let sides = [(Src::Ours, Some(self.a)), (Src::Theirs, Some(self.b)), (Src::Base, self.o)];
        let leftover: Vec<String> = {
            let named = names_in(doc);
            let unnamed: Vec<&String> = doc.get("drawings").and_then(Value::as_object).into_iter().flat_map(|m| m.keys()).filter(|id| !named.contains(id.as_str())).collect();
            if unnamed.is_empty() {
                Vec::new()
            } else {
                // Only one that was on show in the version it came from: a drawing nothing named there either is left be.
                let (in_ours, in_theirs) = (names_in(&self.a.doc), names_in(&self.b.doc));
                let from_theirs = |id: &String| self.source.get(id) == Some(&Src::Theirs);
                unnamed.into_iter().filter(|id| if from_theirs(id) { in_theirs.contains(id.as_str()) } else { in_ours.contains(id.as_str()) }).cloned().collect()
            }
        };
        let Some(drawings) = doc.get_mut("drawings").and_then(Value::as_object_mut) else { return };
        for id in leftover {
            drawings.shift_remove(&id);
        }
        for id in wanted {
            if drawings.contains_key(&id) {
                continue;
            }
            for (src, l) in sides {
                if let Some(d) = l.and_then(|l| drawings_of(l)?.get(&id)) {
                    drawings.insert(id.clone(), d.clone());
                    self.source.insert(id.clone(), src);
                    break;
                }
            }
        }
    }

    /// The bytes for everything the joined document points at: a drawing's from the side the drawing came from, a sound's or
    /// a picture's from the side that changed it.
    fn gather_blobs(&self, doc: &Value, blobs: &mut Blobs, clashes: &mut Vec<String>) {
        let mut keys = Vec::new();
        blob_keys(doc, &mut keys);
        let (ob, ab, bb) = (self.o.map(|l| &l.blobs), &self.a.blobs, &self.b.blobs);
        for k in keys {
            if blobs.contains_key(k) {
                continue;
            }
            let (was, ours, theirs) = (ob.and_then(|x| x.get_shared(k)), ab.get_shared(k), bb.get_shared(k));
            let pick = if let Some(id) = k.strip_prefix("drawing:") {
                match self.source.get(id) {
                    Some(Src::Theirs) => theirs.or(ours).or(was),
                    Some(Src::Base) => was.or(ours).or(theirs),
                    _ => ours.or(theirs).or(was),
                }
            } else if ours == theirs || theirs == was {
                ours.or(theirs)
            } else if ours == was {
                theirs.or(ours)
            } else {
                clashes.push(format!("Both versions changed a sound or a picture ({k}). Yours was kept."));
                ours.or(theirs)
            };
            if let Some(bytes) = pick {
                blobs.insert(k.to_string(), bytes.clone());
            }
        }
    }
}
