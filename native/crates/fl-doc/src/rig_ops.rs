//! Everything a person can do to bones, as store actions (today's `src/rig/ops.ts` and the painting in `weightsTool.ts`): one undo step
//! each, drags joined by a coalesce key, the same labels. The bone tools, the Rig panel and the commands all call these. Bones live on a
//! bones layer in the open layer list (the stage's, or the open symbol's), and layers attach to its bones.
//!
//! Held to `native/goldens/rig-ops` (`test/native/rig-ops.gen.test.ts`): scripts of these calls run through today's real store, and what
//! the document, Undo and Redo hold after each step.
//!
//! Things that ask the person first (the glide-or-jump question, what removing a bone with bones hanging from it does) are answered by
//! the caller: `glide` and `with_branch` come in as arguments.

use serde_json::{Map, Value};

use fl_geom::js::{hypot, max, min};
use fl_geom::jsmath::{atan2, cos, sin};

use crate::doc::{cel_at, find_layer, uid};
use crate::draft::Draft;
use crate::jv::{f, f_or, has, list, num, obj, s, s_or_empty};
use crate::path;
use crate::rig::{bind_rig, is_rig_layer, mesh_at, rig_pose_at, rig_state};
use crate::rig_tools::{bone_between, bone_for_box, descendants, grid_mesh, mirror_pose, nearest_bone, reskin, skin_mesh, swap_sides, wrap_angle, Box4, Mesh, Pt};
use crate::rig_weights::{normalise_weights, paint_weights, smooth_weights, BrushMode, Dab};
use crate::shape_geom::shapes_bounds;
use crate::shape_kinds::ShapeKinds;
use crate::store::{Store, UpdateOpts};
use crate::symbols::{apply_mat, invert};

const NO_BONES: &str = "There are no bones here yet. Draw some with the Bone tool (K).";
const PI: f64 = std::f64::consts::PI;

fn opts(coalesce: Option<&str>) -> UpdateOpts {
    UpdateOpts { coalesce: coalesce.map(str::to_string), ..Default::default() }
}

fn layer_index(doc: &Value, id: &str) -> Option<usize> {
    list(doc, "layers").iter().position(|l| s(l, "id") == Some(id))
}

/// `draftRig`'s test: a vector layer that holds a skeleton.
fn rig_index(doc: &Value, id: &str) -> Option<usize> {
    let i = layer_index(doc, id)?;
    let l = &list(doc, "layers")[i];
    (s(l, "kind") == Some("vector") && has(l, "rig")).then_some(i)
}

// ---------------------------------------------------------------- finding the rig

/// `currentRig`: the bones layer to work with: the active layer if it is one, the one it's attached to, else the topmost.
pub fn current_rig<'a>(doc: &'a Value, active: Option<&str>) -> Option<&'a Value> {
    let active_layer = find_layer(doc, active);
    if is_rig_layer(active_layer) {
        return active_layer;
    }
    if let Some(l) = active_layer {
        if has(l, "bind") {
            let r = list(doc, "layers").iter().find(|x| s(x, "id") == s(&l["bind"], "rig"));
            if is_rig_layer(r) {
                return r;
            }
        }
    }
    list(doc, "layers").iter().rev().find(|l| is_rig_layer(Some(l)))
}

/// `currentPose`: the pose showing on a bones layer at the playhead.
pub fn current_pose(store: &Store, rig: &Value) -> Value {
    rig_pose_at(store.doc(), rig, store.ui().frame)
}

fn rig_id_now(store: &Store) -> Option<String> {
    current_rig(store.doc(), store.ui().active_layer_id.as_deref()).and_then(|r| s(r, "id")).map(str::to_string)
}

/// `ensureRig`: makes a bones layer on top of the others if there isn't one yet. Returns its id.
pub fn ensure_rig(store: &mut Store) -> String {
    if let Some(id) = rig_id_now(store) {
        return id;
    }
    let id = uid("l");
    let made = id.clone();
    store.update(
        "Add bones layer",
        move |d| {
            let drawing_id = uid("v");
            let drawing = obj(vec![("id", Value::String(drawing_id.clone())), ("kind", "vector".into()), ("shapes", Value::Array(Vec::new()))]);
            d.put_key(&path!["drawings"], &drawing_id, Some(drawing));
            let length = max(1.0, f(d.doc(), "length"));
            let layer = obj(vec![
                ("id", Value::String(made.clone())),
                ("name", "Bones".into()),
                ("kind", "vector".into()),
                ("visible", true.into()),
                ("locked", false.into()),
                ("opacity", num(1.0)),
                ("onion", false.into()),
                ("rig", obj(vec![("bones", Value::Array(Vec::new()))])),
                ("cels", Value::Array(vec![obj(vec![("id", Value::String(uid("c"))), ("start", num(0.0)), ("length", num(length)), ("drawingId", Value::String(drawing_id))])])),
            ]);
            d.append(&path!["layers"], layer);
        },
        opts(None),
    );
    id
}

// ---------------------------------------------------------------- building the skeleton

