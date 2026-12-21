//! Changing the document and keeping what changed, the job immer's `produceWithPatches` does for the TypeScript store.
//!
//! A recipe gets a [`Draft`]: it reads the document freely and asks for a place to change with [`Draft::at`]. The
//! first time a place is asked for, its value is put aside. When the recipe is done, only those places are compared
//! with what was put aside, so a change costs what it touched, not the size of the document.
//!
//! The patches come out the way immer writes them (`add`, `remove`, `replace` at a path; arrays grow and shrink at the
//! end), so today's Frameling can run them, and a file's saved steps read the same. They are not always the very
//! same list immer would make for the same change: immer follows which objects a recipe assigned, this compares
//! values. Both take the document to the same place. One difference shows: putting back an equal value is no change
//! here, where immer counts a newly made but equal object as one.

use fl_format::patch::{Op, Patch, Seg};
use serde_json::Value;

/// A path into the document: `path!["drawings", id, "shapes", 3]`.
#[macro_export]
macro_rules! path {
    () => { Vec::<fl_format::patch::Seg>::new() };
    ($($s:expr),+ $(,)?) => { vec![$(fl_format::patch::Seg::from($s)),+] };
}

/// The value at `path`, if the path leads somewhere.
pub fn get<'a>(v: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let mut at = v;
    for seg in path {
        at = match at {
            Value::Object(o) => o.get(&seg.as_key())?,
            Value::Array(a) => a.get(seg.index()?)?,
            _ => return None,
        };
    }
    Some(at)
}

pub fn get_mut<'a>(v: &'a mut Value, path: &[Seg]) -> Option<&'a mut Value> {
    let mut at = v;
    for seg in path {
        at = match at {
            Value::Object(o) => o.get_mut(&seg.as_key())?,
            Value::Array(a) => a.get_mut(seg.index()?)?,
            _ => return None,
        };
    }
    Some(at)
}

fn starts_with(path: &[Seg], prefix: &[Seg]) -> bool {
    path.len() >= prefix.len() && path.iter().zip(prefix).all(|(a, b)| same_seg(a, b))
}

/// `3` and `"3"` are the same place in an array.
fn same_seg(a: &Seg, b: &Seg) -> bool {
    a == b || a.as_key() == b.as_key()
}

/// The document while a recipe changes it.
pub struct Draft<'a> {
    doc: &'a mut Value,
    /// Places the recipe asked to change, each with its value from before. Never one inside another.
    saved: Vec<(Vec<Seg>, Value)>,
    /// `saved` by place, so a recipe that changes thousands of places (a big selection moved) is not asked "is this one inside
    /// another?" of each of them: the places, and how many of them lie at or below each place.
    saved_at: std::collections::HashSet<Vec<String>>,
    saved_below: std::collections::HashMap<Vec<String>, u32>,
    /// Keys put in or taken out by [`Draft::put_key`], each with what it held before (None: it was not there).
    keyed: Vec<(Vec<Seg>, Option<Value>)>,
    /// Items added at the end of an array by [`Draft::append`], each with the length the array had before.
    appended: Vec<(Vec<Seg>, usize)>,
    /// Packed drawings a read had to open (a read cannot open one where it stands): kept until the recipe is done, so what
    /// the read handed out stays where it is.
    opened: std::cell::RefCell<Vec<std::sync::Arc<Value>>>,
}

impl<'a> Draft<'a> {
    pub fn new(doc: &'a mut Value) -> Self {
        Draft { doc, saved: Vec::new(), saved_at: Default::default(), saved_below: Default::default(), keyed: Vec::new(), appended: Vec::new(), opened: Default::default() }
    }

    /// Is this place at or inside one the recipe already asked for?
    fn inside_saved(&self, path: &[Seg]) -> bool {
        if self.saved_at.is_empty() {
            return false;
        }
        let key: Vec<String> = path.iter().map(Seg::as_key).collect();
        (0..=key.len()).any(|n| self.saved_at.contains(&key[..n]))
    }

