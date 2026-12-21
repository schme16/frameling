//! Small readers that stand alone: tweens, bones, slices, clip flow, palette, guides, notes, marks, saved selections,
//! saved exports and the tileset. Each is a port of the function of the same name in the TypeScript loader.

use super::js::*;
use super::shapes::{is_easing, is_hex68};
use serde_json::Value;
use std::collections::HashSet;

// ---------------------------------------------------------------- cel bits

/// `cleanCelName`: tidy spaces, cut to 60.
pub fn clean_cel_name(v: Option<&Value>) -> Option<String> {
    let s = string(v)?;
    let t = slice(trim(&collapse_ws(s)), 60);
    let t = trim(&t).to_string();
    if t.is_empty() { None } else { Some(t) }
}

/// `cleanOffset`: a key's offset, kept only when it moves the drawing.
pub fn clean_offset(v: Option<&Value>) -> Option<Value> {
    let o = match v {
        Some(Value::Object(o)) => Some(o),
        Some(Value::Array(_)) => None,
        _ => return None,
    };
    let fix = |k: &str| -> f64 {
        match o.and_then(|o| fin(o.get(k))) {
            Some(f) => round(clamp(f, -16384.0, 16384.0) * 1000.0) / 1000.0,
            None => 0.0,
        }
    };
    let (x, y) = (fix("x"), fix("y"));
    if x != 0.0 || y != 0.0 { Some(Value::Object(make(vec![("x", n(x)), ("y", n(y))]))) } else { None }
}

pub fn read_tween(t: Option<&Value>) -> Option<Value> {
    let t = obj(t)?;
    let shape = string(t.get("kind")) == Some("shape");
    let mut tween = Obj::new();
    if shape {
        tween.insert("kind".into(), "shape".into());
    }
    tween.insert("ease".into(), if is_easing(t.get("ease")) { t["ease"].clone() } else { "linear".into() });
    if let Some(s) = arr(t.get("slice")) {
        if s.len() == 2 && s.iter().all(|x| fin(Some(x)).is_some()) {
            let (a, b) = (fin(s.first()).unwrap(), fin(s.get(1)).unwrap());
            if a >= 0.0 && b <= 1.0 && a < b {
                tween.insert("slice".into(), Value::Array(vec![n(a), n(b)]));
            }
        }
    }
    let spin = fin(t.get("spin")).unwrap_or(0.0);
    let facing = fin(t.get("facing")).unwrap_or(0.0) + (spin - round(spin));
    if round(spin) != 0.0 {
        tween.insert("spin".into(), n(round(spin)));
    }
    let mut has_facing = false;
    if facing.abs() > 1e-9 {
        tween.insert("facing".into(), n(round(facing * 1e6) / 1e6));
        has_facing = true;
    }
    let mut has_path = false;
    if let Some(path) = obj(t.get("path")) {
        if let Some(points) = arr(path.get("points")) {
            let pts: Vec<Value> = points
                .iter()
                .filter_map(|p| {
                    let po = obj(Some(p))?;
                    let (x, y) = (fin(po.get("x"))?, fin(po.get("y"))?);
                    let mut o = make(vec![("x", n(x)), ("y", n(y))]);
                    if let (Some(c1), Some(c2)) = (obj(po.get("c1")), obj(po.get("c2"))) {
                        o.insert("c1".into(), Value::Object(make(vec![("x", n(num(c1.get("x"), x))), ("y", n(num(c1.get("y"), y)))])));
                        o.insert("c2".into(), Value::Object(make(vec![("x", n(num(c2.get("x"), x))), ("y", n(num(c2.get("y"), y)))])));
                    }
                    Some(Value::Object(o))
                })
                .collect();
            if pts.len() > 1 {
                tween.insert("path".into(), Value::Object(make(vec![("points", Value::Array(pts)), ("orient", Value::Bool(bool_or(path.get("orient"), false)))])));
                has_path = true;
            }
        }
    }
    if !has_path && has_facing {
        tween.shift_remove("facing");
    }
    if shape {
        if let Some(hints) = arr(t.get("hints")) {
            let pt = |p: Option<&Value>| -> Option<Value> {
                let o = obj(p)?;
                Some(Value::Object(make(vec![("x", n(fin(o.get("x"))?)), ("y", n(fin(o.get("y"))?))])))
            };
            let list: Vec<Value> = hints
                .iter()
                .filter(|h| obj(Some(h)).map(|h| pt(h.get("from")).is_some() && pt(h.get("to")).is_some()).unwrap_or(false))
                .take(26)
                .enumerate()
                .map(|(i, h)| {
                    let h = h.as_object().unwrap();
                    Value::Object(make(vec![("id", Value::String(str_or(h.get("id"), &format!("h{i}")))), ("from", pt(h.get("from")).unwrap()), ("to", pt(h.get("to")).unwrap())]))
                })
                .collect();
            if !list.is_empty() {
                tween.insert("hints".into(), Value::Array(list));
            }
        }
    }
    Some(Value::Object(tween))
}

// ---------------------------------------------------------------- bones

fn read_pose_map(p: Option<&Value>) -> Option<Value> {
    let p = obj(p)?;
    let mut out = Obj::new();
    for (id, b) in p {
        let Some(b) = obj(Some(b)) else { continue };
        let mut bp = make(vec![("r", n(num(b.get("r"), 0.0)))]);
        if let Some(x) = fin(b.get("x")).filter(|x| *x != 0.0) {
            bp.insert("x".into(), n(x));
        }
        if let Some(y) = fin(b.get("y")).filter(|y| *y != 0.0) {
            bp.insert("y".into(), n(y));
        }
        if let Some(s) = fin(b.get("s")).filter(|s| *s != 1.0) {
            bp.insert("s".into(), n(s.max(0.25).min(3.0)));
        }
        out.insert(id.clone(), Value::Object(bp));
    }
    Some(Value::Object(out))
}

