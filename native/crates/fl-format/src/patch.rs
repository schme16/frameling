//! Patches on the document, the way immer's `applyPatches` runs them, and `applyKeepingQuiet` (`src/core/quiet.ts`).
//!
//! The document is the plain `serde_json::Value` the loader gives out, so a patch is a change at a path in it: the
//! undo and redo steps a file carries are lists of these. Typed arrays in a patch's value are the same `{"$blob": key}`
//! placeholders the document uses, with the bytes in the blob map.

use serde_json::Value;

use crate::load::js::*;

/// One step of a patch's path: an object key or an array index, as the file wrote it.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Key(String),
    Index(i64),
}

impl Seg {
    pub fn to_value(&self) -> Value {
        match self {
            Seg::Key(k) => Value::String(k.clone()),
            Seg::Index(i) => Value::from(*i),
        }
    }
    pub fn is_key(&self, k: &str) -> bool {
        matches!(self, Seg::Key(s) if s == k)
    }
    /// `String(seg)`, as a map key.
    pub fn as_key(&self) -> String {
        match self {
            Seg::Key(k) => k.clone(),
            Seg::Index(i) => i.to_string(),
        }
    }
    /// The array index this names, the way JavaScript reads `arr[seg]`.
    pub fn index(&self) -> Option<usize> {
        match self {
            Seg::Index(i) if *i >= 0 => Some(*i as usize),
            Seg::Key(k) if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) && (k == "0" || !k.starts_with('0')) => k.parse().ok(),
            _ => None,
        }
    }
}

impl From<&str> for Seg {
    fn from(k: &str) -> Self {
        Seg::Key(k.to_string())
    }
}
impl From<String> for Seg {
    fn from(k: String) -> Self {
        Seg::Key(k)
    }
}
impl From<&String> for Seg {
    fn from(k: &String) -> Self {
        Seg::Key(k.clone())
    }
}
impl From<usize> for Seg {
    fn from(i: usize) -> Self {
        Seg::Index(i as i64)
    }
}
impl From<i64> for Seg {
    fn from(i: i64) -> Self {
        Seg::Index(i)
    }
}
impl From<&Seg> for Seg {
    fn from(s: &Seg) -> Self {
        s.clone()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Remove,
    Replace,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Add => "add",
            Op::Remove => "remove",
            Op::Replace => "replace",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub op: Op,
    pub path: Vec<Seg>,
    /// Left out for a removal.
    pub value: Option<Value>,
}

impl Patch {
    pub fn replace(path: Vec<Seg>, value: Value) -> Self {
        Patch { op: Op::Replace, path, value: Some(value) }
    }
    pub fn remove(path: Vec<Seg>) -> Self {
        Patch { op: Op::Remove, path, value: None }
    }
    /// `{ op, path, value }`, the way immer writes a patch.
    pub fn to_value(&self) -> Value {
        let mut o = make(vec![("op", self.op.name().into()), ("path", Value::Array(self.path.iter().map(Seg::to_value).collect()))]);
        if let Some(v) = &self.value {
            o.insert("value".into(), v.clone());
        }
        Value::Object(o)
    }
}

/// The patch cannot be run on this document (its path does not lead anywhere).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfit;

fn child<'a>(base: &'a mut Value, seg: &Seg) -> Option<&'a mut Value> {
    match base {
        Value::Object(o) => o.get_mut(&seg.as_key()),
        Value::Array(a) => seg.index().and_then(|i| a.get_mut(i)),
        _ => None,
    }
}