fn free_bone_name(rig: &Value) -> String {
    let names: Vec<&str> = list(rig, "bones").iter().filter_map(|b| s(b, "name")).collect();
    let mut i = list(rig, "bones").len() + 1;
    loop {
        let n = format!("Bone {i}");
        if !names.contains(&n.as_str()) {
            return n;
        }
        i += 1;
    }
}

/// `addBone`: adds a bone from `a` to `b` (where they are on screen at the playhead, so bones can be drawn over a posed character).
/// Returns its id.
pub fn add_bone(store: &mut Store, rig_id: &str, a: Pt, b: Pt, parent: Option<&str>, name: Option<&str>) -> Option<String> {
    let frame = store.ui().frame;
    let (ra, rb) = {
        let doc = store.doc();
        let r = list(doc, "layers").iter().find(|l| s(l, "id") == Some(rig_id))?;
        if !is_rig_layer(Some(r)) {
            return None;
        }
        // Drawn under a posed parent: put it where it would have to be at rest to land here.
        let ps = parent.and_then(|p| rig_state(&r["rig"], &rig_pose_at(doc, r, frame)).get(p).map(|s| s.skin));
        match ps {
            Some(skin) => {
                let inv = invert(&skin);
                (apply_mat(&inv, a.0, a.1), apply_mat(&inv, b.0, b.1))
            }
            None => (a, b),
        }
    };
    let id = uid("b");
    let (rid, parent, name, made) = (rig_id.to_string(), parent.map(str::to_string), name.map(str::to_string), id.clone());
    store.update(
        "Add bone",
        move |d| {
            let Some(i) = rig_index(d.doc(), &rid) else { return };
            let rig = d.get(&path!["layers", i, "rig"]).cloned().unwrap_or(Value::Null);
            let name = name.clone().unwrap_or_else(|| free_bone_name(&rig));
            d.append(&path!["layers", i, "rig", "bones"], bone_between(&made, &name, ra, rb, parent.as_deref()));
        },
        opts(None),
    );
    Some(id)
}

fn bone_pt(x: f64, y: f64, angle: f64, length: f64) -> Pt {
    (x + cos((angle * PI) / 180.0) * length, y + sin((angle * PI) / 180.0) * length)
}

/// `moveJoint`: moves a bone's joint or tip in its rest position, from where the pointer is on screen. Bones hanging from a moved tip move
/// their joints with it.
pub fn move_joint(store: &mut Store, rig_id: &str, bone_id: &str, tip: bool, p: Pt) {
    let frame = store.ui().frame;
    let (posed, parent_skin, pose_xy) = {
        let doc = store.doc();
        let Some(r) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(rig_id)) else { return };
        if !is_rig_layer(Some(r)) {
            return;
        }
        let pose = rig_pose_at(doc, r, frame);
        let st = rig_state(&r["rig"], &pose);
        let Some(sb) = st.get(bone_id) else { return };
        let parent = list(&r["rig"], "bones").iter().find(|b| s(b, "id") == Some(bone_id)).and_then(|b| s(b, "parent")).and_then(|pid| st.get(pid)).map(|p| p.skin);
        let pxy = pose.get(bone_id).map(|bp| (f_or(bp, "x", 0.0), f_or(bp, "y", 0.0)));
        (sb.posed, parent, pxy)
    };
    let (rid, bid) = (rig_id.to_string(), bone_id.to_string());
    let key = format!("rig-joint-{bone_id}-{}", if tip { "tip" } else { "base" });
    store.update(
        if tip { "Change bone" } else { "Move joint" },
        move |d| {
            let Some(i) = rig_index(d.doc(), &rid) else { return };
            let Some(Value::Array(bones)) = d.at(&path!["layers", i, "rig", "bones"]) else { return };
            let Some(bi) = bones.iter().position(|b| s(b, "id") == Some(bid.as_str())) else { return };
            let (bx, by, ba, bl) = (f(&bones[bi], "x"), f(&bones[bi], "y"), f(&bones[bi], "angle"), f(&bones[bi], "length"));
            let old_tip = bone_pt(bx, by, ba, bl);
            let b = &mut bones[bi];
            if tip {
                // In the bone's own posed space: how far along, and how far it turned.
                let local = apply_mat(&invert(&posed), p.0, p.1);
                b["length"] = num(max(2.0, hypot(local.0, local.1)));
                b["angle"] = num(wrap_angle(ba + (atan2(local.1, local.0) * 180.0) / PI));
            } else {
                let rest_p = match parent_skin {
                    Some(sk) => apply_mat(&invert(&sk), p.0, p.1),
                    None => {
                        let (px, py) = pose_xy.unwrap_or((0.0, 0.0));
                        (p.0 - px, p.1 - py)
                    }
                };
                b["x"] = num(rest_p.0);
                b["y"] = num(rest_p.1);
                b["length"] = num(max(2.0, hypot(old_tip.0 - rest_p.0, old_tip.1 - rest_p.1)));
                b["angle"] = num((atan2(old_tip.1 - rest_p.1, old_tip.0 - rest_p.0) * 180.0) / PI);
            }
            let new_tip = bone_pt(f(b, "x"), f(b, "y"), f(b, "angle"), f(b, "length"));
            for c in bones.iter_mut() {
                if s(c, "parent") == Some(bid.as_str()) && hypot(f(c, "x") - old_tip.0, f(c, "y") - old_tip.1) < 0.75 {
                    let ct = bone_pt(f(c, "x"), f(c, "y"), f(c, "angle"), f(c, "length"));
                    c["x"] = num(new_tip.0);
                    c["y"] = num(new_tip.1);
                    c["length"] = num(max(2.0, hypot(ct.0 - new_tip.0, ct.1 - new_tip.1)));
                    c["angle"] = num((atan2(ct.1 - new_tip.1, ct.0 - new_tip.0) * 180.0) / PI);
                }
            }
        },
        opts(Some(&key)),
    );
}