pub fn read_pose(p: Option<&Value>) -> Option<Value> {
    read_pose_map(p)
}

pub fn read_rig(r: Option<&Value>) -> Option<Value> {
    let r = obj(r)?;
    let raw_bones = arr(r.get("bones"))?;
    let mut bones = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for b in raw_bones {
        let Some(b) = obj(Some(b)) else { continue };
        let Some(id) = string(b.get("id")) else { continue };
        if seen.contains(id) {
            continue;
        }
        let parent = match string(b.get("parent")) {
            Some(p) if seen.contains(p) => Value::String(p.to_string()),
            _ => Value::Null,
        };
        let mut o = make(vec![
            ("id", id.into()),
            ("name", Value::String(str_or(b.get("name"), "Bone"))),
            ("parent", parent),
            ("x", n(num(b.get("x"), 0.0))),
            ("y", n(num(b.get("y"), 0.0))),
            ("angle", n(num(b.get("angle"), 0.0))),
            ("length", n(1.0f64.max(num(b.get("length"), 10.0)))),
        ]);
        if is_true(b.get("pin")) {
            o.insert("pin".into(), Value::Bool(true));
        }
        bones.push(Value::Object(o));
        seen.insert(id.to_string());
    }
    let mut rig = make(vec![("bones", Value::Array(bones))]);
    if let Some(ps) = arr(r.get("poses")) {
        let mut poses = Vec::new();
        for p in ps {
            let Some(po) = obj(Some(p)) else { continue };
            let pose = read_pose_map(po.get("pose"));
            if let (Some(pose), Some(id)) = (pose, string(po.get("id"))) {
                poses.push(Value::Object(make(vec![("id", id.into()), ("name", Value::String(str_or(po.get("name"), "Pose"))), ("pose", pose)])));
            }
        }
        if !poses.is_empty() {
            rig.insert("poses".into(), Value::Array(poses));
        }
    }
    Some(Value::Object(rig))
}

fn whole(v: Option<&Value>) -> f64 {
    round(num(v, 0.0))
}

fn read_center(c: Option<&Value>) -> Option<Value> {
    let c = obj(c)?;
    if whole(c.get("w")) >= 1.0 && whole(c.get("h")) >= 1.0 {
        Some(Value::Object(make(vec![("x", n(whole(c.get("x")))), ("y", n(whole(c.get("y")))), ("w", n(whole(c.get("w")))), ("h", n(whole(c.get("h"))))])))
    } else {
        None
    }
}

fn read_pivot(p: Option<&Value>) -> Option<Value> {
    let p = obj(p)?;
    if fin(p.get("x")).is_some() && fin(p.get("y")).is_some() {
        Some(Value::Object(make(vec![("x", n(whole(p.get("x")))), ("y", n(whole(p.get("y"))))])))
    } else {
        None
    }
}

fn read_slice_keys(v: Option<&Value>) -> Option<Vec<Obj>> {
    let v = arr(v)?;
    let mut by_frame: Vec<(f64, Obj)> = Vec::new();
    for k in v {
        let Some(k) = obj(Some(k)) else { continue };
        let (w, h) = (whole(k.get("w")), whole(k.get("h")));
        if w < 1.0 || h < 1.0 {
            continue;
        }
        let frame = 0.0f64.max(whole(k.get("frame")));
        let mut key = make(vec![("frame", n(frame)), ("x", n(whole(k.get("x")))), ("y", n(whole(k.get("y")))), ("w", n(w)), ("h", n(h))]);
        if let Some(c) = read_center(k.get("center")) {
            key.insert("center".into(), c);
        }
        if let Some(p) = read_pivot(k.get("pivot")) {
            key.insert("pivot".into(), p);
        }
        match by_frame.iter_mut().find(|(f, _)| *f == frame) {
            Some(slot) => slot.1 = key,
            None => by_frame.push((frame, key)),
        }
    }
    if by_frame.is_empty() {
        return None;
    }
    by_frame.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    Some(by_frame.into_iter().map(|(_, k)| k).collect())
}

pub fn read_slices(v: Option<&Value>) -> Option<Value> {
    let v = arr(v)?;
    let mut slices: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for s in v {
        let Some(s) = obj(Some(s)) else { continue };
        let Some(name) = string(s.get("name")) else { continue };
        let (w, h) = (whole(s.get("w")), whole(s.get("h")));
        if w < 1.0 || h < 1.0 {
            continue;
        }
        let mut id = str_or(s.get("id"), &format!("slice{}", slices.len()));
        while seen.contains(&id) {
            id.push('_');
        }
        seen.insert(id.clone());
        let mut slice = make(vec![("id", Value::String(id)), ("name", name.into()), ("x", n(whole(s.get("x")))), ("y", n(whole(s.get("y")))), ("w", n(w)), ("h", n(h))]);
        if let Some(c) = read_center(s.get("center")) {
            slice.insert("center".into(), c);
        }
        if let Some(p) = read_pivot(s.get("pivot")) {
            slice.insert("pivot".into(), p);
        }
        if let Some(c) = string(s.get("color")) {
            slice.insert("color".into(), c.into());
        }
        if let Some(keys) = read_slice_keys(s.get("keys")) {
            let k = &keys[0];
            for f in ["x", "y", "w", "h"] {
                slice.insert(f.into(), k[f].clone());
            }
            match k.get("center") {
                Some(c) => {
                    slice.insert("center".into(), c.clone());
                }
                None => {
                    slice.shift_remove("center");
                }
            }
            match k.get("pivot") {
                Some(p) => {
                    slice.insert("pivot".into(), p.clone());
                }
                None => {
                    slice.shift_remove("pivot");
                }
            }
            slice.insert("keys".into(), Value::Array(keys.into_iter().map(Value::Object).collect()));
        }
        slices.push(Value::Object(slice));
    }
    if slices.is_empty() { None } else { Some(Value::Array(slices)) }
}

