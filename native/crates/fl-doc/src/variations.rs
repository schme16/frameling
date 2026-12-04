//! Artboard variations while the document is edited: the settler that keeps every variation in step with its original
//! (and the open one's overrides in step with what is on the stage), and the guard that refuses a change to what a
//! variation shares. A port of `settleVariations`, `openAliasing`, `diffContent` and the guard in
//! `src/artboards/variations.ts`, with `paletteRenames` and `followRenames` from `paletteOverride.ts`.
//!
//! Opening, saving and working a closed variation's content out (`resolve_content`) live in `fl_format::variations`;
//! this adds the other direction (what the stage changes from the original) and the incremental bookkeeping.
//!
//! The document is a plain `serde_json::Value` with no object identity, so where the TypeScript compares objects by
//! identity (`a === b`, memos keyed on objects) this compares by value. That gives the same document: identity is only
//! ever a shortcut to "nothing changed". Two things differ on purpose and are left out:
//!   - a colourway over pixel drawings: recolouring pixels makes new bytes, and a settler has no way to put bytes in
//!     the store's blobs. Pixel drawings are otherwise handled (a variation's own repaint is `replaced`).
//!   - shared layers (`sharedLayers`), which variations are off for anyway.
//! A closed variation is resolved whole when something it follows changed (`resolve_content` is not incremental), but
//! only then: an edit that touches neither the original's content nor anything the variation overrides costs a scan of
//! the patches, and a document with no variations costs one look at the artboard list.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use fl_format::load::Blobs;
use fl_format::load::js::{Obj, arr, make, obj, string};
use fl_format::patch::{Patch, Seg};
use fl_format::variations::{COSY_16, Change, active_id, alias_drawing, alias_id, changes_of, changes_value, recolour_drawing, resolve_content, rgb_key, split_alias, take_content, tidy_changes, STAGE_KEYS};
use serde_json::Value;

use crate::draft::Draft;
use crate::path;
use crate::store::{Before, SettleContext, Store};

// ---------------------------------------------------------------- plain data helpers

fn id_of(v: &Value) -> &str {
    string(v.get("id")).unwrap_or("")
}

/// `a.variationOf`, truthy: the original's id, or None.
fn variation_of(a: &Value) -> Option<&str> {
    string(a.get("variationOf")).filter(|s| !s.is_empty())
}

/// `deepEqual` on plain data (numbers as numbers, so 5 and 5.0 are the same).
pub fn deep_equal(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => eq(x, y),
        _ => false,
    }
}

fn eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| eq(p, q)),
        (Value::Object(x), Value::Object(y)) => eq_objs(x, y),
        _ => a == b,
    }
}

fn eq_objs(x: &Obj, y: &Obj) -> bool {
    x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| eq(v, w)))
}

/// `diffPatch`: what to set and delete on `b` to make it `c`, leaving the `skip` keys alone.
fn diff_patch(b: &Obj, c: &Obj, skip: &[&str]) -> Option<Value> {
    let mut set = Obj::new();
    let mut del: Vec<Value> = Vec::new();
    for (k, v) in c {
        if skip.contains(&k.as_str()) {
            continue;
        }
        if !deep_equal(b.get(k), Some(v)) {
            set.insert(k.clone(), v.clone());
        }
    }
    for k in b.keys() {
        if skip.contains(&k.as_str()) {
            continue;
        }
        if !c.contains_key(k) {
            del.push(Value::String(k.clone()));
        }
    }
    if set.is_empty() && del.is_empty() {
        return None;
    }
    let mut out = Obj::new();
    if !set.is_empty() {
        out.insert("set".into(), Value::Object(set));
    }
    if !del.is_empty() {
        out.insert("del".into(), Value::Array(del));
    }
    Some(Value::Object(out))
}

/// `diffList`: what `cur` changes from `base`, by id: items changed, removed, added, and the order when it is not the natural one.
fn diff_list(base: &[Value], cur: &[Value], skip: &[&str], item: Option<&dyn Fn(&Value, &Value) -> Option<Value>>, map_added: Option<&dyn Fn(&Value) -> Value>) -> Option<Obj> {
    let bm: HashMap<&str, &Value> = base.iter().map(|x| (id_of(x), x)).collect();
    let cm: HashSet<&str> = cur.iter().map(id_of).collect();
    let mut items = Obj::new();
    let mut added: Vec<Value> = Vec::new();
    let mut skip_all: Vec<&str> = vec!["id"];
    skip_all.extend_from_slice(skip);
    for c in cur {
        let Some(b) = bm.get(id_of(c)) else {
            added.push(match map_added {
                Some(f) => f(c),
                None => c.clone(),
            });
            continue;
        };
        if *b == c {
            continue;
        }
        let it = match item {
            Some(f) => f(b, c),
            None => match (b.as_object(), c.as_object()) {
                (Some(bo), Some(co)) => diff_patch(bo, co, &skip_all).map(|p| Value::Object(make(vec![("patch", p)]))),
                _ => None,
            },
        };
        if let Some(it) = it {
            items.insert(id_of(c).to_string(), it);
        }
    }
    let removed: Vec<Value> = base.iter().filter(|b| !cm.contains(id_of(b))).map(|b| Value::String(id_of(b).to_string())).collect();
    let natural: Vec<&str> = base.iter().filter(|b| cm.contains(id_of(b))).map(id_of).chain(added.iter().map(id_of)).collect();
    let ids: Vec<&str> = cur.iter().map(id_of).collect();
    let same = natural == ids;
    let mut out = Obj::new();
    if !items.is_empty() {
        out.insert("items".into(), Value::Object(items));
    }
    if !removed.is_empty() {
        out.insert("removed".into(), Value::Array(removed));
    }
    if !added.is_empty() {
        out.insert("added".into(), Value::Array(added));
    }
    if !same {
        out.insert("order".into(), Value::Array(ids.iter().map(|s| Value::String(s.to_string())).collect()));
    }
    (!out.is_empty()).then_some(out)
}