    fn note_saved(&mut self, path: &[Seg], add: bool) {
        let key: Vec<String> = path.iter().map(Seg::as_key).collect();
        if add {
            self.saved_at.insert(key.clone());
        } else {
            self.saved_at.remove(&key);
        }
        for n in 0..=key.len() {
            let c = self.saved_below.entry(key[..n].to_vec()).or_insert(0);
            *c = if add { *c + 1 } else { c.saturating_sub(1) };
        }
    }

    /// The document as the recipe has left it so far.
    pub fn doc(&self) -> &Value {
        self.doc
    }

    /// Reads at a path. A packed drawing on the way (or at the end) is read from its unpacked copy.
    pub fn get(&self, path: &[Seg]) -> Option<&Value> {
        let mut at: &Value = self.doc;
        for seg in path {
            at = match at {
                Value::Object(o) => o.get(&seg.as_key())?,
                Value::Array(a) => a.get(seg.index()?)?,
                _ => return None,
            };
            if fl_format::packed::is_stub(at) {
                if let fl_format::packed::Drawing::Shared(a) = fl_format::packed::resolve(at) {
                    let p: *const Value = std::sync::Arc::as_ptr(&a);
                    let mut held = self.opened.borrow_mut();
                    if !held.iter().any(|h| std::sync::Arc::as_ptr(h) == p) {
                        held.push(a);
                    }
                    // The Arc is held in `opened` until the draft is dropped, and what is inside it never changes.
                    at = unsafe { &*p };
                }
            }
        }
        Some(at)
    }

    /// Opens the packed drawings along `path` where they stand, the last place too: what is about to change there is a plain tree.
    fn open(&mut self, path: &[Seg]) {
        fl_format::packed::open_path(self.doc, path);
    }

    /// The value at `path`, to change. None when the path doesn't lead anywhere (nothing is put aside then).
    pub fn at(&mut self, path: &[Seg]) -> Option<&mut Value> {
        self.open(path);
        // Inside a key the recipe put in or took out with `put_key`: that key's final value is what the patches say, so what is
        // changed inside it afterwards is already covered (putting it aside as well would add the change twice).
        let in_keyed = self.keyed.iter().any(|(p, _)| starts_with(path, p));
        if !in_keyed && !self.inside_saved(path) {
            let mut old = get(self.doc, path)?.clone();
            // Places inside this one that were changed already: their values from before go back into the copy.
            let mut i = 0;
            let any_below = self.saved_below.get(&path.iter().map(Seg::as_key).collect::<Vec<_>>()).is_some_and(|c| *c > 0);
            while any_below && i < self.saved.len() {
                if starts_with(&self.saved[i].0, path) {
                    let (p, v) = self.saved.swap_remove(i);
                    self.note_saved(&p, false);
                    if let Some(slot) = get_mut(&mut old, &p[path.len()..]) {
                        *slot = v;
                    }
                } else {
                    i += 1;
                }
            }
            // Keys put in or taken out inside this place: what they held before goes back into the copy.
            let mut i = 0;
            while i < self.keyed.len() {
                if starts_with(&self.keyed[i].0, path) && self.keyed[i].0.len() > path.len() {
                    let (p, v) = self.keyed.remove(i);
                    let (last, parent) = p[path.len()..].split_last().expect("a key below the place");
                    if let Some(Value::Object(o)) = get_mut(&mut old, parent) {
                        match v {
                            Some(v) => {
                                o.insert(last.as_key(), v);
                            }
                            None => {
                                o.shift_remove(&last.as_key());
                            }
                        }
                    }
                } else {
                    i += 1;
                }
            }
            self.note_saved(path, true);
            self.saved.push((path.to_vec(), old));
        }
        get_mut(self.doc, path)
    }

    /// The whole document, to change (puts all of it aside: for the rare recipe that swaps the document).
    pub fn root(&mut self) -> &mut Value {
        self.at(&[]).expect("the root is always there")
    }