pub fn read_bind(b: Option<&Value>) -> Option<Value> {
    let b = obj(b)?;
    let (rig, bone) = (string(b.get("rig"))?, string(b.get("bone"))?);
    let mut bind = make(vec![("rig", rig.into()), ("bone", bone.into())]);
    if let Some(m) = obj(b.get("mesh")) {
        if let (Some(points), Some(tris), Some(bones), Some(weights)) = (arr(m.get("points")), arr(m.get("triangles")), arr(m.get("bones")), arr(m.get("weights"))) {
            let count = points.len() / 2;
            let ok = points.iter().all(|v| fin(Some(v)).is_some())
                && tris.len() % 3 == 0
                && tris.iter().all(|v| matches!(v, Value::Number(_)) && fin(Some(v)).map(|f| is_int(f) && f >= 0.0 && f < count as f64).unwrap_or(false))
                && weights.len() == count
                && weights.iter().all(|w| matches!(w, Value::Array(a) if a.iter().all(|v| fin(Some(v)).is_some())));
            if ok {
                bind.insert(
                    "mesh".into(),
                    Value::Object(make(vec![
                        ("points", Value::Array(points.clone())),
                        ("triangles", Value::Array(tris.clone())),
                        ("bones", Value::Array(bones.iter().map(|x| Value::String(str_or(Some(x), ""))).collect())),
                        ("weights", Value::Array(weights.clone())),
                    ])),
                );
            }
        }
    }
    Some(Value::Object(bind))
}

// ---------------------------------------------------------------- clip flow

const FLOW_ANY: &str = "*";

fn read_conditions(raw: Option<&Value>) -> Vec<Value> {
    let Some(list) = arr(raw) else { return vec![] };
    let mut out = Vec::new();
    for c in list.iter().take(12) {
        let Some(c) = obj(Some(c)) else { continue };
        let Some(input) = string(c.get("input")).filter(|s| !s.is_empty()) else { continue };
        let Some(op) = string(c.get("op")).filter(|o| matches!(*o, ">" | ">=" | "<" | "<=" | "==" | "!=")) else { continue };
        match c.get("value") {
            Some(Value::Bool(b)) => out.push(Value::Object(make(vec![("input", Value::String(slice(input, 40))), ("op", (if op == "!=" { "!=" } else { "==" }).into()), ("value", Value::Bool(*b))]))),
            Some(v) if fin(Some(v)).is_some() => out.push(Value::Object(make(vec![("input", Value::String(slice(input, 40))), ("op", op.into()), ("value", n(fin(Some(v)).unwrap()))]))),
            _ => {}
        }
    }
    out
}

pub fn read_flow(raw: Option<&Value>, clip_ids: &HashSet<String>) -> Option<Value> {
    let raw = obj(raw)?;
    let ids = clip_ids;
    let mut transitions = Vec::new();
    if let Some(ts) = arr(raw.get("transitions")) {
        let kept = ts.iter().filter(|t| {
            let Some(t) = obj(Some(t)) else { return false };
            let from_ok = string(t.get("from")).map(|f| f == FLOW_ANY || ids.contains(f)).unwrap_or(false);
            from_ok && string(t.get("to")).map(|x| ids.contains(x)).unwrap_or(false)
        });
        for (i, t) in kept.enumerate() {
            let t = t.as_object().unwrap();
            let when = match string(t.get("when")) {
                Some("trigger") => "trigger",
                Some("now") => "now",
                _ => "end",
            };
            let conditions = read_conditions(t.get("conditions"));
            let blend = fin(t.get("blend")).map(|b| b.max(0.0).min(5.0)).unwrap_or(0.0);
            let mut o = make(vec![("id", Value::String(str_or(t.get("id"), &format!("t{i}")))), ("from", t["from"].clone()), ("to", t["to"].clone()), ("when", when.into())]);
            if when == "trigger" {
                o.insert("trigger".into(), Value::String(slice(&str_or(t.get("trigger"), "go"), 60)));
            }
            if !conditions.is_empty() {
                o.insert("conditions".into(), Value::Array(conditions));
            }
            if blend > 0.0 {
                o.insert("blend".into(), n(blend));
            }
            transitions.push(Value::Object(o));
        }
    }
    let mut positions = Obj::new();
    if let Some(po) = obj(raw.get("positions")) {
        for (id, p) in po {
            if id == FLOW_ANY || ids.contains(id) {
                if let Some(p) = obj(Some(p)) {
                    positions.insert(id.clone(), Value::Object(make(vec![("x", n(num(p.get("x"), 0.0))), ("y", n(num(p.get("y"), 0.0)))])));
                }
            }
        }
    }
    let start = string(raw.get("start")).filter(|s| ids.contains(*s)).map(|s| s.to_string());
    let mut inputs: Vec<Obj> = Vec::new();
    if let Some(list) = arr(raw.get("inputs")) {
        for i in list.iter().take(32) {
            let Some(i) = obj(Some(i)) else { continue };
            let Some(name) = string(i.get("name")) else { continue };
            if trim(name).is_empty() {
                continue;
            }
            let short = slice(name, 40);
            if inputs.iter().any(|x| string(x.get("name")) == Some(short.as_str())) {
                continue;
            }
            let kind = if string(i.get("kind")) == Some("number") { "number" } else { "toggle" };
            let start_v: Option<Value> = if kind == "toggle" {
                if is_true(i.get("start")) { Some(Value::Bool(true)) } else { None }
            } else {
                fin(i.get("start")).filter(|s| *s != 0.0).map(n)
            };
            let mut o = make(vec![("name", Value::String(short)), ("kind", kind.into())]);
            if let Some(s) = start_v {
                o.insert("start".into(), s);
            }
            inputs.push(o);
        }
    }
    if transitions.is_empty() && start.is_none() && positions.is_empty() && inputs.is_empty() {
        return None;
    }
    let mut out = Obj::new();
    if let Some(s) = start {
        out.insert("start".into(), s.into());
    }
    out.insert("transitions".into(), Value::Array(transitions));
    if !positions.is_empty() {
        out.insert("positions".into(), Value::Object(positions));
    }
    if !inputs.is_empty() {
        out.insert("inputs".into(), Value::Array(inputs.into_iter().map(Value::Object).collect()));
    }
    if is_false(raw.get("anyFirst")) {
        out.insert("anyFirst".into(), Value::Bool(false));
    }
    Some(Value::Object(out))
}

