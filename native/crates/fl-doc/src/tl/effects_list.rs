//! The effect list edits of `src/effects/edit.ts` (add, remove, move, switch on and off, change a setting, animate, remove a key,
//! reset): the same list on a layer, a folder or a shape, edited as plain values. A "holder" is anything with an `effects` list.
//!
//! The layer and folder versions take the small document `with_stack` makes (just `layers` and `folders`) and a [`Target`];
//! the `_in` versions take the holders themselves, which is what a set of picked shapes is.

use serde_json::{json, Map, Value};

use super::blend::Target;
use super::*;
use crate::doc::uid;
use crate::effects::{clamp_param, default_values, info, values_at, with_key};
use crate::jv::{f_or, list, s};

/// The holder a target names.
fn holder_of<'a>(doc: &'a mut Value, t: Target<'_>) -> Option<&'a mut Value> {
    match t {
        Target::Layer(id) => doc.get_mut("layers").and_then(Value::as_array_mut).and_then(|a| a.iter_mut().find(|l| l.get("id").and_then(Value::as_str) == Some(id))),
        Target::Folder(id) => doc.get_mut("folders").and_then(|f| f.get_mut(id)),
    }
}

fn effects_mut(o: &mut Value) -> Option<&mut Vec<Value>> {
    o.get_mut("effects").and_then(Value::as_array_mut)
}

/// Each holder that has the effect, with where it is in its list.
fn found(holders: &[&mut Value], id: &str) -> Vec<(usize, usize)> {
    holders.iter().enumerate().filter_map(|(h, o)| list(o, "effects").iter().position(|e| s(e, "id") == Some(id)).map(|i| (h, i))).collect()
}

// ---------------------------------------------------------------- the holders themselves

/// `addEffectTo`: adds one effect to every holder, with the same id on each, so the Effects panel can edit them together.
pub fn add_effect_in(holders: &mut [&mut Value], kind: &str) -> Option<String> {
    if holders.is_empty() || info(kind).is_none() {
        return None;
    }
    let id = uid("fx");
    for o in holders.iter_mut() {
        let fx = json!({"id": id, "kind": kind, "values": Value::Object(default_values(kind))});
        match o.get_mut("effects").and_then(Value::as_array_mut) {
            Some(l) => l.push(fx),
            None => set_val(o, "effects", Value::Array(vec![fx])),
        }
    }
    Some(id)
}

/// `softenHolders`: makes every holder's edge soft by `radius` px: its Soften effect set to that (turned on), or a new one. Returns how many it touched.
pub fn soften_holders(holders: &mut [&mut Value], radius: f64) -> usize {
    let mut n = 0;
    for o in holders.iter_mut() {
        let at = list(o, "effects").iter().position(|e| s(e, "kind") == Some("blur"));
        match at {
            Some(i) => {
                let e = &mut effects_mut(o).expect("a list")[i];
                let mut values = e.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
                values.insert("radius".into(), crate::jv::num(radius));
                set_val(e, "values", Value::Object(values));
                del(e, "keys");
                del(e, "on");
            }
            None => {
                let mut values = default_values("blur");
                values.insert("radius".into(), crate::jv::num(radius));
                let fx = json!({"id": uid("fx"), "kind": "blur", "values": Value::Object(values)});
                match effects_mut(o) {
                    Some(l) => l.push(fx),
                    None => set_val(o, "effects", Value::Array(vec![fx])),
                }
            }
        }
        n += 1;
    }
    n
}

/// `removeEffectFrom`.
pub fn remove_effect_from(holders: &mut [&mut Value], id: &str) -> bool {
    let f = found(holders, id);
    for (h, i) in &f {
        let o = &mut *holders[*h];
        if let Some(l) = effects_mut(o) {
            l.remove(*i);
            if l.is_empty() {
                del(o, "effects");
            }
        }
    }
    !f.is_empty()
}

/// `moveEffectIn`: one place earlier (-1) or later (1) in the stack.
pub fn move_effect_in(holders: &mut [&mut Value], id: &str, dir: i32) -> bool {
    let mut did = false;
    for (h, i) in found(holders, id) {
        let Some(l) = effects_mut(&mut *holders[h]) else { continue };
        let j = i as i64 + dir as i64;
        if j < 0 || j >= l.len() as i64 {
            continue;
        }
        let e = l.remove(i);
        l.insert(j as usize, e);
        did = true;
    }
    did
}