fn apply_one(doc: &mut Value, p: &Patch) -> Result<(), Unfit> {
    let Some((last, walk)) = p.path.split_last() else {
        if p.op == Op::Replace {
            *doc = p.value.clone().unwrap_or(Value::Null);
            return Ok(());
        }
        return Err(Unfit);
    };
    let mut base = doc;
    for seg in walk {
        if seg.is_key("__proto__") || seg.is_key("constructor") {
            return Err(Unfit);
        }
        base = child(base, seg).ok_or(Unfit)?;
        // A packed drawing is opened where it stands when a patch reaches inside it.
        crate::packed::unpack_in_place(base);
        if !matches!(base, Value::Object(_) | Value::Array(_)) {
            return Err(Unfit);
        }
    }
    let value = || p.value.clone().unwrap_or(Value::Null);
    match base {
        Value::Object(o) => {
            let k = last.as_key();
            if p.op == Op::Remove {
                o.shift_remove(&k);
            } else {
                o.insert(k, value());
            }
        }
        Value::Array(a) => match (p.op, last) {
            (Op::Replace, Seg::Key(k)) if k == "length" => {
                // `arr.length = n`: cut short, or grown with holes (which JSON writes as null).
                let len = p.value.as_ref().and_then(|v| v.as_f64()).filter(|v| *v >= 0.0 && v.fract() == 0.0).ok_or(Unfit)? as usize;
                a.resize(len, Value::Null);
            }
            (Op::Add, Seg::Key(k)) if k == "-" => a.push(value()),
            (op, seg) => {
                let i = seg.index().ok_or(Unfit)?;
                match op {
                    Op::Add => a.insert(i.min(a.len()), value()),
                    Op::Remove => {
                        if i < a.len() {
                            a.remove(i);
                        }
                    }
                    Op::Replace => {
                        if i >= a.len() {
                            a.resize(i + 1, Value::Null);
                        }
                        a[i] = value();
                    }
                }
            }
        },
        _ => return Err(Unfit),
    }
    Ok(())
}

/// `applyPatches(doc, patches)`, in place. On `Err` the patches before the one that failed have been run.
pub fn apply_patches(doc: &mut Value, patches: &[Patch]) -> Result<(), Unfit> {
    // A patch that replaces the whole document makes everything before it moot.
    let from = patches.iter().rposition(|p| p.path.is_empty() && p.op == Op::Replace);
    let list = match from {
        Some(i) => {
            *doc = patches[i].value.clone().unwrap_or(Value::Null);
            &patches[i + 1..]
        }
        None => patches,
    };
    for p in list {
        apply_one(doc, p)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- quiet items

/// Quiet items (a live reviewer's notes and marks) carry this at the start of their id.
pub const QUIET_PREFIX: &str = "rq";

fn is_quiet_id(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::String(s)) if s.starts_with(QUIET_PREFIX))
}

/// A list that quiet items go into: the page's notes and marks, and the answers under a note.
fn is_quiet_list(path: &[Seg]) -> bool {
    match path {
        [a] => a.is_key("notes") || a.is_key("marks"),
        [a, Seg::Index(_), c] => a.is_key("notes") && c.is_key("replies"),
        _ => false,
    }
}

/// The list a patch rewrites as a whole, or None for a patch that touches one item.
fn whole_list(p: &Patch) -> Option<&[Seg]> {
    let path = &p.path[..];
    if p.op == Op::Replace && matches!(p.value, Some(Value::Number(_))) && path.last().is_some_and(|s| s.is_key("length")) && is_quiet_list(&path[..path.len() - 1]) {
        return Some(&path[..path.len() - 1]);
    }
    if is_quiet_list(path) { Some(path) } else { None }
}

fn walk_mut<'a>(doc: &'a mut Value, path: &[Seg]) -> Option<&'a mut Value> {
    let mut cur = doc;
    for seg in path {
        cur = child(cur, seg)?;
    }
    Some(cur)
}