fn list<'a>(v: Option<&'a Value>) -> &'a [Value] {
    arr(v).map(|a| a.as_slice()).unwrap_or(&[])
}

// ---------------------------------------------------------------- the palette (paletteOverride.ts)

/// The colours of the palette the artboards share: the document's own, or the first starter palette's.
fn base_colours(doc: &Value) -> Vec<String> {
    match obj(doc.get("palette")) {
        Some(p) => list(p.get("colors")).iter().filter_map(|c| c.as_str().map(str::to_string)).collect(),
        None => COSY_16.iter().map(|s| s.to_string()).collect(),
    }
}

/// `paletteRenames`: the colours an edit of the original's palette changed where they stood (by colour number).
fn palette_renames(before: &[String], after: &[String]) -> HashMap<i64, String> {
    let mut out = HashMap::new();
    let a: Vec<i64> = before.iter().map(|c| rgb_key(c)).collect();
    let b: Vec<i64> = after.iter().map(|c| rgb_key(c)).collect();
    let mut lo = 0;
    while lo < a.len() && lo < b.len() && a[lo] == b[lo] {
        lo += 1;
    }
    let (mut hi_a, mut hi_b) = (a.len(), b.len());
    while hi_a > lo && hi_b > lo && a[hi_a - 1] == b[hi_b - 1] {
        hi_a -= 1;
        hi_b -= 1;
    }
    if hi_a - lo != hi_b - lo {
        return out;
    }
    let mut left: Vec<i64> = a[lo..hi_a].to_vec();
    let mut right: Vec<i64> = b[lo..hi_b].to_vec();
    left.sort();
    right.sort();
    if left == right {
        return out;
    }
    for i in lo..hi_a {
        if a[i] != b[i] && !b.contains(&a[i]) {
            out.insert(a[i], after[i].clone());
        }
    }
    out
}

// ---------------------------------------------------------------- the drawings a variation has a copy of

/// `ownCopies`: which of the original's drawings a closed variation has a copy of of its own (the ones it overrides, and
/// the pixel and vector drawings its colourway recolours). Worked out per drawing, only when asked.
struct OwnCopies<'a> {
    explicit: Option<&'a Obj>,
    changes: Vec<Change>,
    base_drawings: &'a Obj,
    cache: HashMap<String, bool>,
}

impl<'a> OwnCopies<'a> {
    fn new(ov: &'a Obj, base_drawings: &'a Obj) -> Self {
        OwnCopies { explicit: obj(ov.get("drawings")), changes: changes_of(ov.get("palette")), base_drawings, cache: HashMap::new() }
    }

    fn has(&mut self, k: &str) -> bool {
        if self.explicit.is_some_and(|e| e.contains_key(k)) {
            return true;
        }
        if self.changes.is_empty() {
            return false;
        }
        if let Some(&r) = self.cache.get(k) {
            return r;
        }
        let r = obj(self.base_drawings.get(k)).is_some_and(|b| matches!(string(b.get("kind")), Some("pixel" | "vector")) && recolour_drawing(b, &self.changes, &mut Blobs::new(), None).is_some());
        self.cache.insert(k.to_string(), r);
        r
    }
}

// ---------------------------------------------------------------- diffing (what the stage holds, against the original)

fn unalias_cel(c: &Value, vid: &str) -> Value {
    if let Some((orig, v)) = string(c.get("drawingId")).and_then(split_alias) {
        if v == vid {
            if let Some(o) = c.as_object() {
                let mut o = o.clone();
                o.insert("drawingId".into(), orig.into());
                return Value::Object(o);
            }
        }
    }
    c.clone()
}

fn unalias_layer(l: &Value, vid: &str) -> Value {
    let cels = list(l.get("cels"));
    let any = cels.iter().any(|c| string(c.get("drawingId")).and_then(split_alias).is_some_and(|(_, v)| v == vid));
    match (any, l.as_object()) {
        (true, Some(o)) => {
            let mut o = o.clone();
            o.insert("cels".into(), Value::Array(cels.iter().map(|c| unalias_cel(c, vid)).collect()));
            Value::Object(o)
        }
        _ => l.clone(),
    }
}

