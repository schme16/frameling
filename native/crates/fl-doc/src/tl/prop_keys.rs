//! `src/timeline/propKeys.ts` (with the row definitions of `src/timeline/tracks.ts` that editing needs): editing one row's keys on
//! their own, without touching the drawing or the other rows: a symbol's position, size, turn, slant, see-through and tint, one
//! bone's pose, a line's draw-on, or the camera's place, zoom and turn. A property key is a drawing key where that row's value
//! differs from the key before, so moving it means: the key it leaves takes the earlier value, and the frame it lands on (a drawing
//! key already there, or a new one cut out of the hold or tween it lands in) takes its value. Everything else stays as it was.
//!
//! `plan_prop_edits` only looks (so a refusal leaves the document alone); `apply_prop_edits` does it.

use fl_format::packed::Drawing;
use serde_json::{json, Value};
use std::collections::HashSet;

use super::offset_core::split_cel;
use super::refs::{prop_ref, KeyRef};
use super::*;
use crate::draft::Draft;
use crate::jv::{f_or, has, list, s, s_or_empty, truthy};
use crate::symbols::{all_layer_lists, is_instance, next_key, pair_instances};
use crate::trim_tween::{can_trim, shape_line, trim_of};
use crate::tween_cut::cut_problem;

/// Picked property keys: layer, then row id, then the drawing keys (cel ids) they sit on, in the order picked.
pub type PropPicks = Vec<(String, Vec<(String, Vec<String>)>)>;

/// What each drawing key holds for a row: indexes into what the row reads (a drawing's shapes), or None where it holds nothing.
type Lists = Vec<Option<Vec<usize>>>;

/// One editable row of a layer (`RowDef`): how to find what each drawing key holds for it, and to read and write its numbers.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    CamPosition,
    CamZoom,
    CamRotation,
    Bone(String),
    Position,
    Scale,
    Rotation,
    Skew,
    Opacity,
    Tint,
    Trim,
}

/// `rowOf`: one row of a layer by its id, or None when the layer doesn't have it.
pub fn row_of(layer: &Value, row_id: &str) -> Option<Row> {
    match s(layer, "kind") {
        Some("camera") => match row_id {
            "cam-position" => Some(Row::CamPosition),
            "cam-zoom" => Some(Row::CamZoom),
            "cam-rotation" => Some(Row::CamRotation),
            _ => None,
        },
        Some("vector") => {
            if let Some(rest) = row_id.strip_prefix("bone-") {
                let bones = layer.get("rig").map(|r| list(r, "bones")).unwrap_or(&[]);
                return bones.iter().any(|b| s_or_empty(b, "id") == rest).then(|| Row::Bone(rest.to_string()));
            }
            match row_id {
                "trim" => Some(Row::Trim),
                "position" => Some(Row::Position),
                "scale" => Some(Row::Scale),
                "rotation" => Some(Row::Rotation),
                "skew" => Some(Row::Skew),
                "opacity" => Some(Row::Opacity),
                "tint" => Some(Row::Tint),
                _ => None,
            }
        }
        _ => None,
    }
}

fn drawing_of<'a>(doc: &'a Value, cel: &Value) -> Option<fl_format::packed::Drawing<'a>> {
    fl_format::packed::drawing(doc, s_or_empty(cel, "drawingId")).filter(|d| !d.is_null())
}

fn tf(sh: &Value, k: &str) -> f64 {
    sh.get("transform").map_or(f64::NAN, |t| f_or(t, k, f64::NAN))
}

/// `parseInt(color.replace('#', '').slice(0, 6), 16) || 0`.
fn hex_number(color: &str) -> f64 {
    let t: String = color.replacen('#', "", 1).chars().take(6).collect();
    let digits: String = t.chars().take_while(char::is_ascii_hexdigit).collect();
    if digits.is_empty() { 0.0 } else { u64::from_str_radix(&digits, 16).map_or(0.0, |n| n as f64) }
}

fn is_kind(d: &Value, kind: &str) -> bool {
    s(d, "kind") == Some(kind)
}