/// `setEffectOnIn`: on takes the `on` field away (it is the default), off writes `false`.
pub fn set_effect_on_in(holders: &mut [&mut Value], id: &str, on: bool) -> bool {
    let mut did = false;
    for (h, i) in found(holders, id) {
        let Some(e) = effects_mut(&mut *holders[h]).and_then(|l| l.get_mut(i)) else { continue };
        if (e.get("on") != Some(&Value::Bool(false))) == on {
            continue;
        }
        if on {
            del(e, "on");
        } else {
            set_val(e, "on", Value::Bool(false));
        }
        did = true;
    }
    did
}

/// `setEffectValueIn`: changes one setting. Numbers on an animated effect go into a key at `frame` (made if there isn't one), so moving
/// a slider on another frame animates it. Colours are never animated.
pub fn set_effect_value_in(holders: &mut [&mut Value], id: &str, key: &str, value: &Value, frame: f64) -> bool {
    let mut did = false;
    for (h, i) in found(holders, id) {
        let Some(e) = effects_mut(&mut *holders[h]).and_then(|l| l.get_mut(i)) else { continue };
        let Some(p) = info(s(e, "kind").unwrap_or("")).and_then(|inf| inf.params.iter().find(|x| x.key == key)) else { continue };
        if p.colour {
            let Some(text) = value.as_str() else { continue };
            if e.get("values").and_then(|v| v.get(key)).and_then(Value::as_str) == Some(text) {
                continue;
            }
            put_value(e, key, json!(text));
            did = true;
            continue;
        }
        let v = clamp_param(p, value.as_f64().unwrap_or(f64::NAN));
        if !list(e, "keys").is_empty() {
            let mut one = Map::new();
            one.insert(key.to_string(), crate::jv::num(v));
            let keys = with_key(list(e, "keys"), frame, &one);
            set_val(e, "keys", Value::Array(keys));
            did = true;
            continue;
        }
        if e.get("values").and_then(|x| x.get(key)).and_then(Value::as_f64) == Some(v) {
            continue;
        }
        put_value(e, key, crate::jv::num(v));
        did = true;
    }
    did
}

fn put_value(e: &mut Value, key: &str, v: Value) {
    if !e.get("values").is_some_and(Value::is_object) {
        set_val(e, "values", Value::Object(Map::new()));
    }
    if let Some(Value::Object(m)) = e.get_mut("values") {
        m.insert(key.to_string(), v);
    }
}

/// `resetEffectIn`: puts the effect back to how it starts (keeps it in the stack).
pub fn reset_effect_in(holders: &mut [&mut Value], id: &str) -> bool {
    let all = found(holders, id);
    for (h, i) in &all {
        let Some(e) = effects_mut(&mut *holders[*h]).and_then(|l| l.get_mut(*i)) else { continue };
        let kind = s(e, "kind").unwrap_or("").to_string();
        set_val(e, "values", Value::Object(default_values(&kind)));
        del(e, "keys");
        del(e, "on");
    }
    !all.is_empty()
}

/// `clearEffectsOf`: takes every effect off these holders.
pub fn clear_effects_of(holders: &mut [&mut Value]) -> bool {
    let mut did = false;
    for o in holders.iter_mut() {
        if list(o, "effects").is_empty() {
            continue;
        }
        del(o, "effects");
        did = true;
    }
    did
}

// ---------------------------------------------------------------- a layer or a folder

fn one<R>(doc: &mut Value, t: Target<'_>, f: impl FnOnce(&mut [&mut Value]) -> R) -> Option<R> {
    let o = holder_of(doc, t)?;
    Some(f(&mut [o]))
}

pub fn add_effect(doc: &mut Value, t: Target<'_>, kind: &str) -> Option<String> {
    one(doc, t, |h| add_effect_in(h, kind)).flatten()
}

pub fn remove_effect(doc: &mut Value, t: Target<'_>, id: &str) -> bool {
    one(doc, t, |h| remove_effect_from(h, id)).unwrap_or(false)
}

pub fn move_effect(doc: &mut Value, t: Target<'_>, id: &str, dir: i32) -> bool {
    one(doc, t, |h| move_effect_in(h, id, dir)).unwrap_or(false)
}

pub fn set_effect_on(doc: &mut Value, t: Target<'_>, id: &str, on: bool) -> bool {
    one(doc, t, |h| set_effect_on_in(h, id, on)).unwrap_or(false)
}

pub fn set_effect_value(doc: &mut Value, t: Target<'_>, id: &str, key: &str, value: &Value, frame: f64) -> bool {
    one(doc, t, |h| set_effect_value_in(h, id, key, value, frame)).unwrap_or(false)
}