/// `diffLayer`: a layer's own changes and its keys'.
fn diff_layer(b: &Value, c: &Value, vid: &str) -> Option<Value> {
    let (bo, co) = (b.as_object()?, c.as_object()?);
    let patch = diff_patch(bo, co, &["id", "cels"]);
    let cur: Vec<Value> = list(co.get("cels")).iter().map(|x| unalias_cel(x, vid)).collect();
    let cels = diff_list(list(bo.get("cels")), &cur, &[], None, None);
    if patch.is_none() && cels.is_none() {
        return None;
    }
    let mut out = Obj::new();
    if let Some(p) = patch {
        out.insert("patch".into(), p);
    }
    if let Some(c) = cels {
        out.insert("sub".into(), Value::Object(c));
    }
    Some(Value::Object(out))
}

/// `sameDrawing`: the same drawing apart from its id.
fn same_drawing(a: &Obj, b: &Obj) -> bool {
    if string(a.get("kind")) != string(b.get("kind")) {
        return false;
    }
    a.iter().all(|(k, v)| k == "id" || deep_equal(Some(v), b.get(k))) && b.iter().all(|(k, v)| k == "id" || deep_equal(Some(v), a.get(k)))
}

fn replaced() -> Value {
    Value::Object(make(vec![("replaced", Value::Bool(true))]))
}

/// `diffDrawing`: how a variation's drawing differs from its original's with the colourway on (None: not at all).
fn diff_drawing(b0: &Obj, c: &Obj, pal: bool, changes: &[Change]) -> Option<Value> {
    // What the original's drawing looks like with the colourway on is what the variation follows.
    let recoloured = if pal { recolour_drawing(b0, changes, &mut Blobs::new(), None) } else { None };
    let b = recoloured.as_ref().unwrap_or(b0);
    if same_drawing(b, c) {
        return None;
    }
    let (bk, ck) = (string(b.get("kind")), string(c.get("kind")));
    if bk != ck || matches!(bk, Some("pixel" | "tilemap")) {
        return Some(replaced());
    }
    let empty = Obj::new();
    match bk {
        Some("camera") => {
            let view = diff_patch(obj(b.get("view")).unwrap_or(&empty), obj(c.get("view")).unwrap_or(&empty), &[]);
            let patch = diff_patch(b, c, &["id", "kind", "view"]);
            if view.is_none() && patch.is_none() {
                return None;
            }
            let mut out = Obj::new();
            if let Some(v) = view {
                out.insert("view".into(), v);
            }
            if let Some(p) = patch {
                out.insert("patch".into(), p);
            }
            Some(Value::Object(out))
        }
        Some("vector") => {
            let patch = diff_patch(b, c, &["id", "kind", "shapes"]);
            let shapes = diff_list(list(b.get("shapes")), list(c.get("shapes")), &[], None, None);
            if patch.is_none() && shapes.is_none() {
                return None;
            }
            let mut out = Obj::new();
            if let Some(p) = patch {
                out.insert("patch".into(), p);
            }
            if let Some(s) = shapes {
                out.insert("shapes".into(), Value::Object(s));
            }
            Some(Value::Object(out))
        }
        _ => Some(replaced()),
    }
}

/// The drawings the stage shows: the document's, with the copies just made over them.
struct Shown<'a> {
    over: HashMap<&'a str, &'a Value>,
    base: &'a Obj,
}

impl<'a> Shown<'a> {
    fn get(&self, k: &str) -> Option<&'a Obj> {
        match self.over.get(k) {
            Some(v) => v.as_object(),
            None => obj(self.base.get(k)),
        }
    }
}

/// The part of the stage's content a variation can change as a whole, with fps taken from `fps_if_missing` when the content has none.
fn pick(c: &Obj, fps_if_missing: Option<&Value>) -> Obj {
    let mut o = Obj::new();
    for k in STAGE_KEYS {
        if let Some(v) = c.get(k) {
            o.insert(k.into(), v.clone());
        }
    }
    if !o.contains_key("fps") {
        if let Some(f) = fps_if_missing {
            o.insert("fps".into(), f.clone());
        }
    }
    o
}

/// For `diff_content` when only some drawings can have changed: the overrides' drawings so far, and the aliases to look at again.
struct IncrementalDiff<'a> {
    prev: Option<&'a Obj>,
    check: &'a HashSet<String>,
}