// ---------------------------------------------------------------- clips

/// `readClip`: the play settings checked, the rest kept as it is.
pub fn read_clip(c: &Obj) -> Obj {
    let mut out = c.clone();
    out.shift_remove("direction");
    out.shift_remove("repeat");
    if let Some(d) = string(c.get("direction")) {
        if matches!(d, "reverse" | "pingpong" | "pingpong-reverse") {
            out.insert("direction".into(), d.into());
        }
    }
    if let Some(r) = fin(c.get("repeat")) {
        let r = round(r);
        if r >= 1.0 && r <= 999.0 && r > 1.0 {
            out.insert("repeat".into(), n(r));
        }
    }
    out
}

// ---------------------------------------------------------------- palette and guides

pub fn read_palette(p: Option<&Value>) -> Option<Value> {
    let p = obj(p)?;
    let raw_colors = arr(p.get("colors"))?;
    let colors: Vec<Value> = raw_colors.iter().filter(|c| string(Some(c)).map(is_hex68).unwrap_or(false)).take(256).cloned().collect();
    let len = colors.len() as f64;
    let mut ramps: Vec<f64> = Vec::new();
    if let Some(rs) = arr(p.get("ramps")) {
        for r in rs {
            if let Some(f) = fin(Some(r)) {
                if is_int(f) && f > 0.0 && f < len && !ramps.contains(&f) {
                    ramps.push(f);
                }
            }
        }
        ramps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    }
    let mut names: Vec<Value> = Vec::new();
    if let Some(ns) = arr(p.get("names")) {
        if raw_colors.len() == colors.len() && ns.len() <= colors.len() && ns.iter().any(|x| string(Some(x)).map(|s| !s.is_empty()).unwrap_or(false)) {
            names = ns.iter().map(|x| Value::String(string(Some(x)).map(|s| slice(s, 200)).unwrap_or_default())).collect();
        }
    }
    let mut ramp_names = Obj::new();
    if let Some(rn) = obj(p.get("rampNames")) {
        for (k, v) in rn {
            if let Some(s) = string(Some(v)).filter(|s| !s.is_empty()) {
                let kn = to_number(&Value::String(k.clone()));
                if is_int(kn) && kn >= 0.0 && kn < len {
                    ramp_names.insert(num_str(kn), Value::String(slice(s, 200)));
                }
            }
        }
    }
    let mut out = make(vec![("name", Value::String(str_or(p.get("name"), "Palette"))), ("colors", Value::Array(colors))]);
    if !ramps.is_empty() {
        out.insert("ramps".into(), Value::Array(ramps.into_iter().map(n).collect()));
    }
    if !names.is_empty() {
        out.insert("names".into(), Value::Array(names));
    }
    if !ramp_names.is_empty() {
        out.insert("rampNames".into(), Value::Object(ramp_names));
    }
    Some(Value::Object(out))
}