/// `deleteBone`: deletes a bone. By default its children hang from its parent instead; with `with_branch` the bones hanging from it go
/// too. Layers attached to a removed bone move to the nearest bone left above it.
pub fn delete_bone(store: &mut Store, rig_id: &str, bone_id: &str, with_branch: bool) {
    let (rid, bid) = (rig_id.to_string(), bone_id.to_string());
    store.update(
        "Delete bone",
        move |d| {
            let Some(ri) = rig_index(d.doc(), &rid) else { return };
            let rig = d.doc()["layers"][ri]["rig"].clone();
            if !list(&rig, "bones").iter().any(|b| s(b, "id") == Some(bid.as_str())) {
                return;
            }
            let gone: Vec<String> = if with_branch { descendants(&rig, &bid) } else { vec![bid.clone()] };
            let parent_of = |id: &str| list(&rig, "bones").iter().find(|b| s(b, "id") == Some(id)).and_then(|b| s(b, "parent")).map(str::to_string);
            // The nearest bone above that is staying, or none.
            let above = |id: &str| -> Option<String> {
                let mut cur = parent_of(id);
                while let Some(c) = cur.clone() {
                    if !gone.contains(&c) {
                        break;
                    }
                    cur = parent_of(&c);
                }
                cur
            };
            let kept: Vec<Value> = list(&rig, "bones")
                .iter()
                .filter(|b| !gone.iter().any(|g| Some(g.as_str()) == s(b, "id")))
                .map(|b| {
                    let mut b = b.clone();
                    if let Some(p) = s(&b, "parent").map(str::to_string) {
                        if gone.contains(&p) {
                            b["parent"] = above(&p).map_or(Value::Null, Value::String);
                        }
                    }
                    b
                })
                .collect();
            let first = kept.first().and_then(|b| s(b, "id")).map(str::to_string);
            let mut new_rig = rig.clone();
            new_rig["bones"] = Value::Array(kept);
            if let Some(Value::Array(poses)) = new_rig.get_mut("poses") {
                for p in poses {
                    if let Some(Value::Object(m)) = p.get_mut("pose") {
                        for g in &gone {
                            m.shift_remove(g);
                        }
                    }
                }
            }
            if let Some(slot) = d.at(&path!["layers", ri, "rig"]) {
                *slot = new_rig.clone();
            }
            let Some(Value::Array(layers)) = d.at(&path!["layers"]) else { return };
            for l in layers.iter_mut() {
                if l.get("bind").and_then(|b| s(b, "rig")) != Some(rid.as_str()) {
                    continue;
                }
                if has(&l["bind"], "mesh") {
                    let mesh = reskin(&new_rig, &l["bind"]["mesh"]);
                    l["bind"]["mesh"] = mesh;
                }
                let bone = s_or_empty(&l["bind"], "bone").to_string();
                if gone.contains(&bone) {
                    if let Some(up) = above(&bone) {
                        l["bind"]["bone"] = Value::String(up);
                    } else if let Some(first) = &first {
                        l["bind"]["bone"] = Value::String(first.clone());
                    } else if let Value::Object(m) = l {
                        m.shift_remove("bind");
                    }
                }
            }
        },
        opts(None),
    );
}

/// `childBones`: the bones hanging straight from a bone.
pub fn child_bones<'a>(rig: &'a Value, id: &str) -> Vec<&'a Value> {
    list(rig, "bones").iter().filter(|b| s(b, "parent") == Some(id)).collect()
}

/// `renameBone`.
pub fn rename_bone(store: &mut Store, rig_id: &str, bone_id: &str, name: &str) {
    let n = name.trim().to_string();
    if n.is_empty() {
        return;
    }
    let (rid, bid) = (rig_id.to_string(), bone_id.to_string());
    store.update(
        "Rename bone",
        move |d| {
            let Some(ri) = rig_index(d.doc(), &rid) else { return };
            let Some(bi) = list(&d.doc()["layers"][ri]["rig"], "bones").iter().position(|b| s(b, "id") == Some(bid.as_str())) else { return };
            d.set(&path!["layers", ri, "rig", "bones", bi], "name", Value::String(n.clone()));
        },
        opts(None),
    );
}