/// What `cur` (the open variation's content, its keys pointing at `<id>~<vid>` drawings) changes from `base` (its original).
/// The inverse of `resolve_content`.
fn diff_content(base: &Obj, base_drawings: &Obj, cur: &Obj, cur_drawings: &Shown, vid: &str, inc: Option<IncrementalDiff>, pal: Option<&Value>) -> Obj {
    let mut out = Obj::new();
    // An original that never said its rate (a file from before each artboard had one) is at the one the variation has.
    if let Some(s) = diff_patch(&pick(base, cur.get("fps")), &pick(cur, None), &[]) {
        out.insert("stage".into(), s);
    }
    let unalias = |l: &Value| unalias_layer(l, vid);
    let by_layer = |b: &Value, c: &Value| diff_layer(b, c, vid);
    if let Some(l) = diff_list(list(base.get("layers")), list(cur.get("layers")), &[], Some(&by_layer), Some(&unalias)) {
        out.insert("layers".into(), Value::Object(l));
    }
    if let Some(a) = diff_list(list(base.get("audio")), list(cur.get("audio")), &["data", "mime", "duration"], None, None) {
        out.insert("audio".into(), Value::Object(a));
    }
    let pal_on = obj(pal).is_some();
    let changes = changes_of(pal);
    let mut drawings: Obj = match &inc {
        Some(i) => i.prev.cloned().unwrap_or_default(),
        None => Obj::new(),
    };
    let one = |orig: &str, alias: &str| -> Option<Value> {
        let b = obj(base_drawings.get(orig))?;
        let d = cur_drawings.get(alias)?;
        diff_drawing(b, d, pal_on, &changes)
    };
    match &inc {
        Some(i) => {
            // Only the drawings that were touched are looked at again; the rest keep what they had.
            for alias in i.check {
                let Some((orig, _)) = split_alias(alias) else { continue };
                match one(orig, alias) {
                    Some(o) => {
                        drawings.insert(orig.to_string(), o);
                    }
                    None => {
                        drawings.shift_remove(orig);
                    }
                }
            }
        }
        None => {
            let mut seen: HashSet<&str> = HashSet::new();
            for l in list(cur.get("layers")) {
                for c in list(l.get("cels")) {
                    let Some(did) = string(c.get("drawingId")) else { continue };
                    let Some((orig, v)) = split_alias(did) else { continue };
                    if v != vid || !seen.insert(did) {
                        continue;
                    }
                    if let Some(o) = one(orig, did) {
                        drawings.insert(orig.to_string(), o);
                    }
                }
            }
        }
    }
    if !drawings.is_empty() {
        out.insert("drawings".into(), Value::Object(drawings));
    }
    if changes_len(pal) > 0 {
        if let Some(p) = pal {
            out.insert("palette".into(), p.clone());
        }
    }
    out
}

fn changes_len(pal: Option<&Value>) -> usize {
    obj(pal).and_then(|p| arr(p.get("changes"))).map(|c| c.len()).unwrap_or(0)
}

// ---------------------------------------------------------------- opening: every key at the variation's own drawing

struct OpenAliasing {
    layers: Vec<Value>,
    drawings: Vec<(String, Value)>,
}

/// `openAliasing`: what the open variation needs so that every key has its own drawing (the tools write by drawing id,
/// so a key that still pointed at the original's drawing would change the original): the layers, and the copies to put
/// in the drawings for the keys that just got one. None when it is all there already.
fn open_aliasing(doc: &Obj, a: &Value) -> Option<OpenAliasing> {
    let vid = id_of(a);
    let empty = Obj::new();
    let drawings = obj(doc.get("drawings")).unwrap_or(&empty);
    let need = |c: &Value| string(c.get("drawingId")).is_some_and(|d| drawings.contains_key(d) && split_alias(d).is_none_or(|(_, v)| v != vid));
    let layers = list(doc.get("layers"));
    if !layers.iter().any(|l| list(l.get("cels")).iter().any(need)) {
        return None;
    }
    let ov = obj(a.get("overrides")).unwrap_or(&empty);
    let mut out_layers: Vec<Value> = Vec::with_capacity(layers.len());
    let mut add: Vec<(String, Value)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for l in layers {
        let cels = list(l.get("cels"));
        if !cels.iter().any(need) {
            out_layers.push(l.clone());
            continue;
        }
        let mut next: Vec<Value> = Vec::with_capacity(cels.len());
        for c in cels {
            if !need(c) {
                next.push(c.clone());
                continue;
            }
            let alias = alias_id(string(c.get("drawingId")).unwrap_or(""), vid);
            let mut o = c.as_object().cloned().unwrap_or_default();
            o.insert("drawingId".into(), alias.as_str().into());
            next.push(Value::Object(o));
            if seen.insert(alias.clone()) {
                if let Some((orig, _)) = split_alias(&alias) {
                    if let Some(d) = alias_drawing(drawings, ov, orig, &alias, drawings, &mut Blobs::new()) {
                        let d = Value::Object(d);
                        if drawings.get(&alias) != Some(&d) {
                            add.push((alias, d));
                        }
                    }
                }
            }
        }
        let mut o = l.as_object().cloned().unwrap_or_default();
        o.insert("cels".into(), Value::Array(next));
        out_layers.push(Value::Object(o));
    }
    Some(OpenAliasing { layers: out_layers, drawings: add })
}

// ---------------------------------------------------------------- what a change touched