    /// Sets a key on the object at `path`. False when there is no object there.
    pub fn set(&mut self, path: &[Seg], key: &str, value: Value) -> bool {
        match self.at(path) {
            Some(Value::Object(o)) => {
                o.insert(key.to_string(), value);
                true
            }
            _ => false,
        }
    }

    /// Puts `value` at `key` of the object at `parent` (None takes the key away), without putting the rest of that
    /// object aside: the way to add or drop one entry of a big table (the drawings) for the price of the entry. False
    /// when there is no object at `parent`.
    pub fn put_key(&mut self, parent: &[Seg], key: &str, value: Option<Value>) -> bool {
        self.open(parent);
        let mut path = parent.to_vec();
        path.push(Seg::Key(key.to_string()));
        let inside_saved = self.inside_saved(&path);
        let Some(Value::Object(o)) = get_mut(self.doc, parent) else { return false };
        let old = o.get(key).cloned();
        match value {
            Some(v) => {
                o.insert(key.to_string(), v);
            }
            None => {
                o.shift_remove(key);
            }
        }
        // Inside a key put in earlier (a field of a drawing added in this same step): that key's own patches already say it.
        if !inside_saved && !self.keyed.iter().any(|(p, _)| starts_with(&path, p)) {
            self.keyed.push((path, old));
        }
        true
    }

    /// Adds `value` at the end of the array at `parent` without putting the rest of the array aside: the way to add one shape to a
    /// drawing of thousands for the price of the one. The patches are the same as `at` and a push would make. False when there is
    /// no array there.
    pub fn append(&mut self, parent: &[Seg], value: Value) -> bool {
        self.open(parent);
        // Inside a place the recipe already asked for, the final comparison sees it.
        let covered = self.inside_saved(parent) || self.keyed.iter().any(|(p, _)| starts_with(parent, p));
        let Some(Value::Array(a)) = get_mut(self.doc, parent) else { return false };
        let before = a.len();
        a.push(value);
        if !covered {
            self.appended.push((parent.to_vec(), before));
        }
        true
    }

    /// The patches the recipe made, and the ones that take them back.
    pub fn finish(self) -> (Vec<Patch>, Vec<Patch>) {
        let mut patches = Vec::new();
        let mut inverse = Vec::new();
        for (path, old) in self.keyed {
            let mut p = path.clone();
            match (old, get(self.doc, &path)) {
                (None, Some(new)) => {
                    add(&mut patches, &p, new);
                    inverse.push(Patch::remove(path));
                }
                (Some(old), None) => {
                    patches.push(Patch::remove(path.clone()));
                    add(&mut inverse, &p, &old);
                }
                (Some(old), Some(new)) => diff(&mut p, &old, new, &mut patches, &mut inverse),
                (None, None) => {}
            }
        }
        for (path, old) in self.saved {
            if let Some(new) = get(self.doc, &path) {
                let mut p = path.clone();
                diff(&mut p, &old, new, &mut patches, &mut inverse);
            }
        }
        // Items added at the end of an array, one add each (and, taking them back, a remove each from the last).
        let mut ends: Vec<(Vec<Seg>, usize)> = Vec::new();
        for (path, before) in &self.appended {
            if !ends.iter().any(|(p, _)| p == path) {
                ends.push((path.clone(), *before));
            }
        }
        for (path, before) in ends {
            let Some(Value::Array(now)) = get(self.doc, &path) else { continue };
            for (i, v) in now.iter().enumerate().skip(before) {
                let mut p = path.clone();
                p.push(Seg::Index(i as i64));
                add(&mut patches, &p, v);
            }
            for i in (before..now.len()).rev() {
                let mut p = path.clone();
                p.push(Seg::Index(i as i64));
                inverse.push(Patch::remove(p));
            }
        }
        (patches, inverse)
    }
}

/// Runs a recipe on the document in place. Returns the patches and their inverse; both are empty when nothing changed.
pub fn produce(doc: &mut Value, recipe: impl FnOnce(&mut Draft)) -> (Vec<Patch>, Vec<Patch>) {
    let mut d = Draft::new(doc);
    recipe(&mut d);
    d.finish()
}