pub fn read_guides(raw: Option<&Value>) -> Option<Value> {
    let list = arr(raw)?;
    let out: Vec<Value> = list
        .iter()
        .filter_map(|g| {
            let g = obj(Some(g))?;
            let axis = string(g.get("axis")).filter(|a| *a == "x" || *a == "y")?;
            let at = fin(g.get("at"))?;
            let id = match string(g.get("id")) {
                Some(i) if !i.is_empty() => i.to_string(),
                _ => format!("g{}", rand36(8)),
            };
            Some(Value::Object(make(vec![("id", Value::String(id)), ("axis", axis.into()), ("at", n(at))])))
        })
        .collect();
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

// ---------------------------------------------------------------- notes, marks, saved selections, exports

const MAX_NOTES: usize = 2000;
const MAX_TEXT: usize = 4000;
const MAX_REPLIES: usize = 200;
const MAX_NAME: usize = 80;

fn non_blank(v: Option<&Value>) -> Option<&str> {
    string(v).filter(|s| !trim(s).is_empty())
}

fn read_replies(raw: Option<&Value>) -> Option<Value> {
    let list = arr(raw)?;
    let mut out = Vec::new();
    for r in list {
        let Some(r) = obj(Some(r)) else { continue };
        let Some(text) = non_blank(r.get("text")) else { continue };
        let id = match string(r.get("id")) {
            Some(i) if !i.is_empty() => i.to_string(),
            _ => format!("r{}{}", out.len(), rand36(6)),
        };
        let mut reply = make(vec![("id", Value::String(id)), ("text", Value::String(slice(text, MAX_TEXT)))]);
        if let Some(by) = non_blank(r.get("by")) {
            reply.insert("by".into(), Value::String(slice(by, MAX_NAME)));
        }
        if let Some(at) = fin(r.get("at")).filter(|a| *a > 0.0) {
            reply.insert("at".into(), n(at));
        }
        out.push(Value::Object(reply));
        if out.len() >= MAX_REPLIES {
            break;
        }
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

/// The pin fields shared by notes and marks.
fn read_pin(o: &Obj, out: &mut Obj) {
    if string(o.get("pin")) == Some("frame") && fin(o.get("frame")).map(|f| f >= 0.0).unwrap_or(false) {
        out.insert("pin".into(), "frame".into());
        out.insert("frame".into(), n(round(fin(o.get("frame")).unwrap())));
    } else if string(o.get("pin")) == Some("layer") && string(o.get("layer")).map(|l| !l.is_empty()).unwrap_or(false) {
        out.insert("pin".into(), "layer".into());
        out.insert("layer".into(), o["layer"].clone());
    }
}

pub fn read_notes(raw: Option<&Value>) -> Option<Value> {
    let list = arr(raw)?;
    let mut out: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for nt in list {
        let Some(nt) = obj(Some(nt)) else { continue };
        let (Some(x), Some(y)) = (fin(nt.get("x")), fin(nt.get("y"))) else { continue };
        let mut id = match string(nt.get("id")) {
            Some(i) if !i.is_empty() => i.to_string(),
            _ => format!("n{}{}", out.len(), rand36(6)),
        };
        if seen.contains(&id) {
            id.push_str(&rand36(4));
        }
        seen.insert(id.clone());
        let mut note = make(vec![("id", Value::String(id)), ("x", n(x)), ("y", n(y)), ("text", Value::String(string(nt.get("text")).map(|t| slice(t, MAX_TEXT)).unwrap_or_default()))]);
        read_pin(nt, &mut note);
        if let Some(b) = string(nt.get("board")).filter(|b| !b.is_empty()) {
            note.insert("board".into(), b.into());
        }
        if let Some(by) = non_blank(nt.get("by")) {
            note.insert("by".into(), Value::String(slice(by, MAX_NAME)));
        }
        if let Some(at) = fin(nt.get("at")).filter(|a| *a > 0.0) {
            note.insert("at".into(), n(at));
        }
        if is_true(nt.get("done")) {
            note.insert("done".into(), Value::Bool(true));
        }
        if let Some(r) = read_replies(nt.get("replies")) {
            note.insert("replies".into(), r);
        }
        out.push(Value::Object(note));
        if out.len() >= MAX_NOTES {
            break;
        }
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

fn is_mark_hex(s: &str) -> bool {
    // /^#(?:[0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i
    s.strip_prefix('#').map(|h| matches!(h.len(), 3 | 6 | 8) && h.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or(false)
}

pub fn read_marks(raw: Option<&Value>) -> Option<Value> {
    let list = arr(raw)?;
    let mut out: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for m in list {
        let Some(m) = obj(Some(m)) else { continue };
        let Some(kind) = string(m.get("kind")) else { continue };
        let (min, max) = match kind {
            "arrow" | "circle" => (4, 4),
            "text" => (2, 2),
            "scribble" => (4, 4000),
            _ => continue,
        };
        let Some(pts) = arr(m.get("pts")) else { continue };
        let pts: &[Value] = if pts.len() % 2 == 1 { &pts[..pts.len() - 1] } else { &pts[..] };
        if pts.len() < min || pts.len() > max || !pts.iter().all(|p| fin(Some(p)).is_some()) {
            continue;
        }
        if kind == "text" && non_blank(m.get("text")).is_none() {
            continue;
        }
        let mut id = match string(m.get("id")) {
            Some(i) if !i.is_empty() => i.to_string(),
            _ => format!("m{}{}", out.len(), rand36(6)),
        };
        if seen.contains(&id) {
            id.push_str(&rand36(4));
        }
        seen.insert(id.clone());
        let mut mark = make(vec![("id", Value::String(id)), ("kind", kind.into()), ("pts", Value::Array(pts.iter().map(|p| n(fin(Some(p)).unwrap())).collect()))]);
        if let Some(c) = string(m.get("color")).filter(|c| is_mark_hex(c) && c.to_lowercase() != "#ff3b5c") {
            mark.insert("color".into(), c.into());
        }
        if let Some(w) = fin(m.get("w")).filter(|w| *w >= 1.0 && *w != 3.0) {
            mark.insert("w".into(), n(w.min(16.0)));
        }
        if kind == "text" {
            mark.insert("text".into(), Value::String(slice(string(m.get("text")).unwrap(), 500)));
        }
        read_pin(m, &mut mark);
        if let Some(b) = string(m.get("board")).filter(|b| !b.is_empty()) {
            mark.insert("board".into(), b.into());
        }
        if let Some(by) = non_blank(m.get("by")) {
            mark.insert("by".into(), Value::String(slice(by, 80)));
        }
        if let Some(at) = fin(m.get("at")).filter(|a| *a > 0.0) {
            mark.insert("at".into(), n(at));
        }
        out.push(Value::Object(mark));
        if out.len() >= 2000 {
            break;
        }
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

/// Browser `atob` (forgiving base64), to bytes. None when it would throw.
fn atob(text: &str) -> Option<Vec<u8>> {
    let mut t: Vec<u8> = text.bytes().filter(|b| !matches!(b, b'\t' | b'\n' | 0x0c | b'\r' | b' ')).collect();
    if t.len() % 4 == 0 {
        if t.ends_with(b"==") {
            t.truncate(t.len() - 2);
        } else if t.ends_with(b"=") {
            t.truncate(t.len() - 1);
        }
    }
    if t.len() % 4 == 1 || t.iter().any(|b| !(b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/')) {
        return None;
    }
    let val = |b: u8| -> u32 {
        match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a') as u32 + 26,
            b'0'..=b'9' => (b - b'0') as u32 + 52,
            b'+' => 62,
            _ => 63,
        }
    };
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    for chunk in t.chunks(4) {
        let mut acc = 0u32;
        for (i, b) in chunk.iter().enumerate() {
            acc |= val(*b) << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

/// `decodeCover(text, size)` as a yes or no (the cover itself is not needed here).
fn cover_decodes(text: &str, size: f64) -> bool {
    let Some(bytes) = atob(text) else { return false };
    let mut at = 0.0f64;
    let mut i = 0;
    while i < bytes.len() {
        i += 1;
        let mut count = 0.0f64;
        let mut shift = 0u32;
        loop {
            if i >= bytes.len() || shift > 28 {
                return false;
            }
            let b = bytes[i];
            i += 1;
            count += ((b & 0x7f) as f64) * 2f64.powi(shift as i32);
            shift += 7;
            if b & 0x80 == 0 {
                break;
            }
        }
        if count < 1.0 || at + count > size {
            return false;
        }
        at += count;
    }
    at == size
}

pub fn read_saved_selections(raw: Option<&Value>) -> Option<Value> {
    let list = arr(raw)?;
    let mut out: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for r in list {
        let Some(r) = obj(Some(r)) else { continue };
        let Some(id) = string(r.get("id")).filter(|i| !i.is_empty()) else { continue };
        if seen.contains(id) {
            continue;
        }
        let name = match string(r.get("name")) {
            Some(nm) => {
                let c = slice(trim(&collapse_ws(nm)), 60);
                if c.is_empty() { "Selection".to_string() } else { c }
            }
            None => "Selection".to_string(),
        };
        match string(r.get("kind")) {
            Some("pixels") => {
                let w = r.get("width").map(to_number).unwrap_or(f64::NAN);
                let h = r.get("height").map(to_number).unwrap_or(f64::NAN);
                let Some(cover) = string(r.get("cover")) else { continue };
                if !is_int(w) || !is_int(h) || w < 1.0 || h < 1.0 || w * h > 64_000_000.0 || !cover_decodes(cover, w * h) {
                    continue;
                }
                out.push(Value::Object(make(vec![("id", id.into()), ("name", Value::String(name)), ("kind", "pixels".into()), ("width", n(w)), ("height", n(h)), ("cover", cover.into())])));
            }
            Some("shapes") => {
                let Some(ids) = arr(r.get("ids")) else { continue };
                let ids: Vec<Value> = ids.iter().filter(|x| x.is_string()).cloned().collect();
                let layer = match string(r.get("layerId")) {
                    Some(l) => Value::String(l.to_string()),
                    None => Value::Null,
                };
                out.push(Value::Object(make(vec![("id", id.into()), ("name", Value::String(name)), ("kind", "shapes".into()), ("layerId", layer), ("ids", Value::Array(ids))])));
            }
            _ => continue,
        }
        seen.insert(id.to_string());
        if out.len() >= 60 {
            break;
        }
    }
    if out.is_empty() { None } else { Some(Value::Array(out)) }
}

/// `plain` of export/saved.ts: strings, booleans, null, finite numbers and nested plain objects (to depth 3).
fn plain_settings(raw: &Obj, depth: usize) -> Obj {
    let mut out = Obj::new();
    for (k, v) in raw {
        match v {
            Value::String(_) | Value::Bool(_) | Value::Null => {
                out.insert(k.clone(), v.clone());
            }
            Value::Number(_) if fin(Some(v)).is_some() => {
                out.insert(k.clone(), v.clone());
            }
            Value::Object(o) if depth < 3 => {
                out.insert(k.clone(), Value::Object(plain_settings(o, depth + 1)));
            }
            _ => {}
        }
    }
    out
}

fn read_saved_settings(raw: Option<&Value>) -> Option<Obj> {
    let r = obj(raw)?;
    if string(r.get("format")).map(|f| f.is_empty()).unwrap_or(true) {
        return None;
    }
    Some(plain_settings(r, 0))
}

pub fn read_exports(raw: Option<&Value>) -> Option<Value> {
    let raw = obj(raw)?;
    let last = obj(raw.get("last")).and_then(|l| read_saved_settings(l.get("settings")));
    let mut ways: Vec<Value> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if let Some(ws) = arr(raw.get("ways")) {
        for w in ws {
            let Some(w) = obj(Some(w)) else { continue };
            let Some(id) = string(w.get("id")).filter(|i| !i.is_empty()) else { continue };
            if seen.contains(id) {
                continue;
            }
            let name = string(w.get("name")).map(|nm| slice(trim(&collapse_ws(nm)), 40)).unwrap_or_default();
            let settings = read_saved_settings(w.get("settings"));
            let (true, Some(settings)) = (!name.is_empty(), settings) else { continue };
            seen.insert(id.to_string());
            ways.push(Value::Object(make(vec![("id", id.into()), ("name", Value::String(name)), ("settings", Value::Object(settings))])));
            if ways.len() >= 12 {
                break;
            }
        }
    }
    let mut out = Obj::new();
    if let Some(last) = last {
        let way = obj(raw.get("last")).and_then(|l| string(l.get("way"))).filter(|w| seen.contains(*w));
        let mut l = make(vec![("settings", Value::Object(last))]);
        if let Some(w) = way {
            l.insert("way".into(), w.into());
        }
        out.insert("last".into(), Value::Object(l));
    }
    if !ways.is_empty() {
        out.insert("ways".into(), Value::Array(ways));
    }
    if out.is_empty() { None } else { Some(Value::Object(out)) }
}

// ---------------------------------------------------------------- tileset

fn coord(v: Option<&Value>, max: f64) -> Option<f64> {
    fin(v).map(|f| 0.0f64.max(max.min(f)))
}

fn read_tile_shape(s: &Value, tw: f64, th: f64) -> Option<Value> {
    let s = obj(Some(s))?;
    match string(s.get("kind")) {
        Some("box") => {
            let (x, y, w, h) = (coord(s.get("x"), tw)?, coord(s.get("y"), th)?, coord(s.get("w"), tw)?, coord(s.get("h"), th)?);
            Some(Value::Object(make(vec![("kind", "box".into()), ("x", n(x)), ("y", n(y)), ("w", n(w.min(tw - x))), ("h", n(h.min(th - y)))])))
        }
        Some("polygon") => {
            let pts = arr(s.get("points"))?;
            let mut points = Vec::new();
            for p in pts.iter().take(256) {
                let (x, y) = match obj(Some(p)) {
                    Some(po) => (coord(po.get("x"), tw), coord(po.get("y"), th)),
                    None => (None, None),
                };
                points.push((x, y));
            }
            if points.iter().any(|(x, y)| x.is_none() || y.is_none()) {
                return None;
            }
            Some(Value::Object(make(vec![("kind", "polygon".into()), ("points", Value::Array(points.into_iter().map(|(x, y)| Value::Object(make(vec![("x", n(x.unwrap())), ("y", n(y.unwrap()))]))).collect()))])))
        }
        _ => None,
    }
}

fn valid_tile_shape(s: &Value) -> bool {
    let o = s.as_object().unwrap();
    if string(o.get("kind")) == Some("box") {
        return num(o.get("w"), 0.0) > 0.0 && num(o.get("h"), 0.0) > 0.0;
    }
    let pts: Vec<(f64, f64)> = arr(o.get("points")).unwrap().iter().map(|p| (num(p.get("x"), 0.0), num(p.get("y"), 0.0))).collect();
    if pts.len() < 3 {
        return false;
    }
    let mut a = 0.0;
    for i in 0..pts.len() {
        let q = pts[(i + 1) % pts.len()];
        a += pts[i].0 * q.1 - q.0 * pts[i].1;
    }
    a.abs() > 0.0
}

fn read_collision(raw: Option<&Value>, tw: f64, th: f64) -> Option<Value> {
    let raw = obj(raw)?;
    let shapes_raw = arr(raw.get("shapes"))?;
    let shapes: Vec<Value> = shapes_raw.iter().take(64).filter_map(|s| read_tile_shape(s, tw, th)).filter(valid_tile_shape).collect();
    if shapes.is_empty() {
        return None;
    }
    let mut out = make(vec![("shapes", Value::Array(shapes))]);
    if is_true(raw.get("oneWay")) {
        out.insert("oneWay".into(), Value::Bool(true));
    }
    Some(Value::Object(out))
}

fn read_data_layers(raw: Option<&Value>) -> Option<Vec<(String, String)>> {
    let list = arr(raw)?;
    let mut out: Vec<(String, String)> = Vec::new();
    for l in list {
        let Some(l) = obj(Some(l)) else { continue };
        let Some(name) = string(l.get("name")).filter(|s| !trim(s).is_empty()) else { continue };
        let Some(ty) = string(l.get("type")).filter(|t| matches!(*t, "bool" | "int" | "float" | "string")) else { continue };
        // out.some(o => o.name === l.name) compares the raw name with the cut one
        if out.iter().any(|(o, _)| o == name) {
            continue;
        }
        out.push((slice(name, 200), ty.to_string()));
    }
    if out.is_empty() { None } else { Some(out) }
}

fn read_terrains(raw: Option<&Value>) -> Option<Vec<(i64, Value)>> {
    let list = arr(raw)?;
    let mut out: Vec<(i64, Value)> = Vec::new();
    for t in list {
        let Some(to) = obj(Some(t)) else { continue };
        let id = round(to.get("id").map(to_number).unwrap_or(f64::NAN));
        if !(id >= 1.0) || out.iter().any(|(o, _)| *o == id as i64) {
            continue;
        }
        let name = match string(to.get("name")).filter(|s| !s.is_empty()) {
            Some(s) => slice(s, 200),
            None => format!("Terrain {}", out.len() + 1),
        };
        let color = match string(to.get("color")) {
            Some(c) if c.len() == 7 && is_hex68(c) => c.to_string(),
            _ => "#5fbf5f".to_string(),
        };
        out.push((id as i64, Value::Object(make(vec![("id", n(id)), ("name", Value::String(name)), ("color", Value::String(color))]))));
    }
    if out.is_empty() { None } else { Some(out) }
}

/// `coerceData`
fn coerce_data(ty: &str, v: &Value) -> Option<Value> {
    match ty {
        "bool" => match v {
            Value::Bool(b) => Some(Value::Bool(*b)),
            Value::String(s) if s == "true" => Some(Value::Bool(true)),
            Value::String(s) if s == "false" => Some(Value::Bool(false)),
            Value::Number(x) if x.as_f64() == Some(1.0) => Some(Value::Bool(true)),
            Value::Number(x) if x.as_f64() == Some(0.0) => Some(Value::Bool(false)),
            _ => None,
        },
        "string" => match v {
            Value::String(_) => Some(v.clone()),
            Value::Null => None,
            _ => Some(Value::String(to_js_string(v))),
        },
        _ => {
            let f = match v {
                Value::Number(x) => x.as_f64().unwrap_or(f64::NAN),
                Value::String(s) if !trim(s).is_empty() => to_number(v),
                _ => f64::NAN,
            };
            if !f.is_finite() {
                return None;
            }
            Some(n(if ty == "int" { round(f) } else { f }))
        }
    }
}

const PEERING_BITS: [&str; 8] = ["right", "bottom-right", "bottom", "bottom-left", "left", "top-left", "top", "top-right"];

fn read_tile_terrain(raw: Option<&Value>, terrains: &Option<Vec<(i64, Value)>>) -> Option<Value> {
    let raw = obj(raw)?;
    let terrains = terrains.as_ref()?;
    let ids: HashSet<i64> = terrains.iter().map(|(i, _)| *i).collect();
    let has = |v: f64| v.is_finite() && ids.contains(&(v as i64));
    let id = round(raw.get("id").map(to_number).unwrap_or(f64::NAN));
    if !has(id) {
        return None;
    }
    let mut bits = Obj::new();
    if let Some(b) = obj(raw.get("bits")) {
        for k in PEERING_BITS {
            if let Some(bv) = b.get(k) {
                let r = round(to_number(bv));
                if has(r) {
                    bits.insert(k.into(), n(r));
                }
            }
        }
    }
    let mut out = make(vec![("id", n(id))]);
    if !bits.is_empty() {
        out.insert("bits".into(), Value::Object(bits));
    }
    Some(Value::Object(out))
}

/// The tileset, checked: tiles keep only frames whose pixels exist at the tile size, and keys stay unique.
pub fn read_tileset(raw: Option<&Value>, drawings: &Obj, warnings: &mut Vec<String>) -> Option<Value> {
    let raw = match raw {
        None | Some(Value::Null) => return None,
        Some(Value::Object(o)) => o,
        Some(_) => {
            warnings.push("The tiles could not be read and were left out.".into());
            return None;
        }
    };
    let tw = round(num(raw.get("tileWidth"), 0.0));
    let th = round(num(raw.get("tileHeight"), 0.0));
    if tw < 1.0 || th < 1.0 || tw > 1024.0 || th > 1024.0 {
        warnings.push("The tiles could not be read and were left out.".into());
        return None;
    }
    let mut tiles: Vec<Value> = Vec::new();
    let mut keys: HashSet<i64> = HashSet::new();
    let data_layers = read_data_layers(raw.get("dataLayers"));
    let terrains = read_terrains(raw.get("terrains"));
    if let Some(list) = arr(raw.get("tiles")) {
        for t in list {
            let to = obj(Some(t));
            let key = round(num(to.and_then(|t| t.get("key")), 0.0));
            let Some(to) = to.filter(|_| !(key < 1.0 || key > 268435455.0 || keys.contains(&(key as i64)))) else {
                warnings.push("A tile could not be read and was left out.".into());
                continue;
            };
            let frames: Vec<&Value> = arr(to.get("frames"))
                .map(|fs| {
                    fs.iter()
                        .filter(|f| {
                            let d = obj(Some(f)).and_then(|f| string(f.get("drawingId"))).and_then(|id| drawings.get(id)).and_then(|d| d.as_object());
                            d.map(|d| string(d.get("kind")) == Some("pixel") && num(d.get("width"), -1.0) == tw && num(d.get("height"), -1.0) == th).unwrap_or(false)
                        })
                        .collect()
                })
                .unwrap_or_default();
            if frames.is_empty() {
                warnings.push("A tile had no picture and was left out.".into());
                continue;
            }
            keys.insert(key as i64);
            let name = str_or(to.get("name"), &format!("Tile {}", tiles.len() + 1));
            let frames_out: Vec<Value> = frames
                .iter()
                .map(|f| {
                    let f = f.as_object().unwrap();
                    Value::Object(make(vec![("drawingId", f["drawingId"].clone()), ("duration", n(1.0f64.max(round(num(f.get("duration"), 1.0)))))]))
                })
                .collect();
            let mut tile = make(vec![("key", n(key)), ("name", Value::String(name)), ("frames", Value::Array(frames_out))]);
            // extras
            if let Some(c) = read_collision(to.get("collision"), tw, th) {
                tile.insert("collision".into(), c);
            }
            if let (Some(data), Some(layers)) = (obj(to.get("data")), &data_layers) {
                let mut out = Obj::new();
                for (name, ty) in layers {
                    if let Some(v) = data.get(name) {
                        if let Some(c) = coerce_data(ty, v) {
                            out.insert(name.clone(), c);
                        }
                    }
                }
                if !out.is_empty() {
                    tile.insert("data".into(), Value::Object(out));
                }
            }
            if let Some(tt) = read_tile_terrain(to.get("terrain"), &terrains) {
                tile.insert("terrain".into(), tt);
            }
            if let Some(sl) = super::build::read_slot_layout(to.get("slots")) {
                tile.insert("slots".into(), sl);
            }
            tiles.push(Value::Object(tile));
        }
    }
    let top = keys.iter().copied().max().unwrap_or(0).max(0) as f64;
    let edge = |v: Option<&Value>, size: f64| -> f64 {
        let nn = round(num(v, 0.0));
        if nn > 0.0 && nn < size { nn } else { 0.0 }
    };
    let (grid_x, grid_y) = (edge(raw.get("gridX"), tw), edge(raw.get("gridY"), th));
    let mut out = make(vec![("tileWidth", n(tw)), ("tileHeight", n(th)), ("tiles", Value::Array(tiles)), ("nextKey", n((top + 1.0).max(round(num(raw.get("nextKey"), 1.0)))))]);
    if grid_x != 0.0 {
        out.insert("gridX".into(), n(grid_x));
    }
    if grid_y != 0.0 {
        out.insert("gridY".into(), n(grid_y));
    }
    if let Some(dl) = &data_layers {
        out.insert("dataLayers".into(), Value::Array(dl.iter().map(|(nm, ty)| Value::Object(make(vec![("name", Value::String(nm.clone())), ("type", ty.clone().into())]))).collect()));
    }
    if let Some(ts) = &terrains {
        let max_id = ts.iter().map(|(i, _)| *i).max().unwrap() as f64;
        let next = (1.0 + max_id).max(round(num(raw.get("nextTerrain"), 1.0)));
        out.insert("terrains".into(), Value::Array(ts.iter().map(|(_, v)| v.clone()).collect()));
        out.insert("nextTerrain".into(), n(next));
        // terrainMode: only a known non-default one is kept
        if let Some(m @ ("corners" | "sides")) = string(raw.get("terrainMode")) {
            out.insert("terrainMode".into(), m.into());
        }
    }
    Some(Value::Object(out))
}

/// Map of drawing ids that tile frames use (kept whole when trimming).
pub fn tile_frame_ids(tileset: &Option<Value>) -> HashSet<String> {
    let mut out = HashSet::new();
    if let Some(Value::Object(t)) = tileset {
        if let Some(Value::Array(tiles)) = t.get("tiles") {
            for tile in tiles {
                if let Some(Value::Array(fs)) = tile.get("frames") {
                    for f in fs {
                        if let Some(id) = string(f.get("drawingId")) {
                            out.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }
    out
}