/// What a change touched, read from its patches. Anything not clearly small counts as everything (`full`).
struct Touch {
    full: bool,
    /// Ids of the drawings written to.
    drawings: HashSet<String>,
    /// The open artboard's own fields (layers, size, clips, sound...) changed.
    content: bool,
    /// Key lists changed on the open artboard, or layers were added, removed or swapped.
    cels: bool,
    /// Set-aside artboards (list positions) whose content changed.
    closed: HashSet<usize>,
    /// Artboards (list positions) whose overrides were written directly.
    own: HashSet<usize>,
}

const CONTENT_KEYS: [&str; 13] = ["width", "height", "background", "length", "fps", "layers", "clips", "markers", "flow", "audio", "guides", "inOut", "perspective"];

fn touch_of(patches: &[Patch]) -> Touch {
    let mut t = Touch { full: false, drawings: HashSet::new(), content: false, cels: false, closed: HashSet::new(), own: HashSet::new() };
    for p in patches {
        let path = &p.path;
        // A patch for the whole document says nothing small.
        let Some(first) = path.first() else {
            t.full = true;
            continue;
        };
        let k = first.as_key();
        if k == "drawings" {
            if path.len() == 1 {
                t.full = true;
            } else {
                t.drawings.insert(path[1].as_key());
            }
        } else if k == "layers" {
            t.content = true;
            if path.len() <= 2 || path[2].is_key("cels") {
                t.cels = true;
            }
        } else if CONTENT_KEYS.contains(&k.as_str()) {
            t.content = true;
        } else if k == "artboards" {
            if path.len() <= 2 {
                t.full = true;
            } else if let Some(i) = path[1].index() {
                if path[2].is_key("content") {
                    t.closed.insert(i);
                } else if path[2].is_key("overrides") {
                    t.own.insert(i);
                } else if path[2].is_key("variationOf") {
                    t.full = true;
                }
            } else {
                t.full = true;
            }
        } else if k == "activeArtboard" {
            t.full = true;
        }
    }
    t
}

/// The aliases of a variation among the touched drawing ids (its own, and its original's drawings it has a copy of).
fn aliases_touched(ids: &HashSet<String>, vid: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for id in ids {
        match split_alias(id) {
            None => {
                out.insert(alias_id(id, vid));
            }
            Some((_, v)) if v == vid => {
                out.insert(id.clone());
            }
            _ => {}
        }
    }
    out
}