pub fn reset_effect(doc: &mut Value, t: Target<'_>, id: &str) -> bool {
    one(doc, t, |h| reset_effect_in(h, id)).unwrap_or(false)
}

/// `setEffectAnimated`: turns animating on (the settings as they are become a key at `frame`) or off (the settings as they are at
/// `frame` become the only ones).
pub fn set_effect_animated(doc: &mut Value, t: Target<'_>, id: &str, on: bool, frame: f64) -> bool {
    let Some(o) = holder_of(doc, t) else { return false };
    let Some(e) = effects_mut(o).and_then(|l| l.iter_mut().find(|e| s(e, "id") == Some(id))) else { return false };
    if list(e, "keys").is_empty() != on {
        return false;
    }
    let now = values_at(e, frame);
    if on {
        let kind = s(e, "kind").unwrap_or("").to_string();
        let mut nums = Map::new();
        if let Some(inf) = info(&kind) {
            for p in inf.params.iter().filter(|p| !p.colour) {
                nums.insert(p.key.to_string(), now.get(p.key).cloned().unwrap_or(Value::Null));
            }
        }
        set_val(e, "keys", json!([{"frame": crate::jv::num(frame), "values": Value::Object(nums)}]));
    } else {
        let mut values = e.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
        for (k, v) in now {
            values.insert(k, v);
        }
        set_val(e, "values", Value::Object(values));
        del(e, "keys");
    }
    true
}

/// `removeEffectKey`: removes the key at `frame`, if there is one. The last key going turns animating off.
pub fn remove_effect_key(doc: &mut Value, t: Target<'_>, id: &str, frame: f64) -> bool {
    let Some(o) = holder_of(doc, t) else { return false };
    let Some(e) = effects_mut(o).and_then(|l| l.iter_mut().find(|e| s(e, "id") == Some(id))) else { return false };
    let Some(i) = list(e, "keys").iter().position(|k| f_or(k, "frame", f64::NAN) == frame) else { return false };
    if list(e, "keys").len() == 1 {
        let mut values = e.get("values").and_then(Value::as_object).cloned().unwrap_or_default();
        if let Some(Value::Object(k0)) = list(e, "keys")[0].get("values") {
            for (k, v) in k0 {
                values.insert(k.clone(), v.clone());
            }
        }
        set_val(e, "values", Value::Object(values));
        del(e, "keys");
    } else if let Some(Value::Array(keys)) = e.get_mut("keys") {
        keys.remove(i);
    }
    true
}