/// `setPin`.
pub fn set_pin(store: &mut Store, rig_id: &str, bone_id: &str, pin: bool) {
    let (rid, bid) = (rig_id.to_string(), bone_id.to_string());
    store.update(
        if pin { "Pin bone" } else { "Unpin bone" },
        move |d| {
            let Some(ri) = rig_index(d.doc(), &rid) else { return };
            let Some(bi) = list(&d.doc()["layers"][ri]["rig"], "bones").iter().position(|b| s(b, "id") == Some(bid.as_str())) else { return };
            if pin {
                d.set(&path!["layers", ri, "rig", "bones", bi], "pin", true.into());
            } else if let Some(Value::Object(m)) = d.at(&path!["layers", ri, "rig", "bones", bi]) {
                m.shift_remove("pin");
            }
        },
        opts(None),
    );
}

// ---------------------------------------------------------------- poses

/// `needsNewPoseKey`: whether posing at `frame` would make a new key (so the glide-or-jump question applies).
pub fn needs_new_pose_key(rig: &Value, frame: f64) -> bool {
    !list(rig, "cels").iter().any(|c| f(c, "start") == frame)
}

fn cel_end(c: &Value) -> f64 {
    f(c, "start") + f(c, "length")
}

/// `writePose`: writes a pose on a bones layer at `frame` (on a draft). If no key starts there, one is made: a held key is split, or the
/// key before is stretched to reach it, and the frames between glide or jump (`glide`).
pub fn write_pose(d: &mut Draft, rig_id: &str, frame: f64, pose: &Value, glide: bool) {
    let Some(li) = rig_index(d.doc(), rig_id) else { return };
    let mut layer = d.doc()["layers"][li].clone();
    let mut doc_length = f(d.doc(), "length");
    let mut cels: Vec<Value> = list(&layer, "cels").to_vec();
    let mut cel_idx = cels.iter().position(|c| f(c, "start") == frame);
    if cel_idx.is_none() {
        let dr_id = uid("v");
        d.put_key(&path!["drawings"], &dr_id, Some(obj(vec![("id", Value::String(dr_id.clone())), ("kind", "vector".into()), ("shapes", Value::Array(Vec::new()))])));
        let cover = cel_at(&layer, frame);
        let made_id;
        if let Some(ci) = cover {
            let end = cel_end(&cels[ci]);
            let start = f(&cels[ci], "start");
            cels[ci]["length"] = num(frame - start);
            let mut made = obj(vec![("id", Value::String(uid("c"))), ("start", num(frame)), ("length", num(end - frame)), ("drawingId", Value::String(dr_id.clone()))]);
            made_id = s_or_empty(&made, "id").to_string();
            if let Some(t) = cels[ci].get("tween").filter(|t| crate::jv::truthy(Some(t))).cloned() {
                made["tween"] = t;
            }
            if glide {
                if cels[ci].get("tween").is_none_or(Value::is_null) {
                    cels[ci]["tween"] = obj(vec![("ease", "easeInOut".into())]);
                }
            } else if let Value::Object(m) = &mut cels[ci] {
                m.shift_remove("tween");
            }
            cels.push(made);
        } else {
            let prev = cels.iter().rposition(|c| f(c, "start") < frame);
            let next = cels.iter().position(|c| f(c, "start") > frame);
            if let Some(pi) = prev {
                let start = f(&cels[pi], "start");
                cels[pi]["length"] = num(frame - start);
                if glide {
                    if cels[pi].get("tween").is_none_or(Value::is_null) {
                        cels[pi]["tween"] = obj(vec![("ease", "easeInOut".into())]);
                    }
                } else if let Value::Object(m) = &mut cels[pi] {
                    m.shift_remove("tween");
                }
            }
            let length = match next {
                Some(ni) => f(&cels[ni], "start") - frame,
                None => max(1.0, doc_length - frame),
            };
            let mut made = obj(vec![("id", Value::String(uid("c"))), ("start", num(frame)), ("length", num(length)), ("drawingId", Value::String(dr_id.clone()))]);
            if next.is_some() && glide {
                made["tween"] = obj(vec![("ease", "easeInOut".into())]);
            }
            made_id = s_or_empty(&made, "id").to_string();
            cels.push(made);
        }
        // `l.cels.sort((a, b) => a.start - b.start)`: stable.
        cels.sort_by(|a, b| f(a, "start").partial_cmp(&f(b, "start")).unwrap_or(std::cmp::Ordering::Equal));
        let made_len = cels.iter().find(|c| s(c, "id") == Some(made_id.as_str())).map_or(0.0, |c| f(c, "length"));
        if frame + made_len > doc_length {
            doc_length = frame + made_len;
            d.put_key(&path![], "length", Some(num(doc_length)));
        }
        cel_idx = cels.iter().position(|c| s(c, "id") == Some(made_id.as_str()));
    }
    let Some(ci) = cel_idx else { return };
    layer["cels"] = Value::Array(cels.clone());
    if let Some(slot) = d.at(&path!["layers", li, "cels"]) {
        *slot = layer["cels"].clone();
    }
    let drawing_id = s_or_empty(&cels[ci], "drawingId").to_string();
    let is_vector = fl_format::packed::drawing(d.doc(), &drawing_id).as_deref().is_some_and(|dr| s(dr, "kind") == Some("vector"));
    if !is_vector {
        return;
    }
    // A drawing shared by two keys gets its own copy first, so the other key keeps its pose.
    let shared = cels.iter().enumerate().any(|(i, c)| i != ci && s(c, "drawingId") == Some(drawing_id.as_str()));
    let tidy = crate::rig::tidy_pose(pose);
    if shared {
        let nd = uid("v");
        let mut drawing = obj(vec![("id", Value::String(nd.clone())), ("kind", "vector".into()), ("shapes", Value::Array(Vec::new()))]);
        drawing["pose"] = tidy;
        d.put_key(&path!["drawings"], &nd, Some(drawing));
        d.set(&path!["layers", li, "cels", ci], "drawingId", Value::String(nd));
        return;
    }
    d.set(&path!["drawings", drawing_id.as_str()], "pose", tidy);
}