/// The original drawing ids behind the touched ids, for one variation.
fn touched_originals(ids: &HashSet<String>, vid: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    for id in ids {
        match split_alias(id) {
            None => {
                out.insert(id.clone());
            }
            Some((o, v)) if v == vid => {
                out.insert(o.to_string());
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- keeping it all in step

/// What to do to one variation.
enum Job {
    /// Its original is gone: a plain artboard.
    Detach,
    /// The open one: the layers with every key at its own drawing, and the overrides worked out again.
    Open { layers: Option<Value>, overrides: Option<Obj> },
    /// A closed one: its content worked out again, and its overrides when a colour it changed was recoloured.
    Closed { content: Option<Obj>, overrides: Option<Obj> },
}

/// The open artboard's content, as it would be stored aside (keys the document does not have are left out).
fn open_content(doc: &Obj) -> Obj {
    let mut c = take_content(doc);
    c.retain(|_, v| !v.is_null());
    c
}

/// `sameContent`.
fn same_content(a: Option<&Value>, b: &Obj) -> bool {
    obj(a).is_some_and(|x| eq_objs(x, b))
}

type Fix = Box<dyn FnOnce(&mut Draft)>;

/// What a closed variation's content `cur` changes from its original's `base` (every drawing of the document taken as it is).
pub fn diff_closed(base: &Obj, drawings: &Obj, cur: &Obj, vid: &str) -> Obj {
    diff_content(base, drawings, cur, &Shown { over: HashMap::new(), base: drawings }, vid, None, None)
}

/// `settleVariations`: what to change in the document so that every variation is in step: the open variation's overrides
/// follow what is on the stage, and the others' content follows their original. None when everything already is. Given
/// the change's patches it looks only at what the change touched (a variation whose original did not change is left
/// alone, and so are drawings nobody wrote to); without them it checks everything.
pub fn settle_variations(doc: &Value, patches: Option<&[Patch]>, before: Option<&Before>) -> Option<Fix> {
    // A variation is compared with its original drawing by drawing, field by field: every drawing is read in the open.
    if fl_format::packed::has_stubs(doc) && doc.get("artboards").and_then(Value::as_array).is_some_and(|b| b.iter().any(|a| variation_of(a).is_some())) {
        let open = fl_format::packed::expanded_owned(doc);
        return settle_variations_open(&open, patches, before);
    }
    settle_variations_open(doc, patches, before)
}

fn settle_variations_open(doc: &Value, patches: Option<&[Patch]>, before: Option<&Before>) -> Option<Fix> {
    let d = doc.as_object()?;
    let boards = arr(d.get("artboards"))?;
    if !boards.iter().any(|a| variation_of(a).is_some()) || arr(d.get("editing")).is_some_and(|e| !e.is_empty()) {
        return None;
    }
    let t = patches.map(touch_of);
    let everything = t.as_ref().is_none_or(|t| t.full);
    let open = active_id(d).unwrap_or_default();
    // The original's palette was edited: what a colourway changed in a colour that got recoloured stays its own.
    let renames = match (patches, before) {
        (Some(p), Some(b)) if p.iter().any(|p| p.path.first().is_none_or(|s| s.is_key("palette"))) => {
            let was = base_colours(b.get());
            let now = base_colours(doc);
            let r = if was != now { palette_renames(&was, &now) } else { HashMap::new() };
            (!r.is_empty()).then_some(r)
        }
        _ => None,
    };
    let empty = Obj::new();
    let drawings = obj(d.get("drawings")).unwrap_or(&empty);
    let cur_content: OnceCell<Obj> = OnceCell::new();
    let open_now = || cur_content.get_or_init(|| open_content(d));

    let mut jobs: Vec<(String, Job)> = Vec::new();
    let mut add_drawings: Vec<(String, Value)> = Vec::new();
    let mut drop_drawings: Vec<String> = Vec::new();
    // Whole-table scans (the copies a closed variation no longer needs) only when everything is checked.
    let copies: OnceCell<HashMap<&str, Vec<&str>>> = OnceCell::new();
    let copies_of = |vid: &str| -> Vec<String> {
        let all = copies.get_or_init(|| {
            let mut m: HashMap<&str, Vec<&str>> = HashMap::new();
            for k in drawings.keys() {
                if let Some((_, v)) = split_alias(k) {
                    m.entry(v).or_default().push(k);
                }
            }
            m
        });
        all.get(vid).map(|v| v.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
    };

    for (ai, a) in boards.iter().enumerate() {
        let Some(of) = variation_of(a) else { continue };
        let aid = id_of(a);
        let src_i = boards.iter().position(|x| id_of(x) == of);
        let src = src_i.map(|i| &boards[i]).filter(|s| variation_of(s).is_none());
        let src_i = src.and(src_i);
        let base: Option<&Obj> = src.and_then(|s| if id_of(s) == open { Some(open_now()) } else { obj(s.get("content")) });
        let (Some(src), Some(base)) = (src, base) else {
            // The original is gone: what it has is all it has, as a plain artboard.
            jobs.push((aid.to_string(), Job::Detach));
            continue;
        };
        let src_touched = everything || t.as_ref().is_some_and(|t| if id_of(src) == open { t.content } else { src_i.is_some_and(|i| t.closed.contains(&i)) });
        let mine = if everything { None } else { t.as_ref().map(|t| aliases_touched(&t.drawings, aid)) };
        if aid == open {
            // Its overrides were written directly (a colourway changed): every drawing is checked again, as an override can have become redundant.
            let (tcontent, tcels, town) = t.as_ref().map(|t| (t.content, t.cels, t.own.contains(&ai))).unwrap_or_default();
            let direct = !everything && town;
            if !everything && !src_touched && !tcontent && mine.as_ref().is_none_or(|m| m.is_empty()) && !direct {
                continue;
            }
            // Opened (or keys added): every key gets its own drawing, so no tool can write to the original's.
            let own = if everything || src_touched || tcels { open_aliasing(d, a) } else { None };
            let mut cur = open_now().clone();
            if let Some(o) = &own {
                cur.insert("layers".into(), Value::Array(o.layers.clone()));
            }
            // The drawings the stage shows: the document's, with the new copies over them.
            let shown = Shown { over: own.iter().flat_map(|o| o.drawings.iter().map(|(k, v)| (k.as_str(), v))).collect(), base: drawings };
            let ov_now = obj(a.get("overrides"));
            let check = mine.clone().unwrap_or_default();
            let inc = if everything || src_touched || tcels || direct { None } else { Some(IncrementalDiff { prev: ov_now.and_then(|o| obj(o.get("drawings"))), check: &check }) };
            let ov = diff_content(base, drawings, &cur, &shown, aid, inc, ov_now.and_then(|o| o.get("palette")));
            let changed = !eq_objs(&ov, ov_now.unwrap_or(&empty));
            if changed || own.is_some() {
                let layers = own.as_ref().map(|o| Value::Array(o.layers.clone()));
                if let Some(o) = own {
                    add_drawings.extend(o.drawings);
                }
                jobs.push((aid.to_string(), Job::Open { layers, overrides: changed.then_some(ov) }));
            }
        } else {
            // A colour the original recoloured that this variation had changed: its change moves to the new colour.
            let ov_a = obj(a.get("overrides"));
            let mut rekeyed: Option<Obj> = None;
            if let (Some(r), Some(ov0)) = (&renames, ov_a) {
                if ov0.get("palette").is_some_and(|p| obj(Some(p)).is_some()) {
                    let changes = changes_of(ov0.get("palette"));
                    let mut renamed = false;
                    let moved: Vec<Change> = changes
                        .iter()
                        .map(|(f, to)| match r.get(&rgb_key(f)) {
                            Some(n) => {
                                renamed = true;
                                (n.clone(), to.clone())
                            }
                            None => (f.clone(), to.clone()),
                        })
                        .collect();
                    if renamed {
                        let next = tidy_changes(&moved);
                        let mut rest = ov0.clone();
                        rest.shift_remove("palette");
                        if !next.is_empty() {
                            rest.insert("palette".into(), Value::Object(make(vec![("changes", changes_value(&next))])));
                        }
                        rekeyed = Some(rest);
                    }
                }
            }
            let ov_now: &Obj = rekeyed.as_ref().or(ov_a).unwrap_or(&empty);
            let is_rekeyed = rekeyed.is_some();
            let mut touched: Option<HashSet<String>> = if everything { None } else { t.as_ref().map(|t| touched_originals(&t.drawings, aid)) };
            // Only drawings the variation overrides or recolours have a copy of its own; the others are the original's and follow it by themselves.
            let mut own = OwnCopies::new(ov_now, drawings);
            // Copies of drawings that are gone or no longer need one (the original's key was deleted or changed): dropped with the rest.
            let mut stray: Vec<String> = Vec::new();
            if let Some(tc) = &mut touched {
                for o in tc.clone() {
                    if !own.has(&o) {
                        tc.remove(&o);
                        let copy = alias_id(&o, aid);
                        if drawings.contains_key(&copy) {
                            stray.push(copy);
                        }
                    }
                }
            }
            let town = t.as_ref().is_some_and(|t| t.own.contains(&ai));
            if !everything && !src_touched && !town && touched.as_ref().is_none_or(|x| x.is_empty()) && !is_rekeyed && stray.is_empty() {
                continue;
            }
            let (content, mut drawings_made) = resolve_content(base, drawings, ov_now, aid, drawings, &mut Blobs::new());
            // Looking only at what changed, the copies of the touched drawings are worked out again even when no key shows them now.
            if !everything && !is_rekeyed && a.get("content").is_some() {
                for o in touched.iter().flatten() {
                    let alias = alias_id(o, aid);
                    if drawings.contains_key(&alias) && !drawings_made.iter().any(|(k, _)| *k == alias) {
                        if let Some(made) = alias_drawing(drawings, ov_now, o, &alias, drawings, &mut Blobs::new()) {
                            drawings_made.push((alias, Value::Object(made)));
                        }
                    }
                }
            }
            let stale: Vec<(String, Value)> = drawings_made.into_iter().filter(|(k, v)| drawings.get(k) != Some(v)).collect();
            let unused: Vec<String> = if everything || is_rekeyed || town { copies_of(aid).into_iter().filter(|k| split_alias(k).is_some_and(|(o, _)| !own.has(o))).collect() } else { stray };
            let same = same_content(a.get("content"), &content);
            if !same || !stale.is_empty() || !unused.is_empty() || is_rekeyed {
                drop_drawings.extend(unused);
                add_drawings.extend(stale);
                jobs.push((aid.to_string(), Job::Closed { content: (!same).then_some(content), overrides: rekeyed }));
            }
        }
    }
    if jobs.is_empty() {
        return None;
    }
    Some(Box::new(move |d: &mut Draft| {
        // One patch for each entry: putting the whole table aside would cost the size of the table.
        for k in &drop_drawings {
            d.put_key(&path!["drawings"], k, None);
        }
        for (k, v) in add_drawings {
            if d.get(&path!["drawings", &k]) != Some(&v) {
                d.put_key(&path!["drawings"], &k, Some(v));
            }
        }
        for (id, job) in jobs {
            let Some(i) = d.get(&path!["artboards"]).and_then(Value::as_array).and_then(|l| l.iter().position(|x| id_of(x) == id)) else { continue };
            let at = path!["artboards", i];
            match job {
                Job::Detach => {
                    d.put_key(&at, "variationOf", None);
                    d.put_key(&at, "overrides", None);
                }
                Job::Open { layers, overrides } => {
                    if let Some(l) = layers {
                        d.put_key(&path![], "layers", Some(l));
                    }
                    if let Some(o) = overrides {
                        d.put_key(&at, "overrides", Some(Value::Object(o)));
                    }
                }
                Job::Closed { content, overrides } => {
                    if let Some(c) = content {
                        d.put_key(&at, "content", Some(Value::Object(c)));
                    }
                    if let Some(o) = overrides {
                        d.put_key(&at, "overrides", Some(Value::Object(o)));
                    }
                }
            }
        }
    }))
}

// ---------------------------------------------------------------- what a variation shares

/// What stays shared with the original (not overridable), and the plain sentence for when someone tries to change it from a variation.
fn shared_note(key: &str) -> Option<&'static str> {
    Some(match key {
        "symbols" => "Symbols are shared with the original. Change them there, or detach this variation.",
        "swatches" => "Swatches are shared with the original. Change them there, or detach this variation.",
        "folders" => "Layer folders are shared with the original. Change them there, or detach this variation.",
        "tileset" => "Tiles are shared with the original. Change them there, or detach this variation.",
        "palette" => "The palette is shared with the original. Change it there, or detach this variation.",
        _ => return None,
    })
}

/// `openVariation`: true when the open artboard is a variation (what it shares with the original is then not to be written).
fn editing_variation(doc: &Obj) -> bool {
    let boards = list(doc.get("artboards"));
    if !boards.iter().any(|a| variation_of(a).is_some()) {
        return false;
    }
    let Some(open) = active_id(doc) else { return false };
    boards.iter().find(|a| id_of(a) == open).is_some_and(|a| variation_of(a).is_some())
}

/// `onlyAddedSwatches`: true when `next`'s swatches are `before`'s with more at the end (nothing renamed, recoloured, removed or reordered).
fn only_added_swatches(before: &Value, next: &Value) -> bool {
    let a = list(before.get("swatches"));
    let b = list(next.get("swatches"));
    b.len() >= a.len() && a.iter().zip(b).all(|(x, y)| eq(x, y))
}

/// `sharedEditNote`: the sentence to say when the open artboard is a variation and something it shares (`symbols`, `swatches`, `folders`,
/// `tileset`, `palette`) is about to be changed, else None.
pub fn shared_edit_note(doc: &Value, what: &str) -> Option<&'static str> {
    doc.as_object().filter(|o| editing_variation(o)).and_then(|_| shared_note(what))
}

/// The guard: a change that writes what a variation shares is refused whole, with the sentence, so no edit is lost or
/// leaks into the original. Adding a swatch is let through (it is shared and harmless: the original gets it too);
/// changing or removing one is not.
pub fn guard_variations(before: &Before, next: &Value, patches: &[Patch]) -> Option<String> {
    if !next.as_object().is_some_and(editing_variation) {
        return None;
    }
    for p in patches {
        let Some(Seg::Key(key)) = p.path.first() else { continue };
        let Some(note) = shared_note(key) else { continue };
        if key == "swatches" && only_added_swatches(before.get(), next) {
            continue;
        }
        return Some(note.to_string());
    }
    None
}

/// Puts the variations' settler and guard on a store.
pub fn install(store: &mut Store) {
    // Last of all, seeing the others' patches too (src/artboards/variations.ts registers it with `last`).
    store.add_last_settler(Box::new(|doc: &Value, ctx: &SettleContext| settle_variations(doc, Some(ctx.patches), Some(ctx.before))));
    store.add_guard(Box::new(guard_variations));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_document_without_variations_settles_to_nothing() {
        let doc = json!({"artboards": [{"id": "a"}, {"id": "b"}], "layers": []});
        assert!(settle_variations(&doc, Some(&[]), None).is_none());
        assert!(settle_variations(&json!({"layers": []}), None, None).is_none());
    }

    #[test]
    fn plain_data_equality_counts_numbers_as_numbers() {
        assert!(deep_equal(Some(&json!({"a": [1, {"b": 2}]})), Some(&json!({"a": [1.0, {"b": 2.0}]}))));
        assert!(!deep_equal(Some(&json!({"a": 1})), Some(&json!({"a": 1, "b": null}))));
        assert!(!deep_equal(Some(&json!(null)), None));
    }

    #[test]
    fn a_colour_changed_in_place_is_a_rename_and_a_move_is_not() {
        let c = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let r = palette_renames(&c(&["#ff0000", "#00ff00", "#ffffff"]), &c(&["#aa0000", "#00ff00", "#ffffff"]));
        assert_eq!(r.get(&0xff0000).map(String::as_str), Some("#aa0000"));
        assert!(palette_renames(&c(&["#ff0000", "#00ff00"]), &c(&["#00ff00", "#ff0000"])).is_empty());
        assert!(palette_renames(&c(&["#ff0000", "#00ff00"]), &c(&["#ff0000", "#00ff00", "#0000ff"])).is_empty());
    }

    #[test]
    fn what_a_change_touched_is_read_from_its_patches() {
        let p = |path: Vec<Seg>| Patch::replace(path, json!(1));
        let t = touch_of(&[p(path!["drawings", "d1", "shapes", 0usize, "fill"]), p(path!["layers", 0usize, "name"]), p(path!["artboards", 2usize, "content", "background"]), p(path!["artboards", 1usize, "overrides"])]);
        assert!(!t.full && t.content && !t.cels);
        assert!(t.drawings.contains("d1") && t.closed.contains(&2) && t.own.contains(&1));
        assert!(touch_of(&[p(path!["layers", 0usize, "cels", 1usize, "length"])]).cels);
        assert!(touch_of(&[p(path!["activeArtboard"])]).full);
        assert!(touch_of(&[p(path!["drawings"])]).full);
    }
}
