//! Joining two versions of a list of things that have ids (layers, frames, shapes, swatches): which things stay, and in what order.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What names a thing in a list: its `id`, or the number in `key` (tiles).
pub fn key_of(v: &Value) -> Option<String> {
    match v.get("id") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => v.get("key").filter(|k| k.is_number()).map(|k| k.to_string()),
    }
}

/// Every thing in the list is an object with a name of its own.
pub fn keyed(list: &[Value]) -> bool {
    let mut seen = HashSet::with_capacity(list.len());
    list.iter().all(|v| v.is_object() && key_of(v).is_some_and(|k| seen.insert(k)))
}

pub enum Take<'v> {
    /// In both versions: what it was, ours, theirs.
    Both(Option<&'v Value>, &'v Value, &'v Value),
    /// In one version only, and staying.
    One(&'v Value),
}

pub struct Plan<'v> {
    pub takes: Vec<(String, Take<'v>)>,
    /// Kept although one version deleted them, because the other changed them.
    pub revived: Vec<String>,
    /// Both versions put the things in a new order, and not the same one. Ours is used.
    pub order_clash: bool,
}

/// The plan for three keyed lists. A thing one version deleted goes, unless the other version touched it (`touched` is asked
/// with the thing and what it was). The order is ours, unless only the other version moved things. What only one version added
/// goes in after the thing it followed there; where both added in the same place (a stroke each, on top), ours comes first.
pub fn plan<'v>(o: &'v [Value], a: &'v [Value], b: &'v [Value], touched_a: &dyn Fn(&Value, &Value) -> bool, touched_b: &dyn Fn(&Value, &Value) -> bool) -> Plan<'v> {
    let index = |l: &'v [Value]| -> Vec<(String, &'v Value)> { l.iter().filter_map(|v| key_of(v).map(|k| (k, v))).collect() };
    let (ol, al, bl) = (index(o), index(a), index(b));
    let map = |l: &[(String, &'v Value)]| -> HashMap<String, &'v Value> { l.iter().map(|(k, v)| (k.clone(), *v)).collect() };
    let (om, am, bm) = (map(&ol), map(&al), map(&bl));
    let mut revived = Vec::new();
    let mut staying = |l: Vec<(String, &'v Value)>, other: &HashMap<String, &'v Value>, touched: &dyn Fn(&Value, &Value) -> bool| -> Vec<(String, &'v Value)> {
        l.into_iter()
            .filter(|(k, v)| {
                if other.contains_key(k) {
                    return true;
                }
                match om.get(k) {
                    None => true,
                    Some(was) => {
                        let keep = touched(v, was);
                        if keep {
                            revived.push(k.clone());
                        }
                        keep
                    }
                }
            })
            .collect()
    };
    let ka = staying(al, &bm, touched_a);
    let kb = staying(bl, &am, touched_b);
    // Who moved things: the order of what all three have.
    let shared = |l: &[(String, &'v Value)]| -> Vec<String> { l.iter().filter(|(k, _)| om.contains_key(k) && am.contains_key(k) && bm.contains_key(k)).map(|(k, _)| k.clone()).collect() };
    let (so, sa, sb) = (shared(&ol), shared(&ka), shared(&kb));
    let theirs_lead = sa == so && sb != so;
    let order_clash = sa != so && sb != so && sa != sb;
    let (lead, follow) = if theirs_lead { (kb, ka) } else { (ka, kb) };
    let in_lead: HashSet<String> = lead.iter().map(|(k, _)| k.clone()).collect();
    let in_follow: HashSet<String> = follow.iter().map(|(k, _)| k.clone()).collect();
    let mut takes: Vec<(String, Take<'v>)> = lead
        .into_iter()
        .map(|(k, v)| match (am.get(&k), bm.get(&k)) {
            (Some(x), Some(y)) => {
                let was = om.get(&k).copied();
                (k, Take::Both(was, *x, *y))
            }
            _ => (k, Take::One(v)),
        })
        .collect();
    let mut prev: Option<String> = None;
    for (k, v) in follow {
        if !in_lead.contains(&k) {
            let mut at = prev.as_ref().and_then(|p| takes.iter().position(|(x, _)| x == p)).map_or(0, |i| i + 1);
            // Where both added something in the same place, the leader's goes first.
            while takes.get(at).is_some_and(|(x, _)| !in_follow.contains(x)) {
                at += 1;
            }
            takes.insert(at, (k.clone(), Take::One(v)));
        }
        prev = Some(k);
    }
    Plan { takes, revived, order_clash }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ids(p: &Plan) -> Vec<String> {
        p.takes.iter().map(|(k, _)| k.clone()).collect()
    }

    fn things(s: &str) -> Vec<Value> {
        s.split_whitespace().map(|w| if let Some((id, n)) = w.split_once(':') { json!({"id": id, "n": n}) } else { json!({"id": w}) }).collect()
    }

    fn changed(x: &Value, was: &Value) -> bool {
        x != was
    }

    #[test]
    fn what_each_side_added_goes_after_the_thing_it_followed() {
        let (o, a, b) = (things("a b c"), things("a x b c"), things("y a b z c"));
        let p = plan(&o, &a, &b, &changed, &changed);
        assert_eq!(ids(&p), ["y", "a", "x", "b", "z", "c"]);
        assert!(p.revived.is_empty() && !p.order_clash);
        // A stroke each on top: ours, then theirs.
        let (o, a, b) = (things("a"), things("a x"), things("a y1 y2"));
        assert_eq!(ids(&plan(&o, &a, &b, &changed, &changed)), ["a", "x", "y1", "y2"]);
    }

    #[test]
    fn a_deleted_thing_goes_unless_the_other_side_changed_it() {
        let (o, a, b) = (things("a b c"), things("a c"), things("a b c:2"));
        assert_eq!(ids(&plan(&o, &a, &b, &changed, &changed)), ["a", "c"]);
        let (o, a, b) = (things("a b c"), things("a c"), things("a b:2 c"));
        let p = plan(&o, &a, &b, &changed, &changed);
        assert_eq!(ids(&p), ["a", "b", "c"]);
        assert_eq!(p.revived, ["b"]);
    }

    #[test]
    fn the_order_is_ours_unless_only_the_other_side_moved_things() {
        let (o, a, b) = (things("a b c"), things("a b:2 c"), things("c a b"));
        let p = plan(&o, &a, &b, &changed, &changed);
        assert_eq!(ids(&p), ["c", "a", "b"]);
        assert!(!p.order_clash);
        let (o, a, b) = (things("a b c"), things("b a c"), things("c a b"));
        let p = plan(&o, &a, &b, &changed, &changed);
        assert_eq!(ids(&p), ["b", "a", "c"]);
        assert!(p.order_clash);
    }

    #[test]
    fn tiles_go_by_their_key() {
        assert!(keyed(&[json!({"key": 1}), json!({"key": 2})]));
        assert!(!keyed(&[json!({"key": 1}), json!({"key": 1})]));
        assert!(!keyed(&[json!(3)]));
        assert!(keyed(&[]));
    }
}