/// `setPose`: sets the pose at the playhead (one undo step; pass `coalesce` while dragging).
pub fn set_pose(store: &mut Store, rig_id: &str, pose: &Value, label: &str, coalesce: Option<&str>, glide: bool) {
    let frame = store.ui().frame;
    let (rid, pose) = (rig_id.to_string(), pose.clone());
    store.update(label, move |d| write_pose(d, &rid, frame, &pose, glide), opts(coalesce));
}

/// `resetPose`: Some(why not), or None when it did it.
pub fn reset_pose(store: &mut Store, rig_id: Option<&str>, glide: bool) -> Option<String> {
    let id = match rig_id {
        Some(id) => list(store.doc(), "layers").iter().find(|l| s(l, "id") == Some(id)).map(|_| id.to_string()),
        None => rig_id_now(store),
    };
    let Some(id) = id else { return Some(NO_BONES.into()) };
    set_pose(store, &id, &Value::Object(Map::new()), "Reset pose", None, glide);
    None
}

fn pose_edit(store: &mut Store, label: &str, glide: bool, make: impl Fn(&Value, &Value) -> Value) -> Option<String> {
    let Some(id) = rig_id_now(store) else { return Some(NO_BONES.into()) };
    let next = {
        let rig = current_rig(store.doc(), store.ui().active_layer_id.as_deref())?;
        make(&rig["rig"], &current_pose(store, rig))
    };
    set_pose(store, &id, &next, label, None, glide);
    None
}

/// `mirrorCurrentPose`.
pub fn mirror_current_pose(store: &mut Store, glide: bool) -> Option<String> {
    pose_edit(store, "Mirror pose", glide, mirror_pose)
}

/// `swapCurrentSides`.
pub fn swap_current_sides(store: &mut Store, glide: bool) -> Option<String> {
    pose_edit(store, "Swap left and right", glide, swap_sides)
}

// ---------------------------------------------------------------- the pose library

/// `savePose`.
pub fn save_pose(store: &mut Store, name: Option<&str>) -> Option<String> {
    let Some(id) = rig_id_now(store) else { return Some(NO_BONES.into()) };
    let pose = {
        let rig = current_rig(store.doc(), store.ui().active_layer_id.as_deref())?;
        crate::rig::tidy_pose(&current_pose(store, rig))
    };
    let name = name.map(str::to_string);
    store.update(
        "Save pose",
        move |d| {
            let Some(ri) = rig_index(d.doc(), &id) else { return };
            let Some(Value::Object(rig)) = d.at(&path!["layers", ri, "rig"]) else { return };
            let list_v = rig.entry("poses").or_insert_with(|| Value::Array(Vec::new()));
            let Value::Array(poses) = list_v else { return };
            let names: Vec<String> = poses.iter().filter_map(|p| s(p, "name")).map(str::to_string).collect();
            let given = name.as_deref().map(str::trim).filter(|n| !n.is_empty());
            let mut n = given.map_or_else(|| format!("Pose {}", poses.len() + 1), str::to_string);
            let mut i = 2;
            while names.contains(&n) {
                n = format!("{} {}", given.unwrap_or("Pose"), i);
                i += 1;
            }
            poses.push(obj(vec![("id", Value::String(uid("o"))), ("name", Value::String(n)), ("pose", pose.clone())]));
        },
        opts(None),
    );
    None
}

/// `applySavedPose`.
pub fn apply_saved_pose(store: &mut Store, pose_id: &str, mirrored: bool, glide: bool) -> Option<String> {
    let (rid, saved) = {
        let rig = current_rig(store.doc(), store.ui().active_layer_id.as_deref());
        let saved = rig.and_then(|r| list(&r["rig"], "poses").iter().find(|p| s(p, "id") == Some(pose_id)).map(|p| (r.clone(), p.clone())));
        match saved {
            Some((r, p)) => (s_or_empty(&r, "id").to_string(), (r["rig"].clone(), p)),
            None => return Some("That pose is gone.".into()),
        }
    };
    let (rig, p) = saved;
    let name = s_or_empty(&p, "name").to_string();
    let pose = if mirrored { mirror_pose(&rig, &p["pose"]) } else { p["pose"].clone() };
    let label = if mirrored { format!("Apply pose {name}, mirrored") } else { format!("Apply pose {name}") };
    set_pose(store, &rid, &pose, &label, None, glide);
    None
}