fn at<'a>(doc: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let mut cur = doc;
    for seg in path {
        cur = match cur {
            Value::Object(o) => o.get(&seg.as_key())?,
            Value::Array(a) => a.get(seg.index()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn ids_of(list: Option<&Value>) -> Vec<String> {
    let Some(Value::Array(a)) = list else { return Vec::new() };
    a.iter().filter_map(|x| x.get("id").and_then(|i| i.as_str()).map(String::from)).collect()
}

/// `applyKeepingQuiet`: `applyPatches`, except a patch that rewrites a whole list of notes, marks or answers leaves the
/// quiet items that were in it, unless `opposite` (the other direction of the same step) shows the step removed them.
pub fn apply_keeping_quiet(doc: &mut Value, patches: &[Patch], opposite: &[Patch]) -> Result<(), Unfit> {
    if !patches.iter().any(|p| whole_list(p).is_some()) {
        return apply_patches(doc, patches);
    }
    let mut from = 0;
    for (i, p) in patches.iter().enumerate() {
        let Some(place) = whole_list(p) else { continue };
        if i > from {
            apply_patches(doc, &patches[from..i])?;
        }
        from = i + 1;
        let held: Vec<String> = opposite.iter().filter(|q| q.path == place && q.op != Op::Remove).flat_map(|q| ids_of(q.value.as_ref())).collect();
        let cut = if p.op == Op::Replace && p.path.last().is_some_and(|s| s.is_key("length")) { p.value.as_ref().and_then(|v| v.as_f64()).unwrap_or(0.0).max(0.0) as usize } else { 0 };
        let quiet: Vec<Value> = match at(doc, place) {
            Some(Value::Array(a)) => a.iter().skip(cut).filter(|x| is_quiet_id(x.get("id")) && !x.get("id").and_then(|v| v.as_str()).is_some_and(|id| held.iter().any(|h| h == id))).cloned().collect(),
            _ => Vec::new(),
        };
        apply_patches(doc, std::slice::from_ref(p))?;
        if quiet.is_empty() {
            continue;
        }
        let now = ids_of(at(doc, place));
        let lost: Vec<Value> = quiet.into_iter().filter(|x| !x.get("id").and_then(|v| v.as_str()).is_some_and(|id| now.iter().any(|n| n == id))).collect();
        if lost.is_empty() {
            continue;
        }
        let (key, parent_path) = place.split_last().unwrap();
        let Some(parent) = walk_mut(doc, parent_path) else { continue };
        let Value::Object(o) = parent else { continue };
        match o.get_mut(&key.as_key()) {
            Some(Value::Array(into)) => into.extend(lost),
            _ => {
                o.insert(key.as_key(), Value::Array(lost));
            }
        }
    }
    if from < patches.len() {
        apply_patches(doc, &patches[from..])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn k(s: &str) -> Seg {
        Seg::Key(s.into())
    }

    #[test]
    fn runs_patches_as_immer_does() {
        let mut d = json!({"a": [1, 2, 3], "b": {"c": 1}});
        apply_patches(&mut d, &[
            Patch { op: Op::Add, path: vec![k("a"), Seg::Index(1)], value: Some(json!(9)) },
            Patch::remove(vec![k("b"), k("c")]),
            Patch::replace(vec![k("b"), k("d")], json!("x")),
            Patch { op: Op::Add, path: vec![k("a"), k("-")], value: Some(json!(4)) },
        ]).unwrap();
        assert_eq!(d, json!({"a": [1, 9, 2, 3, 4], "b": {"d": "x"}}));
        apply_patches(&mut d, &[Patch::replace(vec![k("a"), k("length")], json!(2)), Patch::remove(vec![k("a"), Seg::Index(0)])]).unwrap();
        assert_eq!(d["a"], json!([9]));
        assert_eq!(apply_patches(&mut d, &[Patch::replace(vec![k("nope"), k("x")], json!(1))]), Err(Unfit));
        apply_patches(&mut d, &[Patch::replace(vec![k("zz")], json!(0)), Patch::replace(vec![], json!({"whole": true}))]).unwrap();
        assert_eq!(d, json!({"whole": true}));
    }

    #[test]
    fn a_whole_list_undo_keeps_quiet_notes() {
        // The step added note n1; taking it back cuts the list to 0, but rq1 arrived since and must stay.
        let mut d = json!({"notes": [{"id": "n1"}, {"id": "rq1"}]});
        let undo = [Patch::replace(vec![k("notes"), k("length")], json!(0))];
        let redo = [Patch { op: Op::Add, path: vec![k("notes"), Seg::Index(0)], value: Some(json!({"id": "n1"})) }];
        apply_keeping_quiet(&mut d, &undo, &redo).unwrap();
        assert_eq!(d, json!({"notes": [{"id": "rq1"}]}));
    }
}