/// `resetLook`: back to plain: normal blend and no effects.
pub fn reset_look(doc: &mut Value, t: Target<'_>) -> bool {
    let Some(o) = holder_of(doc, t) else { return false };
    let normal = s(o, "blend").unwrap_or("normal") == "normal";
    if list(o, "effects").is_empty() && normal {
        return false;
    }
    del(o, "effects");
    del(o, "blend");
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack() -> Value {
        json!({"layers": [{"id": "a", "name": "A"}, {"id": "b", "name": "B", "blend": "multiply"}], "folders": {"f": {"id": "f", "name": "F"}}})
    }

    #[test]
    fn add_remove_move_and_switch() {
        let mut d = stack();
        let a = add_effect(&mut d, Target::Layer("a"), "blur").unwrap();
        let b = add_effect(&mut d, Target::Layer("a"), "glow").unwrap();
        assert_eq!(d["layers"][0]["effects"][1]["kind"], "glow");
        assert_eq!(d["layers"][0]["effects"][0]["values"]["radius"], 4);
        assert!(move_effect(&mut d, Target::Layer("a"), &b, -1));
        assert_eq!(d["layers"][0]["effects"][0]["kind"], "glow");
        assert!(!move_effect(&mut d, Target::Layer("a"), &b, -1), "already first");
        assert!(set_effect_on(&mut d, Target::Layer("a"), &a, false));
        assert_eq!(d["layers"][0]["effects"][1]["on"], false);
        assert!(set_effect_on(&mut d, Target::Layer("a"), &a, true));
        assert!(d["layers"][0]["effects"][1].get("on").is_none());
        assert!(remove_effect(&mut d, Target::Layer("a"), &a));
        assert!(remove_effect(&mut d, Target::Layer("a"), &b));
        assert!(d["layers"][0].get("effects").is_none(), "an empty list goes");
        assert!(add_effect(&mut d, Target::Folder("f"), "shadow").is_some());
        assert!(add_effect(&mut d, Target::Layer("nope"), "blur").is_none());
        assert!(add_effect(&mut d, Target::Layer("a"), "nonsense").is_none());
    }

    #[test]
    fn values_clamp_and_animated_ones_make_keys() {
        let mut d = stack();
        let id = add_effect(&mut d, Target::Layer("a"), "blur").unwrap();
        assert!(set_effect_value(&mut d, Target::Layer("a"), &id, "radius", &json!(99), 3.0));
        assert_eq!(d["layers"][0]["effects"][0]["values"]["radius"], 60);
        assert!(!set_effect_value(&mut d, Target::Layer("a"), &id, "radius", &json!(99), 3.0), "no change");
        assert!(set_effect_animated(&mut d, Target::Layer("a"), &id, true, 3.0));
        assert_eq!(d["layers"][0]["effects"][0]["keys"][0]["values"]["radius"], 60);
        assert!(set_effect_value(&mut d, Target::Layer("a"), &id, "radius", &json!(10), 8.0));
        assert_eq!(d["layers"][0]["effects"][0]["keys"][1]["frame"], 8);
        assert!(set_effect_value(&mut d, Target::Layer("a"), &id, "radius", &json!(20), 1.0));
        assert_eq!(d["layers"][0]["effects"][0]["keys"][0]["frame"], 1, "kept in frame order");
        assert!(remove_effect_key(&mut d, Target::Layer("a"), &id, 1.0));
        assert!(remove_effect_key(&mut d, Target::Layer("a"), &id, 3.0));
        // The last key going leaves its settings as the only ones.
        assert!(remove_effect_key(&mut d, Target::Layer("a"), &id, 8.0));
        assert!(d["layers"][0]["effects"][0].get("keys").is_none());
        assert_eq!(d["layers"][0]["effects"][0]["values"]["radius"], 10);
        assert!(!set_effect_animated(&mut d, Target::Layer("a"), &id, false, 0.0), "was not animated");
    }

    #[test]
    fn colours_are_never_animated_and_reset_puts_it_back() {
        let mut d = stack();
        let id = add_effect(&mut d, Target::Layer("a"), "glow").unwrap();
        assert!(set_effect_animated(&mut d, Target::Layer("a"), &id, true, 0.0));
        assert!(d["layers"][0]["effects"][0]["keys"][0]["values"].get("color").is_none());
        assert!(set_effect_value(&mut d, Target::Layer("a"), &id, "color", &json!("#ff0000"), 4.0));
        assert_eq!(d["layers"][0]["effects"][0]["values"]["color"], "#ff0000");
        assert_eq!(d["layers"][0]["effects"][0]["keys"].as_array().unwrap().len(), 1);
        assert!(reset_effect(&mut d, Target::Layer("a"), &id));
        assert_eq!(d["layers"][0]["effects"][0]["values"]["color"], "#ffd76a");
        assert!(d["layers"][0]["effects"][0].get("keys").is_none());
        assert!(reset_look(&mut d, Target::Layer("a")));
        assert!(!reset_look(&mut d, Target::Layer("a")));
        assert!(reset_look(&mut d, Target::Layer("b")), "a blend alone counts");
        assert!(d["layers"][1].get("blend").is_none());
    }

    #[test]
    fn holders_share_an_id_and_soften_reuses_the_blur() {
        let mut a = json!({"id": "x"});
        let mut b = json!({"id": "y", "effects": [{"id": "e", "kind": "blur", "on": false, "values": {"radius": 1}, "keys": [{"frame": 0, "values": {"radius": 2}}]}]});
        let id = add_effect_in(&mut [&mut a, &mut b], "outline").unwrap();
        assert_eq!(a["effects"][0]["id"], b["effects"][1]["id"]);
        assert!(set_effect_value_in(&mut [&mut a, &mut b], &id, "width", &json!(7), 0.0));
        assert_eq!(b["effects"][1]["values"]["width"], 7);
        assert_eq!(soften_holders(&mut [&mut a, &mut b], 5.0), 2);
        assert_eq!(a["effects"][1]["values"]["radius"], 5);
        assert_eq!(b["effects"][0]["values"]["radius"], 5);
        assert!(b["effects"][0].get("keys").is_none() && b["effects"][0].get("on").is_none());
        assert!(clear_effects_of(&mut [&mut a, &mut b]));
        assert!(a.get("effects").is_none());
    }
}