/// `renameSavedPose`.
pub fn rename_saved_pose(store: &mut Store, pose_id: &str, name: &str) {
    let Some(rid) = rig_id_now(store) else { return };
    if name.trim().is_empty() {
        return;
    }
    let (pid, n) = (pose_id.to_string(), name.trim().to_string());
    store.update(
        "Rename pose",
        move |d| {
            let Some(ri) = rig_index(d.doc(), &rid) else { return };
            let Some(pi) = list(&d.doc()["layers"][ri]["rig"], "poses").iter().position(|p| s(p, "id") == Some(pid.as_str())) else { return };
            d.set(&path!["layers", ri, "rig", "poses", pi], "name", Value::String(n.clone()));
        },
        opts(None),
    );
}

/// `deleteSavedPose`.
pub fn delete_saved_pose(store: &mut Store, pose_id: &str) {
    let Some(rid) = rig_id_now(store) else { return };
    let pid = pose_id.to_string();
    store.update(
        "Delete pose",
        move |d| {
            let Some(ri) = rig_index(d.doc(), &rid) else { return };
            if !d.doc()["layers"][ri]["rig"].get("poses").is_some_and(Value::is_array) {
                return;
            }
            if let Some(Value::Array(poses)) = d.at(&path!["layers", ri, "rig", "poses"]) {
                poses.retain(|p| s(p, "id") != Some(pid.as_str()));
            }
        },
        opts(None),
    );
}

// ---------------------------------------------------------------- attaching layers

/// `layerArtBox`: what a layer has drawn on it at rest (its first key), as a box, or None when it's empty.
pub fn layer_art_box(store: &Store, kinds: &ShapeKinds, layer: &Value, frame: f64) -> Option<Box4> {
    let doc = store.doc();
    let cels = list(layer, "cels");
    let cel = cel_at(layer, frame).map(|i| &cels[i]).or_else(|| cels.first())?;
    let d = fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| !d.is_null())?;
    let d = &*d;
    match s(d, "kind") {
        Some("vector") => shapes_bounds(doc, kinds, list(d, "shapes")).map(|b| Box4 { x: b.x, y: b.y, w: b.w, h: b.h }),
        Some("pixel") => {
            let ps = if s(layer, "kind") == Some("pixel") { f(layer, "pixelSize") } else { 1.0 };
            let (w, h) = (f(d, "width") as i64, f(d, "height") as i64);
            let key = crate::doc::blob_key(&d["pixels"])?;
            let bytes = store.blobs.get(key)?;
            let (mut x0, mut y0, mut x1, mut y1) = (i64::MAX, i64::MAX, -1i64, -1i64);
            for y in 0..h {
                for x in 0..w {
                    if bytes.get(((y * w + x) * 4 + 3) as usize).copied().unwrap_or(0) != 0 {
                        x0 = x0.min(x);
                        x1 = x1.max(x);
                        y0 = y0.min(y);
                        y1 = y1.max(y);
                    }
                }
            }
            if x1 < 0 {
                return None;
            }
            let (ox, oy) = (f_or(d, "x", 0.0), f_or(d, "y", 0.0));
            Some(Box4 { x: (x0 as f64 + ox) * ps, y: (y0 as f64 + oy) * ps, w: (x1 - x0 + 1) as f64 * ps, h: (y1 - y0 + 1) as f64 * ps })
        }
        _ => None,
    }
}

/// `attachableLayers`: layers that could be attached to the rig's bones (not bones layers, not tilemaps).
pub fn attachable_layers(doc: &Value) -> Vec<&Value> {
    list(doc, "layers").iter().filter(|l| !is_rig_layer(Some(l)) && s(l, "kind") != Some("tilemap")).collect()
}

/// `attachLayer`: attaches a layer to one bone (it moves with it, like a cut-out part), or with `bone_id` None, lets it go.
pub fn attach_layer(store: &mut Store, layer_id: &str, rig_id: &str, bone_id: Option<&str>) {
    let (lid, rid, bid) = (layer_id.to_string(), rig_id.to_string(), bone_id.map(str::to_string));
    store.update(
        if bone_id.is_some() { "Attach to bone" } else { "Detach from bones" },
        move |d| {
            let Some(li) = layer_index(d.doc(), &lid) else { return };
            match &bid {
                Some(b) => {
                    d.set(&path!["layers", li], "bind", obj(vec![("rig", Value::String(rid.clone())), ("bone", Value::String(b.clone()))]));
                }
                None => {
                    d.put_key(&path!["layers", li], "bind", None);
                }
            }
        },
        opts(None),
    );
}