impl Row {
    pub fn id(&self) -> String {
        match self {
            Row::CamPosition => "cam-position".into(),
            Row::CamZoom => "cam-zoom".into(),
            Row::CamRotation => "cam-rotation".into(),
            Row::Bone(b) => format!("bone-{b}"),
            Row::Position => "position".into(),
            Row::Scale => "scale".into(),
            Row::Rotation => "rotation".into(),
            Row::Skew => "skew".into(),
            Row::Opacity => "opacity".into(),
            Row::Tint => "tint".into(),
            Row::Trim => "trim".into(),
        }
    }

    /// What a key needs under it, for a refusal.
    pub fn noun(&self) -> &'static str {
        match self {
            Row::CamPosition | Row::CamZoom | Row::CamRotation => "a camera key",
            Row::Bone(_) => "a bones key",
            Row::Trim => "a line",
            _ => "a symbol",
        }
    }

    /// `instanceLists`, `trimLists`, `poseHolders` and `cameraHolders`: what each drawing key holds for this row.
    pub fn holders(&self, doc: &Value, layer: &Value) -> Lists {
        let cels = list(layer, "cels");
        match self {
            Row::CamPosition | Row::CamZoom | Row::CamRotation => cels.iter().map(|c| drawing_of(doc, c).filter(|d| is_kind(d, "camera")).map(|_| vec![0])).collect(),
            Row::Bone(_) => cels.iter().map(|c| drawing_of(doc, c).filter(|d| is_kind(d, "vector")).map(|_| vec![0])).collect(),
            Row::Trim => {
                // Each key's drawing is held for as long as the lines pointing into it are.
                let drawings: Vec<Option<Drawing>> = cels.iter().map(|c| drawing_of(doc, c).filter(|d| is_kind(d, "vector"))).collect();
                let drawn: Vec<Vec<(usize, &Value)>> = drawings
                    .iter()
                    .map(|d| d.as_deref().map(|d| list(d, "shapes").iter().enumerate().filter(|(_, x)| can_trim(x)).collect()).unwrap_or_default())
                    .collect();
                let lines: HashSet<&str> = drawn.iter().flatten().filter(|(_, sh)| trim_of(sh).is_some()).map(|(_, sh)| shape_line(sh)).collect();
                if lines.is_empty() {
                    return cels.iter().map(|_| None).collect();
                }
                drawn
                    .iter()
                    .map(|l| {
                        let mine: Vec<usize> = l.iter().filter(|(_, sh)| lines.contains(shape_line(sh))).map(|(i, _)| *i).collect();
                        if mine.is_empty() { None } else { Some(mine) }
                    })
                    .collect()
            }
            _ => {
                // Instances on each key, paired with the key before so the same thing is compared with itself.
                let mut prev: Option<Vec<&Value>> = None;
                let drawings: Vec<Option<Drawing>> = cels.iter().map(|c| drawing_of(doc, c).filter(|d| is_kind(d, "vector"))).collect();
                drawings
                    .iter()
                    .map(|c| {
                        let items: Vec<(usize, &Value)> = c.as_deref().map(|d| list(d, "shapes").iter().enumerate().filter(|(_, x)| is_instance(x)).collect()).unwrap_or_default();
                        if items.is_empty() {
                            prev = None;
                            return None;
                        }
                        let vals: Vec<&Value> = items.iter().map(|x| x.1).collect();
                        let order: Vec<usize> = match &prev {
                            Some(p) => {
                                let pairs = pair_instances(p, &vals);
                                let mut idx: Vec<usize> = pairs.iter().enumerate().filter_map(|(i, x)| x.or(if i < vals.len() { Some(i) } else { None })).collect();
                                // Instances that are new on this key go on the end, so the lists line up.
                                let have: HashSet<usize> = idx.iter().copied().collect();
                                idx.extend((0..vals.len()).filter(|i| !have.contains(i)));
                                idx
                            }
                            None => (0..vals.len()).collect(),
                        };
                        prev = Some(order.iter().map(|&i| vals[i]).collect());
                        Some(order.iter().map(|&i| items[i].0).collect())
                    })
                    .collect()
            }
        }
    }

    /// The thing a holder index points at inside a drawing: a shape, the drawing itself, or the camera's view.
    fn holder<'a>(&self, drawing: &'a Value, h: usize) -> Option<&'a Value> {
        match self {
            Row::CamPosition | Row::CamZoom | Row::CamRotation => drawing.get("view"),
            Row::Bone(_) => Some(drawing),
            _ => list(drawing, "shapes").get(h),
        }
    }

    fn holder_mut<'a>(&self, drawing: &'a mut Value, h: usize) -> Option<&'a mut Value> {
        match self {
            Row::CamPosition | Row::CamZoom | Row::CamRotation => drawing.get_mut("view"),
            Row::Bone(_) => Some(drawing),
            _ => drawing.get_mut("shapes").and_then(Value::as_array_mut).and_then(|a| a.get_mut(h)),
        }
    }

    /// The numbers one holder gives for this row.
    pub fn read(&self, drawing: &Value, h: usize) -> Vec<f64> {
        let Some(x) = self.holder(drawing, h) else { return Vec::new() };
        match self {
            Row::CamPosition => vec![f_or(x, "x", f64::NAN), f_or(x, "y", f64::NAN)],
            Row::CamZoom => vec![f_or(x, "zoom", f64::NAN)],
            Row::CamRotation => vec![f_or(x, "rotation", f64::NAN)],
            Row::Bone(id) => {
                let b = x.get("pose").and_then(|p| p.get(id.as_str()));
                let g = |k: &str, d: f64| b.map_or(d, |b| f_or(b, k, d));
                vec![g("r", 0.0), g("x", 0.0), g("y", 0.0), g("s", 1.0)]
            }
            Row::Position => vec![tf(x, "x"), tf(x, "y")],
            Row::Scale => vec![tf(x, "scaleX"), tf(x, "scaleY")],
            Row::Rotation => vec![tf(x, "rotation")],
            Row::Skew => vec![tf(x, "skew")],
            Row::Opacity => vec![f_or(x, "opacity", f64::NAN)],
            Row::Tint => match x.get("tint").filter(|t| truthy(Some(t))) {
                Some(t) => vec![f_or(t, "amount", f64::NAN), hex_number(s_or_empty(t, "color"))],
                None => vec![0.0, 0.0],
            },
            Row::Trim => {
                let t = trim_of(x);
                vec![t.map_or(0.0, |t| f_or(t, "start", 0.0)), t.map_or(100.0, |t| f_or(t, "end", 100.0)), t.map_or(0.0, |t| f_or(t, "offset", 0.0))]
            }
        }
    }

    /// Writes this row's numbers to one holder of a drawing.
    pub fn write(&self, drawing: &mut Value, h: usize, v: &[f64]) {
        let n = |i: usize| v.get(i).copied().unwrap_or(f64::NAN);
        match self {
            Row::Bone(id) => {
                // A bone at rest is left out of the pose, like the pose tools do.
                let b = crate::rig::bone_pose(n(0), n(1), n(2), n(3));
                if f_or(&b, "r", 0.0) == 0.0 && b.get("x").is_none() && b.get("s").is_none() {
                    if let Some(Value::Object(p)) = drawing.get_mut("pose") {
                        p.shift_remove(id.as_str());
                    }
                } else {
                    if !drawing.get("pose").is_some_and(Value::is_object) {
                        set_val(drawing, "pose", object());
                    }
                    if let Some(p) = drawing.get_mut("pose") {
                        set_val(p, id, b);
                    }
                }
            }
            _ => {
                let Some(x) = self.holder_mut(drawing, h) else { return };
                let in_tf = |x: &mut Value, k: &str, val: f64| {
                    if !x.get("transform").is_some_and(Value::is_object) {
                        set_val(x, "transform", object());
                    }
                    if let Some(t) = x.get_mut("transform") {
                        set_num(t, k, val);
                    }
                };
                match self {
                    Row::CamPosition => {
                        set_num(x, "x", n(0));
                        set_num(x, "y", n(1));
                    }
                    Row::CamZoom => set_num(x, "zoom", n(0)),
                    Row::CamRotation => set_num(x, "rotation", n(0)),
                    Row::Position => {
                        in_tf(x, "x", n(0));
                        in_tf(x, "y", n(1));
                    }
                    Row::Scale => {
                        in_tf(x, "scaleX", n(0));
                        in_tf(x, "scaleY", n(1));
                    }
                    Row::Rotation => in_tf(x, "rotation", n(0)),
                    Row::Skew => in_tf(x, "skew", n(0)),
                    Row::Opacity => set_num(x, "opacity", n(0)),
                    Row::Tint => {
                        let falsy = |a: f64| a == 0.0 || a.is_nan();
                        if falsy(n(0)) && falsy(n(1)) {
                            del(x, "tint");
                        } else {
                            let hex = format!("{:06x}", fl_geom::js::round(n(1)) as i64);
                            set_val(x, "tint", json!({ "amount": crate::jv::num(n(0)), "color": format!("#{hex}") }));
                        }
                    }
                    Row::Trim => write_trim(x, v),
                    Row::Bone(_) => {}
                }
            }
        }
    }
}

