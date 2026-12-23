//! The fields of a document stay in the order the file had them.
//!
//! The readers build every object afresh, in an order of their own. Written back in that order, a file saved straight after it
//! was opened would differ from the one on disk although nothing in the drawing changed, and anything that watches files (git
//! above all) would see a change. So once an object is built, its fields are put back in the file's order. A field the file
//! did not have goes after the ones it had. Only the order moves: no value is looked at or changed.

use super::js::Obj;
use serde_json::Value;
use std::collections::HashMap;

/// Puts the fields of `out` (what a reader built) in the order `raw` (what the file held) has them, all the way down.
/// Things in a list are matched by their `id`; things with no id by their place, when the two lists are the same length.
pub fn follow(out: &mut Value, raw: &Value) {
    match (out, raw) {
        (Value::Object(o), Value::Object(r)) => follow_obj(o, r),
        (Value::Array(a), Value::Array(r)) => follow_list(a, r),
        _ => {}
    }
}

fn follow_obj(o: &mut Obj, r: &Obj) {
    for (k, v) in o.iter_mut() {
        if matches!(v, Value::Object(_) | Value::Array(_)) {
            if let Some(rv) = r.get(k) {
                follow(v, rv);
            }
        }
    }
    settle(o, r.keys(), |k| r.contains_key(k));
}

/// [`follow`] for the document itself, whose `drawings` are read apart from the rest: `keys` is the order of its fields in
/// the file, and `raw` everything but the drawings.
pub fn follow_top(doc: &mut Obj, raw: &Obj, keys: &[String]) {
    for (k, v) in doc.iter_mut() {
        if k != "drawings" && matches!(v, Value::Object(_) | Value::Array(_)) {
            if let Some(rv) = raw.get(k) {
                follow(v, rv);
            }
        }
    }
    settle(doc, keys.iter(), |k| keys.iter().any(|x| x == k));
}

fn id_of(v: &Value) -> Option<&str> {
    v.get("id").and_then(Value::as_str)
}

fn follow_list(a: &mut [Value], r: &[Value]) {
    let nested = |v: Option<&Value>| matches!(v, Some(Value::Object(_) | Value::Array(_)));
    // A list of numbers (a line's points) has nothing to order.
    if !nested(a.first()) || !nested(r.first()) {
        return;
    }
    let same_len = a.len() == r.len();
    let mut by_id: Option<HashMap<&str, &Value>> = None;
    for (i, x) in a.iter_mut().enumerate() {
        let partner: Option<&Value> = match id_of(x) {
            Some(xi) => match r.get(i) {
                Some(ri) if id_of(ri) == Some(xi) => Some(ri),
                _ => by_id.get_or_insert_with(|| r.iter().filter_map(|v| id_of(v).map(|s| (s, v))).collect()).get(xi).copied(),
            },
            None => r.get(i).filter(|ri| same_len && id_of(ri).is_none()),
        };
        if let Some(p) = partner {
            follow(x, p);
        }
    }
}

/// The fields of `o` that `keys` names, in that order, then the rest as they were. Nothing moves when they already are.
fn settle<'a>(o: &mut Obj, keys: impl Iterator<Item = &'a String> + Clone, named: impl Fn(&str) -> bool) {
    let mut want = keys.clone().filter(|k| o.contains_key(k.as_str()));
    let mut rest = false;
    let mut settled = true;
    for k in o.keys() {
        if named(k) {
            if rest || want.next() != Some(k) {
                settled = false;
                break;
            }
        } else {
            rest = true;
        }
    }
    if settled {
        return;
    }
    let mut items: Vec<Option<(String, Value)>> = std::mem::take(o).into_iter().map(Some).collect();
    let at: HashMap<String, usize> = items.iter().enumerate().map(|(i, e)| (e.as_ref().unwrap().0.clone(), i)).collect();
    let mut placed = Obj::with_capacity(items.len());
    for k in keys {
        if let Some((k, v)) = at.get(k.as_str()).and_then(|&i| items[i].take()) {
            placed.insert(k, v);
        }
    }
    for (k, v) in items.into_iter().flatten() {
        placed.insert(k, v);
    }
    *o = placed;
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn keys(v: &Value) -> Vec<&str> {
        v.as_object().unwrap().keys().map(String::as_str).collect()
    }

    #[test]
    fn the_file_order_wins_and_new_fields_go_last() {
        let mut out = json!({"id": "a", "kind": "pixel", "x": 3, "width": 4, "height": 5, "added": true, "pixels": "p"});
        follow(&mut out, &json!({"id": "a", "kind": "pixel", "width": 4, "height": 5, "pixels": "p", "x": 3, "dropped": 1}));
        assert_eq!(keys(&out), ["id", "kind", "width", "height", "pixels", "x", "added"]);
    }

    #[test]
    fn list_things_are_matched_by_id_wherever_they_moved() {
        let mut out = json!([{"id": "b", "start": 0, "length": 1}, {"id": "a", "start": 2, "length": 1}]);
        follow(&mut out, &json!([{"length": 1, "id": "a", "start": 2}, {"start": 0, "length": 1, "id": "b"}, {"id": "gone"}]));
        assert_eq!(keys(&out[0]), ["start", "length", "id"]);
        assert_eq!(keys(&out[1]), ["length", "id", "start"]);
    }

    #[test]
    fn things_without_ids_are_matched_by_place_only_when_the_lists_agree() {
        let mut out = json!([{"closed": true, "points": [1, 2]}]);
        follow(&mut out, &json!([{"points": [1, 2], "closed": true}]));
        assert_eq!(keys(&out[0]), ["points", "closed"]);
        let mut out = json!([{"closed": true, "points": [1, 2]}]);
        follow(&mut out, &json!([{"points": [9], "closed": false}, {"points": [1, 2], "closed": true}]));
        assert_eq!(keys(&out[0]), ["closed", "points"]);
        // What a reader emptied on the way (no id left) orders nothing.
        let mut out = json!([{"id": "s", "type": "stroke", "ext": {}}]);
        follow(&mut out, &json!([{"ext": {}}]));
        assert_eq!(keys(&out[0]), ["id", "type", "ext"]);
    }

    #[test]
    fn the_document_takes_its_own_list_of_fields() {
        let mut doc = json!({"format": "frameling", "layers": [], "drawings": {"d": {"b": 1, "a": 2}}, "name": "n"});
        let raw = json!({"name": "n", "format": "frameling", "layers": []});
        let order: Vec<String> = ["name", "drawings", "format", "layers"].iter().map(|s| s.to_string()).collect();
        follow_top(doc.as_object_mut().unwrap(), raw.as_object().unwrap(), &order);
        assert_eq!(keys(&doc), ["name", "drawings", "format", "layers"]);
        assert_eq!(keys(&doc["drawings"]["d"]), ["b", "a"]);
    }
}