/// `bendLayer`: lets a layer bend with the bones: a mesh over its art, each point weighted to the nearest bones. `covered` says whether a
/// square of the mesh has any art in it (all do when it's missing). Returns why not, if it couldn't.
pub fn bend_layer(store: &mut Store, kinds: &ShapeKinds, layer_id: &str, rig_id: &str, covered: Option<&dyn Fn(f64, f64, f64, f64) -> bool>) -> Option<String> {
    let frame = store.ui().frame;
    let (mesh, main) = {
        let doc = store.doc();
        let layer = find_layer(doc, Some(layer_id));
        let r = list(doc, "layers").iter().find(|l| s(l, "id") == Some(rig_id));
        let (Some(layer), Some(r)) = (layer, r.filter(|r| is_rig_layer(Some(r)))) else { return Some("Pick a layer and a skeleton first.".into()) };
        if list(&r["rig"], "bones").is_empty() {
            return Some("Draw some bones first, with the Bone tool (K).".into());
        }
        let nothing = || Some("That layer has nothing drawn on it yet.".to_string());
        let Some(b) = layer_art_box(store, kinds, layer, frame) else { return nothing() };
        if b.w < 1.0 || b.h < 1.0 {
            return nothing();
        }
        let pad = 2.0;
        let grid = grid_mesh(&Box4 { x: b.x - pad, y: b.y - pad, w: b.w + pad * 2.0, h: b.h + pad * 2.0 }, 14.0, covered);
        if grid.triangles.is_empty() {
            return nothing();
        }
        let mesh = skin_mesh(&r["rig"], &grid, 4);
        let centre = (b.x + b.w / 2.0, b.y + b.h / 2.0);
        let main = nearest_bone(&r["rig"], centre).and_then(|b| s(b, "id")).map(str::to_string).unwrap_or_default();
        (mesh.to_value(), main)
    };
    let (lid, rid) = (layer_id.to_string(), rig_id.to_string());
    store.update(
        "Bend with bones",
        move |d| {
            let Some(li) = layer_index(d.doc(), &lid) else { return };
            d.set(&path!["layers", li], "bind", obj(vec![("rig", Value::String(rid.clone())), ("bone", Value::String(main.clone())), ("mesh", mesh.clone())]));
        },
        opts(None),
    );
    None
}

/// `autoAttach`: attaches every layer that isn't attached yet to the bone nearest the middle of its art. Returns how many were attached.
pub fn auto_attach(store: &mut Store, kinds: &ShapeKinds, rig_id: Option<&str>) -> usize {
    let frame = store.ui().frame;
    let plan: Vec<(String, String)>;
    let rid;
    {
        let doc = store.doc();
        let r = match rig_id {
            Some(id) => list(doc, "layers").iter().find(|l| s(l, "id") == Some(id)),
            None => current_rig(doc, store.ui().active_layer_id.as_deref()),
        };
        let Some(r) = r.filter(|r| is_rig_layer(Some(r)) && !list(&r["rig"], "bones").is_empty()) else { return 0 };
        rid = s_or_empty(r, "id").to_string();
        // Layers much bigger than the skeleton, or off to one side of it (a floor, a sky), are scenery, not parts.
        let st = rig_state(&r["rig"], &Value::Object(Map::new()));
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for b in &st.bones {
            for p in [b.base, b.tip] {
                x0 = min(x0, p.0);
                y0 = min(y0, p.1);
                x1 = max(x1, p.0);
                y1 = max(y1, p.1);
            }
        }
        let size = max(max(x1 - x0, y1 - y0), 20.0);
        let mut out = Vec::new();
        for l in attachable_layers(doc) {
            if has(l, "bind") || has(l, "reference") {
                continue;
            }
            let Some(b) = layer_art_box(store, kinds, l, frame) else { continue };
            let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            if max(b.w, b.h) > size * 1.5 {
                continue;
            }
            if cx < x0 - size * 0.3 || cx > x1 + size * 0.3 || cy < y0 - size * 0.3 || cy > y1 + size * 0.3 {
                continue;
            }
            if let Some(bone) = bone_for_box(&r["rig"], &b) {
                out.push((s_or_empty(l, "id").to_string(), s_or_empty(bone, "id").to_string()));
            }
        }
        plan = out;
    }
    if plan.is_empty() {
        return 0;
    }
    let n = plan.len();
    store.update(
        "Attach parts to bones",
        move |d| {
            for (lid, bid) in &plan {
                let Some(li) = layer_index(d.doc(), lid) else { continue };
                d.set(&path!["layers", li], "bind", obj(vec![("rig", Value::String(rid.clone())), ("bone", Value::String(bid.clone()))]));
            }
        },
        opts(None),
    );
    n
}

/// `boneName`: the bone a layer follows, by name, for lists.
pub fn bone_name(rig: &Value, id: Option<&str>) -> String {
    list(rig, "bones").iter().find(|b| s(b, "id") == id).and_then(|b| s(b, "name")).unwrap_or("").to_string()
}

// ---------------------------------------------------------------- painting weights