/// `writeTrim`: a row's numbers (start, end, slide) written to a shape, keeping how its several lines are taken.
fn write_trim(sh: &mut Value, v: &[f64]) {
    let order_in = trim_of(sh).is_some_and(|t| s(t, "order") == Some("inOrder"));
    let order = fl_format::types::TrimOrder::InOrder;
    let clean = fl_geom::trim::make_trim(v[0], v[1], v[2], order_in.then_some(&order)).and_then(|t| serde_json::to_value(t).ok());
    super::offset_core::write_trim_of(sh, clean);
}

pub fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

// ---------------------------------------------------------------- planning

/// One key of a row as it will be: where it sits and what it holds (one number list per holder).
#[derive(Clone, Debug)]
struct Snap {
    frame: f64,
    value: Vec<Vec<f64>>,
}

#[derive(Clone, Debug)]
struct PropPlan {
    row: Row,
    /// The row's keys after the edit, earliest first.
    keys: Vec<Snap>,
    /// The drawing keys that are moved targets: their frames.
    targets: Vec<f64>,
}

#[derive(Clone, Debug)]
struct LayerPlan {
    layer_id: String,
    props: Vec<PropPlan>,
    /// Frames that need a new drawing key cut out of whatever holds them.
    splits: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct PropEditPlan {
    layers: Vec<LayerPlan>,
    pub changed: bool,
}

impl PropEditPlan {
    /// The ids of the layers the plan reaches.
    pub fn layer_ids(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().map(|l| l.layer_id.as_str())
    }
}

fn is_integer(x: f64) -> bool {
    x.is_finite() && x.fract() == 0.0
}

fn flat(v: &[Vec<f64>]) -> Vec<f64> {
    v.iter().flatten().copied().collect()
}

/// `planPropEdits`: looks at moving (`map`) or taking away (no `map`) the picked property keys. Gives what would happen, or why
/// not when they'd collide, land where there's no symbol, or the row would lose its start.
pub fn plan_prop_edits(doc: &Value, picks: &PropPicks, map: Option<&dyn Fn(f64) -> f64>) -> Result<PropEditPlan, String> {
    let mut layers: Vec<LayerPlan> = Vec::new();
    let mut changed = false;
    for (layer_id, by_prop) in picks {
        let Some(li) = layer_index(doc, layer_id) else { continue };
        let layer = &crate::doc::layers(doc)[li];
        let cels = cels_of(layer);
        let mut lp = LayerPlan { layer_id: layer_id.clone(), props: Vec::new(), splits: Vec::new() };
        for (prop_id, cel_ids) in by_prop {
            let Some(row) = row_of(layer, prop_id) else { continue };
            let lists = row.holders(doc, layer);
            let values: Vec<Option<Vec<Vec<f64>>>> = lists
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    let d = drawing_of(doc, &cels[i]);
                    l.as_ref().map(|l| l.iter().map(|&h| d.as_deref().map_or_else(Vec::new, |d| row.read(d, h))).collect())
                })
                .collect();
            // The row's keys, worked out the way the row draws them.
            let mut old: Vec<(usize, bool)> = Vec::new();
            for (i, v) in values.iter().enumerate() {
                let Some(v) = v else { continue };
                let p = if i > 0 { values[i - 1].as_ref().map(|p| flat(p)) } else { None };
                if p.as_ref().is_none_or(|p| !same(p, &flat(v))) {
                    old.push((i, p.is_none()));
                }
            }
            let picked: Vec<(usize, bool)> = old.iter().copied().filter(|(i, _)| cel_ids.iter().any(|c| c == id_of(&cels[*i]))).collect();
            if picked.is_empty() {
                continue;
            }
            if map.is_none() && picked.iter().any(|k| k.1) {
                return Err("The first key of a row stays: it is where that row starts. Move the drawing instead, or delete the keys after it.".into());
            }
            let mut keys: Vec<Snap> = old.iter().filter(|(i, _)| !picked.iter().any(|p| p.0 == *i)).map(|(i, _)| Snap { frame: start_of(&cels[*i]), value: values[*i].clone().unwrap_or_default() }).collect();
            let mut targets: Vec<f64> = Vec::new();
            if let Some(map) = map {
                for (i, _) in &picked {
                    let cel = &cels[*i];
                    let g = map(start_of(cel));
                    if !is_integer(g) || g < 0.0 || g >= MAX_LENGTH {
                        return Err("That is outside the animation.".into());
                    }
                    let holder = cels.iter().position(|c| start_of(c) <= g && g < end_of(c));
                    let Some(holder) = holder.filter(|h| lists[*h].is_some()) else {
                        return Err(format!("A key on this row needs {} on that frame. Pick a frame that has one.", row.noun()));
                    };
                    let c = &cels[holder];
                    let cut_why = if start_of(c) != g && has(c, "tween") && next_key(layer, holder).is_some() { cut_problem(c.get("tween"), (g - start_of(c)) / length_of(c), length_of(c)) } else { None };
                    if let Some(why) = cut_why {
                        return Err(why.into());
                    }
                    if start_of(c) != g && !lp.splits.contains(&g) {
                        lp.splits.push(g);
                    }
                    targets.push(g);
                    keys.push(Snap { frame: g, value: values[*i].clone().unwrap_or_default() });
                    if g != start_of(cel) {
                        changed = true;
                    }
                }
            }
            keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap_or(std::cmp::Ordering::Equal));
            let mut seen = HashSet::new();
            if !keys.iter().all(|k| seen.insert(k.frame.to_bits())) {
                return Err("Those keys would land on other keys there.".into());
            }
            // The cels as they will be, with the ones to cut out, to check each moved key still shows as a key.
            if map.is_some() && !targets.is_empty() {
                let sim = simulate(layer, &lists, &keys, &lp.splits);
                if targets.iter().any(|g| !sim.contains(&g.to_bits())) {
                    return Err("That key would not show: the row has the same value there as just before. Pick a frame after the first key.".into());
                }
            }
            if map.is_none() {
                changed = true;
            }
            lp.props.push(PropPlan { row, keys, targets });
        }
        if !lp.props.is_empty() {
            layers.push(lp);
        }
    }
    Ok(PropEditPlan { changed: changed && !layers.is_empty(), layers })
}