fn is_container(v: &Value) -> bool {
    matches!(v, Value::Object(_) | Value::Array(_))
}

/// Two array items are the same thing changed (look inside) rather than one thing put in place of another (replace
/// it whole): when both are objects with the same `id`, or neither has one.
fn same_item(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.get("id") == y.get("id"),
        (Value::Array(_), Value::Array(_)) => true,
        _ => false,
    }
}

fn add(p: &mut Vec<Patch>, path: &[Seg], v: &Value) {
    p.push(Patch { op: Op::Add, path: path.to_vec(), value: Some(v.clone()) });
}

fn replace(p: &mut Vec<Patch>, path: &[Seg], v: &Value) {
    p.push(Patch::replace(path.to_vec(), v.clone()));
}

fn diff(path: &mut Vec<Seg>, old: &Value, new: &Value, patches: &mut Vec<Patch>, inverse: &mut Vec<Patch>) {
    if old == new {
        return;
    }
    // A packed drawing is one value: it is put in place whole, never compared a field at a time (and one opened with nothing
    // changed in it is no change).
    if fl_format::packed::is_stub(old) || fl_format::packed::is_stub(new) {
        if *fl_format::packed::resolve(old) == *fl_format::packed::resolve(new) {
            return;
        }
        replace(patches, path, new);
        replace(inverse, path, old);
        return;
    }
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, va) in a {
                path.push(Seg::Key(k.clone()));
                match b.get(k) {
                    None => {
                        patches.push(Patch::remove(path.clone()));
                        add(inverse, path, va);
                    }
                    Some(vb) if is_container(va) && is_container(vb) && std::mem::discriminant(va) == std::mem::discriminant(vb) => diff(path, va, vb, patches, inverse),
                    Some(vb) if va != vb => {
                        replace(patches, path, vb);
                        replace(inverse, path, va);
                    }
                    _ => {}
                }
                path.pop();
            }
            for (k, vb) in b {
                if !a.contains_key(k) {
                    path.push(Seg::Key(k.clone()));
                    add(patches, path, vb);
                    inverse.push(Patch::remove(path.clone()));
                    path.pop();
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            let m = a.len().min(b.len());
            // A list of plain values (points, a palette) that changed other than at the end goes whole: one patch, not hundreds.
            let flat = a.iter().chain(b.iter()).all(|v| !is_container(v));
            if flat && a[..m] != b[..m] {
                replace(patches, path, new);
                replace(inverse, path, old);
                return;
            }
            for i in 0..m {
                if a[i] == b[i] {
                    continue;
                }
                path.push(Seg::Index(i as i64));
                if same_item(&a[i], &b[i]) {
                    diff(path, &a[i], &b[i], patches, inverse);
                } else {
                    replace(patches, path, &b[i]);
                    replace(inverse, path, &a[i]);
                }
                path.pop();
            }
            if b.len() > a.len() {
                for (i, v) in b.iter().enumerate().skip(a.len()) {
                    path.push(Seg::Index(i as i64));
                    add(patches, path, v);
                    path.pop();
                }
                for i in (a.len()..b.len()).rev() {
                    path.push(Seg::Index(i as i64));
                    inverse.push(Patch::remove(path.clone()));
                    path.pop();
                }
            } else if a.len() > b.len() {
                for i in (b.len()..a.len()).rev() {
                    path.push(Seg::Index(i as i64));
                    patches.push(Patch::remove(path.clone()));
                    path.pop();
                }
                for (i, v) in a.iter().enumerate().skip(b.len()) {
                    path.push(Seg::Index(i as i64));
                    add(inverse, path, v);
                    path.pop();
                }
            }
        }
        _ => {
            replace(patches, path, new);
            replace(inverse, path, old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fl_format::patch::apply_patches;
    use serde_json::json;

    fn check(start: Value, recipe: impl FnOnce(&mut Draft), want: Value) -> (Vec<Patch>, Vec<Patch>) {
        let mut doc = start.clone();
        let (p, inv) = produce(&mut doc, recipe);
        assert_eq!(doc, want);
        let mut fwd = start.clone();
        apply_patches(&mut fwd, &p).unwrap();
        assert_eq!(fwd, want, "patches take the start to the result");
        let mut back = doc.clone();
        apply_patches(&mut back, &inv).unwrap();
        assert_eq!(back, start, "the inverse takes it back");
        (p, inv)
    }

    #[test]
    fn appending_costs_the_new_items_and_makes_the_same_patches_a_push_does() {
        let start = json!({"d": {"shapes": [{"id": "a"}, {"id": "b"}]}});
        let (p, inv) = check(start.clone(), |d| {
            d.append(&path!["d", "shapes"], json!({"id": "c"}));
            d.append(&path!["d", "shapes"], json!({"id": "e"}));
        }, json!({"d": {"shapes": [{"id": "a"}, {"id": "b"}, {"id": "c"}, {"id": "e"}]}}));
        assert_eq!(p.len(), 2);
        assert_eq!(inv.len(), 2);
        // The same as pushing inside `at`.
        let mut doc = start.clone();
        let (p2, inv2) = produce(&mut doc, |d| {
            if let Some(Value::Array(a)) = d.at(&path!["d", "shapes"]) {
                a.push(json!({"id": "c"}));
                a.push(json!({"id": "e"}));
            }
        });
        assert_eq!((p, inv), (p2, inv2));
        // Mixed with a change inside the same array.
        check(start, |d| {
            d.at(&path!["d", "shapes", 0usize]).unwrap()["x"] = json!(1);
            d.append(&path!["d", "shapes"], json!({"id": "c"}));
        }, json!({"d": {"shapes": [{"id": "a", "x": 1}, {"id": "b"}, {"id": "c"}]}}));
    }

    #[test]
    fn keys_added_changed_removed() {
        let (p, _) = check(json!({"a": 1, "b": {"c": 2, "d": 3}}), |d| {
            let b = d.at(&path!["b"]).unwrap();
            b["c"] = json!(5);
            b.as_object_mut().unwrap().remove("d");
            b["e"] = json!([1]);
        }, json!({"a": 1, "b": {"c": 5, "e": [1]}}));
        assert_eq!(p.len(), 3);
    }

    #[test]
    fn nothing_changed_is_no_patch() {
        let (p, inv) = check(json!({"a": [1, 2]}), |d| {
            d.at(&path!["a"]).unwrap()[0] = json!(1);
        }, json!({"a": [1, 2]}));
        assert!(p.is_empty() && inv.is_empty());
    }

    #[test]
    fn arrays_grow_and_shrink_at_the_end() {
        let (p, inv) = check(json!({"s": [{"id": "a"}, {"id": "b"}]}), |d| {
            d.at(&path!["s"]).unwrap().as_array_mut().unwrap().push(json!({"id": "c"}));
        }, json!({"s": [{"id": "a"}, {"id": "b"}, {"id": "c"}]}));
        assert_eq!(p, vec![Patch { op: Op::Add, path: path!["s", 2usize], value: Some(json!({"id": "c"})) }]);
        assert_eq!(inv, vec![Patch::remove(path!["s", 2usize])]);
        check(json!({"s": [{"id": "a"}, {"id": "b"}, {"id": "c"}]}), |d| {
            d.at(&path!["s"]).unwrap().as_array_mut().unwrap().remove(0);
        }, json!({"s": [{"id": "b"}, {"id": "c"}]}));
        check(json!({"s": [1, 2, 3, 4]}), |d| {
            d.at(&path!["s"]).unwrap().as_array_mut().unwrap().truncate(1);
        }, json!({"s": [1]}));
    }

    #[test]
    fn inner_place_then_outer_place() {
        check(json!({"l": [{"id": "a", "x": 1}, {"id": "b", "x": 2}]}), |d| {
            d.at(&path!["l", 1usize, "x"]).map(|v| *v = json!(9));
            d.at(&path!["l", 0usize]).unwrap()["x"] = json!(7);
            let l = d.at(&path!["l"]).unwrap().as_array_mut().unwrap();
            l.reverse();
        }, json!({"l": [{"id": "b", "x": 9}, {"id": "a", "x": 7}]}));
    }

    #[test]
    fn flat_lists_go_whole() {
        let (p, _) = check(json!({"pts": [1, 2, 3, 4]}), |d| {
            for v in d.at(&path!["pts"]).unwrap().as_array_mut().unwrap() {
                *v = json!(v.as_f64().unwrap() * 2.0);
            }
        }, json!({"pts": [2.0, 4.0, 6.0, 8.0]}));
        assert_eq!(p.len(), 1);
        let (p, _) = check(json!({"pts": [1, 2]}), |d| {
            d.at(&path!["pts"]).unwrap().as_array_mut().unwrap().extend([json!(3), json!(4)]);
        }, json!({"pts": [1, 2, 3, 4]}));
        assert_eq!(p.len(), 2, "growing at the end adds only the new ones");
    }

    #[test]
    fn keys_put_in_and_taken_out_cost_only_the_key() {
        let start = json!({"t": {"a": {"x": [1, 2]}, "b": {"y": 1}}, "o": 1});
        let mut doc = start.clone();
        let (p, inv) = produce(&mut doc, |d| {
            assert!(d.put_key(&path!["t"], "c", Some(json!({"z": 3}))));
            assert!(d.put_key(&path!["t"], "a", None));
            assert!(d.put_key(&path!["t"], "b", Some(json!({"y": 2}))));
            assert!(!d.put_key(&path!["nowhere"], "k", Some(json!(1))));
        });
        assert_eq!(doc, json!({"t": {"b": {"y": 2}, "c": {"z": 3}}, "o": 1}));
        assert_eq!(p.len(), 3);
        let mut fwd = start.clone();
        apply_patches(&mut fwd, &p).unwrap();
        assert_eq!(fwd, doc, "patches take the start to the result");
        let mut back = doc.clone();
        apply_patches(&mut back, &inv).unwrap();
        assert_eq!(back, start, "the inverse takes it back");
    }

    #[test]
    fn a_key_put_in_then_its_place_asked_for() {
        let start = json!({"t": {"a": 1}});
        let mut doc = start.clone();
        let (p, inv) = produce(&mut doc, |d| {
            d.put_key(&path!["t"], "b", Some(json!(2)));
            d.at(&path!["t"]).unwrap()["a"] = json!(5);
        });
        assert_eq!(doc, json!({"t": {"a": 5, "b": 2}}));
        let mut fwd = start.clone();
        apply_patches(&mut fwd, &p).unwrap();
        assert_eq!(fwd, doc);
        let mut back = doc.clone();
        apply_patches(&mut back, &inv).unwrap();
        assert_eq!(back, start);
    }

    #[test]
    fn a_key_set_inside_a_key_just_put_in_undoes_whole() {
        let start = json!({"t": {}, "n": 1});
        let mut doc = start.clone();
        let (p, inv) = produce(&mut doc, |d| {
            d.put_key(&path!["t"], "new", Some(json!({"shapes": [1]})));
            d.put_key(&path!["t", "new"], "shapes", Some(json!([2])));
            *d.at(&path!["n"]).unwrap() = json!(2);
        });
        let mut fwd = start.clone();
        apply_patches(&mut fwd, &p).unwrap();
        assert_eq!(fwd, doc);
        let mut back = doc.clone();
        apply_patches(&mut back, &inv).unwrap();
        assert_eq!(back, start);
    }

    #[test]
    fn missing_path_is_none() {
        let mut doc = json!({"a": 1});
        let (p, _) = produce(&mut doc, |d| assert!(d.at(&path!["b", "c"]).is_none()));
        assert!(p.is_empty());
    }
}