const NO_MESH: &str = "Pick a layer that bends with the bones first: Rigging > Bend this layer with the bones.";

/// What the brush paints on: the layer, and the bones layer it follows.
pub struct PaintTarget {
    pub layer_id: String,
    pub rig_id: String,
}

/// `paintTarget`: the active layer, if it bends with bones (has a mesh) and its bones layer is still there.
pub fn paint_target(doc: &Value, active: Option<&str>) -> Option<PaintTarget> {
    let layer = find_layer(doc, active)?;
    let mesh = layer.get("bind").and_then(|b| b.get("mesh"))?;
    if list(mesh, "points").is_empty() {
        return None;
    }
    let rig = bind_rig(doc, layer)?;
    Some(PaintTarget { layer_id: s_or_empty(layer, "id").to_string(), rig_id: s_or_empty(&rig, "id").to_string() })
}

/// `paintBone`: the bone being painted: the picked one if it's in this rig, else the one the layer mostly follows.
pub fn paint_bone(doc: &Value, t: &PaintTarget, selected: Option<&str>) -> String {
    let rig = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str()));
    let layer = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.layer_id.as_str()));
    match (selected, rig) {
        (Some(sel), Some(r)) if list(&r["rig"], "bones").iter().any(|b| s(b, "id") == Some(sel)) => sel.to_string(),
        _ => layer.map_or(String::new(), |l| s_or_empty(&l["bind"], "bone").to_string()),
    }
}

/// `setLayerMesh`: replaces a layer's mesh (one undo step, or part of one while `coalesce` stays the same).
pub fn set_layer_mesh(store: &mut Store, layer_id: &str, mesh: Value, label: &str, coalesce: Option<&str>) {
    let lid = layer_id.to_string();
    store.update(
        label,
        move |d| {
            let Some(li) = layer_index(d.doc(), &lid) else { return };
            if has(&d.doc()["layers"][li], "bind") {
                d.set(&path!["layers", li, "bind"], "mesh", mesh.clone());
            }
        },
        opts(coalesce),
    );
}

/// `normaliseActive`.
pub fn normalise_active(store: &mut Store) -> Option<String> {
    let t = paint_target(store.doc(), store.ui().active_layer_id.as_deref());
    let Some(t) = t else { return Some(NO_MESH.into()) };
    let next = {
        let doc = store.doc();
        let layer = find_layer(doc, Some(&t.layer_id))?;
        let rig = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str()))?;
        normalise_weights(&Mesh::from_value(&layer["bind"]["mesh"]), &rig["rig"]).to_value()
    };
    set_layer_mesh(store, &t.layer_id, next, "Even out bending", None);
    None
}

/// `smoothActive`.
pub fn smooth_active(store: &mut Store) -> Option<String> {
    let t = paint_target(store.doc(), store.ui().active_layer_id.as_deref());
    let Some(t) = t else { return Some(NO_MESH.into()) };
    let next = {
        let doc = store.doc();
        let layer = find_layer(doc, Some(&t.layer_id))?;
        let rig = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str()))?;
        smooth_weights(&Mesh::from_value(&layer["bind"]["mesh"]), &rig["rig"], 0.5).to_value()
    };
    set_layer_mesh(store, &t.layer_id, next, "Smooth bending", None);
    None
}

/// What one touch of the weight brush is (`WeightBrush` and the Alt flip).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Brush {
    pub mode: BrushMode,
    pub size: f64,
    pub strength: f64,
}

impl Default for Brush {
    fn default() -> Brush {
        Brush { mode: BrushMode::More, size: 30.0, strength: 0.35 }
    }
}

/// The weights tool's `dab`: one touch of the brush at `p` on the active bending layer, joined to the stroke by `key`. True when it
/// painted.
pub fn paint_dab(store: &mut Store, brush: &Brush, bone: Option<&str>, p: Pt, alt: bool, key: &str) -> bool {
    let frame = store.ui().frame;
    let Some(t) = paint_target(store.doc(), store.ui().active_layer_id.as_deref()) else { return false };
    let mode = if alt && brush.mode != BrushMode::Smooth { if brush.mode == BrushMode::More { BrushMode::Less } else { BrushMode::More } } else { brush.mode };
    let next = {
        let doc = store.doc();
        let Some(layer) = find_layer(doc, Some(&t.layer_id)) else { return false };
        let Some(rig) = list(doc, "layers").iter().find(|l| s(l, "id") == Some(t.rig_id.as_str())) else { return false };
        let mesh = Mesh::from_value(&layer["bind"]["mesh"]);
        let posed = mesh_at(doc, layer, frame).unwrap_or_else(|| mesh.points.clone());
        let bone_id = paint_bone(doc, &t, bone);
        paint_weights(&mesh, &rig["rig"], &bone_id, &posed, &Dab { at: p, radius: brush.size, strength: brush.strength, mode })
    };
    let Some(next) = next else { return false };
    set_layer_mesh(store, &t.layer_id, next.to_value(), if mode == BrushMode::Smooth { "Smooth bending" } else { "Paint bending" }, Some(key));
    true
}