/// `simulate`: the frames where a row would show a key, if each cel took the value of the last key at or before it.
fn simulate(layer: &Value, lists: &Lists, keys: &[Snap], splits: &[f64]) -> HashSet<u64> {
    let cels = cels_of(layer);
    let mut starts: Vec<(f64, bool)> = cels.iter().enumerate().map(|(i, c)| (start_of(c), lists[i].is_some())).collect();
    for &g in splits {
        let holder = cels.iter().position(|c| start_of(c) <= g && g < end_of(c));
        starts.push((g, holder.is_some_and(|h| lists[h].is_some())));
    }
    starts.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let at = |s: f64| flat(&keys.iter().rev().find(|k| k.frame <= s).unwrap_or(&keys[0]).value);
    let mut out = HashSet::new();
    let mut prev: Option<Vec<f64>> = None;
    for (start, listed) in starts {
        if !listed {
            prev = None;
            continue;
        }
        let v = at(start);
        if prev.as_ref().is_none_or(|p| !same(p, &v)) {
            out.insert(start.to_bits());
        }
        prev = Some(v);
    }
    out
}

// ---------------------------------------------------------------- doing it

/// `ownDrawing`: makes sure writing to this cel's symbol copies won't change another key sharing its drawing.
pub fn own_drawing(d: &mut Draft, li: usize, ci: usize) {
    let Some(drawing_id) = cels_of(&crate::doc::layers(d.doc())[li]).get(ci).map(|c| s_or_empty(c, "drawingId").to_string()) else { return };
    let uses: usize = all_layer_lists(d.doc()).iter().flat_map(|l| l.iter()).map(|l| cels_of(l).iter().filter(|c| s_or_empty(c, "drawingId") == drawing_id).count()).sum();
    let Some(src) = fl_format::packed::drawing(d.doc(), &drawing_id).filter(|x| !x.is_null()).map(fl_format::packed::Drawing::into_owned) else { return };
    if uses < 2 {
        return;
    }
    let mut copies = Vec::new();
    let nd = crate::edit_core::clone_drawing(&src, &mut copies);
    let nid = id_of(&nd).to_string();
    d.put_key(&crate::path!["drawings"], &nid, Some(nd));
    if let Some(slot) = d.at(&crate::path!["layers", li, "cels", ci, "drawingId"]) {
        *slot = Value::String(nid);
    }
}

/// `applyPropEdits`: does the plan. Gives the refs of the moved keys on their new frames.
pub fn apply_prop_edits(d: &mut Draft, plan: &PropEditPlan) -> Vec<KeyRef> {
    let mut out: Vec<KeyRef> = Vec::new();
    for lp in &plan.layers {
        let Some(li) = layer_index(d.doc(), &lp.layer_id) else { continue };
        let mut fresh: Vec<String> = Vec::new();
        let mut splits = lp.splits.clone();
        splits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for g in splits {
            let mut layer = d.doc()["layers"][li].clone();
            let mut cx = Cx::default();
            if let Some((idx, nd)) = split_cel(d.doc(), &mut layer, g, &mut cx) {
                fresh.push(id_of(&cels_of(&layer)[idx]).to_string());
                if let Some(slot) = d.at(&layer_path(li)) {
                    *slot = layer;
                }
                add_drawing(d, nd);
            }
        }
        for pp in &lp.props {
            let n = cels_of(&d.doc()["layers"][li]).len();
            for i in 0..n {
                let (start, cel_id) = {
                    let c = &cels_of(&d.doc()["layers"][li])[i];
                    (start_of(c), id_of(c).to_string())
                };
                let is_target = pp.targets.contains(&start);
                // A cut-out key only takes this row's value where a moved key lands on it; its other rows are already right.
                if fresh.contains(&cel_id) && !is_target {
                    continue;
                }
                let want = &pp.keys.iter().rev().find(|k| k.frame <= start).unwrap_or(&pp.keys[0]).value;
                let wrong = {
                    let layer = &d.doc()["layers"][li];
                    let lists = pp.row.holders(d.doc(), layer);
                    let drawing = drawing_of(d.doc(), &cels_of(layer)[i]);
                    match (&lists[i], drawing.as_deref()) {
                        (Some(l), Some(dr)) => l.iter().enumerate().any(|(j, &h)| want.get(j).is_some_and(|w| !same(&pp.row.read(dr, h), w))),
                        _ => false,
                    }
                };
                if !wrong {
                    continue;
                }
                own_drawing(d, li, i);
                let (list, mut drawing, did) = {
                    let layer = &d.doc()["layers"][li];
                    let lists = pp.row.holders(d.doc(), layer);
                    let c = &cels_of(layer)[i];
                    let did = s_or_empty(c, "drawingId").to_string();
                    (lists[i].clone().unwrap_or_default(), drawing_of(d.doc(), c).map(Drawing::into_owned), did)
                };
                let Some(dr) = drawing.as_mut() else { continue };
                for (j, &h) in list.iter().enumerate() {
                    if let Some(w) = want.get(j) {
                        pp.row.write(dr, h, w);
                    }
                }
                d.put_key(&crate::path!["drawings"], &did, drawing);
            }
            for &g in &pp.targets {
                if let Some(c) = cels_of(&d.doc()["layers"][li]).iter().find(|x| start_of(x) == g) {
                    out.push(prop_ref(&lp.layer_id, &pp.row.id(), id_of(c)));
                }
            }
        }
    }
    out
}

/// The furthest frame the keys on the plan's layers now reach (the end of each layer's last drawing).
pub fn furthest_of(doc: &Value, plan: &PropEditPlan) -> f64 {
    let mut furthest = 0f64;
    for lp in &plan.layers {
        if let Some(l) = crate::doc::find_layer(doc, Some(&lp.layer_id)) {
            if let Some(last) = cels_of(l).last() {
                furthest = furthest.max(end_of(last));
            }
        }
    }
    furthest
}
