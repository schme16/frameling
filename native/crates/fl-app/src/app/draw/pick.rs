//! What a box or a lasso picks, and picking just some of a shape's points (`src/select/scope.ts`, `withGroups` from
//! `src/tools/merge-mode.ts`). Pure functions on the drawing's shapes as plain values.
//!
//! A drag picks the whole shape (the default), or just the points inside it ("parts"), so one corner of a rectangle can be moved. The
//! first time a drag covers only part of a shape, Frameling asks which was meant (`select.vectorScope`) and remembers. Ctrl swaps it for
//! one drag.

use fl_doc::jv::{f, list, s};
use fl_doc::shape_geom::{shape_bounds, transform_shape_turning};
use fl_doc::shape_kinds::{ShapeBox, ShapeKinds};
use fl_format::types::Shape;
use fl_geom::matrix::{apply, Matrix};
use fl_geom::merge::{item, polygon_geom, shape_inside_area, shape_touches_area, Geom};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};

use super::handles::rects_intersect;
use super::shapes::with_env;

pub type Pt = (f64, f64);

/// Which points of which shapes are picked, as `sub.index` keys. A shape missing from it is picked whole.
pub type PartMap = HashMap<String, BTreeSet<String>>;

/// The way a drag picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Parts,
    Whole,
}

impl Scope {
    pub fn of(v: &str) -> Scope {
        if v == "parts" {
            Scope::Parts
        } else {
            Scope::Whole
        }
    }

    pub fn other(self) -> Scope {
        match self {
            Scope::Parts => Scope::Whole,
            Scope::Whole => Scope::Parts,
        }
    }

    /// The way a drag picks: the setting, or the other one while Ctrl is held.
    pub fn for_drag(setting: Scope, swap: bool) -> Scope {
        if swap {
            setting.other()
        } else {
            setting
        }
    }
}

/// What a drag covers: a box, or the inside of a lasso.
#[derive(Clone, Debug)]
pub enum Area {
    Box(ShapeBox),
    Lasso(Vec<Pt>),
}

fn point_in_polygon(p: Pt, poly: &[Pt]) -> bool {
    let mut inside = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.1 > p.1) != (b.1 > p.1) && p.0 < ((b.0 - a.0) * (p.1 - a.1)) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The geometry code's own view of the shapes a lasso is held against.
pub struct Lasso {
    geom: Geom,
    items: Vec<Option<fl_geom::merge::Item>>,
}

impl Area {
    /// The shapes as the geometry reads them, for a lasso (a box needs none).
    pub fn prepare(&self, shapes: &[Value]) -> Option<Lasso> {
        match self {
            Area::Box(_) => None,
            Area::Lasso(pts) => Some(Lasso { geom: polygon_geom(pts), items: shapes.iter().map(|v| serde_json::from_value::<Shape>(v.clone()).ok().map(item)).collect() }),
        }
    }

    /// The shape reaches into the area (what picking the whole shape goes by).
    fn touches(&self, doc: &Value, kinds: &ShapeKinds, i: usize, sh: &Value, lasso: Option<&Lasso>) -> bool {
        match self {
            Area::Box(r) => rects_intersect(&shape_bounds(doc, kinds, sh), r),
            Area::Lasso(_) => lasso.is_some_and(|l| l.items[i].as_ref().is_some_and(|it| with_env(|env| shape_touches_area(it, &l.geom, env)))),
        }
    }

    fn holds(&self, p: Pt) -> bool {
        match self {
            Area::Box(r) => p.0 >= r.x && p.0 <= r.x + r.w && p.1 >= r.y && p.1 <= r.y + r.h,
            Area::Lasso(pts) => point_in_polygon(p, pts),
        }
    }

    /// The whole shape is inside the area.
    fn wraps(&self, doc: &Value, kinds: &ShapeKinds, i: usize, sh: &Value, lasso: Option<&Lasso>) -> bool {
        match self {
            Area::Box(r) => {
                let b = shape_bounds(doc, kinds, sh);
                b.x >= r.x && b.y >= r.y && b.x + b.w <= r.x + r.w && b.y + b.h <= r.y + r.h
            }
            // A shape the geometry cannot read paints nothing there, so nothing of it pokes out.
            Area::Lasso(_) => lasso.is_none_or(|l| l.items[i].as_ref().is_none_or(|it| with_env(|env| shape_inside_area(it, &l.geom, env)))),
        }
    }
}

// ---------------------------------------------------------------- points of a shape

pub(super) fn key_of(sub: usize, i: usize) -> String {
    format!("{sub}.{i}")
}

/// Every point a shape can be picked by, with the key it goes under.
pub fn shape_points(sh: &Value) -> Vec<(String, f64, f64)> {
    match s(sh, "type") {
        Some("stroke") => list(sh, "points").iter().enumerate().map(|(i, p)| (key_of(0, i), f(p, "x"), f(p, "y"))).collect(),
        Some("fill" | "path") => list(sh, "paths").iter().enumerate().flat_map(|(si, sp)| list(sp, "points").iter().enumerate().map(move |(i, p)| (key_of(si, i), f(p, "x"), f(p, "y")))).collect(),
        _ => Vec::new(),
    }
}

fn has_points(sh: &Value) -> bool {
    matches!(s(sh, "type"), Some("stroke" | "fill" | "path"))
}

/// What `pick_scoped` found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScopedPick {
    /// The shapes picked.
    pub ids: Vec<String>,
    /// The shapes only partly picked, with their points. The rest of `ids` come whole.
    pub parts: PartMap,
    /// The two ways would give different answers for this drag: some shape it touches is not all inside it. When this is false there is
    /// nothing to ask, because either answer picks the same.
    pub differs: bool,
}

/// Every id in the same groups as these, so a click on one part picks up the whole group.
pub fn with_groups(shapes: &[Value], ids: &[String]) -> Vec<String> {
    let want: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let groups: HashSet<&str> = shapes.iter().filter(|v| want.contains(s(v, "id").unwrap_or(""))).filter_map(|v| s(v, "group")).filter(|g| !g.is_empty()).collect();
    shapes
        .iter()
        .filter(|v| want.contains(s(v, "id").unwrap_or("")) || (!groups.is_empty() && s(v, "group").is_some_and(|g| groups.contains(g))))
        .filter_map(|v| s(v, "id").map(String::from))
        .collect()
}

/// What a drag picks. `Whole` takes every shape the area touches (grouped ones come along). `Parts` takes the points inside it, and a
/// shape with no points of its own (text, a symbol) only when it is wholly inside. `points` is false on a merge layer.
pub fn pick_scoped(doc: &Value, kinds: &ShapeKinds, shapes: &[Value], area: &Area, scope: Scope, points: bool, rough: Option<&super::hit::HitIndex>) -> ScopedPick {
    let lasso = area.prepare(shapes);
    // A box rules shapes out by their cheap box first; only the few it is near need their exact one.
    let near = |i: usize| match (area, rough) {
        (Area::Box(r), Some(ix)) => rects_intersect(&ix.rough(i), r),
        _ => true,
    };
    let touched: Vec<usize> = (0..shapes.len()).filter(|&i| near(i) && area.touches(doc, kinds, i, &shapes[i], lasso.as_ref())).collect();
    let ids_of = |v: &[usize]| -> Vec<String> { v.iter().filter_map(|&i| s(&shapes[i], "id").map(String::from)).collect() };
    let whole_ids = with_groups(shapes, &ids_of(&touched));
    let mut parts = PartMap::new();
    let mut taken: HashSet<String> = HashSet::new();
    let mut differs = false;
    for &i in &touched {
        let sh = &shapes[i];
        let id = s(sh, "id").unwrap_or("").to_string();
        // Is all of this shape inside the area, so that either way picks all of it?
        let (complete, keys): (bool, Option<BTreeSet<String>>) = if points && has_points(sh) {
            let pts = shape_points(sh);
            let keys: BTreeSet<String> = pts.iter().filter(|p| area.holds((p.1, p.2))).map(|p| p.0.clone()).collect();
            (!pts.is_empty() && keys.len() == pts.len(), Some(keys))
        } else {
            (area.wraps(doc, kinds, i, sh, lasso.as_ref()), None)
        };
        if !complete {
            differs = true;
        }
        if scope == Scope::Parts && points {
            if complete {
                taken.insert(id);
            } else if let Some(keys) = keys.filter(|k| !k.is_empty()) {
                taken.insert(id.clone());
                parts.insert(id, keys);
            }
        }
    }
    if scope == Scope::Whole || !points {
        ScopedPick { ids: whole_ids, parts: PartMap::new(), differs }
    } else {
        ScopedPick { ids: shapes.iter().filter_map(|v| s(v, "id")).filter(|id| taken.contains(*id)).map(String::from).collect(), parts, differs }
    }
}

/// Puts new picks on top of the old (Shift+drag): the points of a shape add up, and a shape picked whole stays whole.
pub fn add_picks(base: &PartMap, base_ids: &[String], next: &PartMap) -> PartMap {
    let mut out: PartMap = base.clone();
    let whole: HashSet<&str> = base_ids.iter().filter(|id| !base.contains_key(*id)).map(String::as_str).collect();
    for (id, keys) in next {
        if whole.contains(id.as_str()) {
            continue;
        }
        out.entry(id.clone()).or_default().extend(keys.iter().cloned());
    }
    out
}

// ---------------------------------------------------------------- moving only the picked points

fn moved_point(p: &Value, m: &Matrix) -> Value {
    let q = apply(m, f(p, "x"), f(p, "y"));
    let mut out = p.clone();
    out["x"] = json!(q.0);
    out["y"] = json!(q.1);
    out
}

fn moved_handle(c: &Value, m: &Matrix) -> Value {
    let q = apply(m, f(c, "x"), f(c, "y"));
    json!({"x": q.0, "y": q.1})
}

/// A shape with only its picked points taken through the matrix. A curve's handles go with the point they hang from, so a corner you
/// move drags its own curves with it and the other end of each curve stays put.
pub fn move_points(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix, keys: &BTreeSet<String>) -> Value {
    match s(sh, "type") {
        Some("stroke") => {
            // Only some points moved, so it is not the shape that was turned any more: its axes go.
            let mut out = fl_doc::shape_geom::without_axes(sh);
            out["points"] = Value::Array(list(sh, "points").iter().enumerate().map(|(i, p)| if keys.contains(&key_of(0, i)) { moved_point(p, m) } else { p.clone() }).collect());
            out
        }
        Some("fill" | "path") => {
            let paths: Vec<Value> = list(sh, "paths")
                .iter()
                .enumerate()
                .map(|(si, sp)| {
                    let pts = list(sp, "points");
                    let n = pts.len();
                    let points: Vec<Value> = pts
                        .iter()
                        .enumerate()
                        .map(|(i, p)| {
                            let own = keys.contains(&key_of(si, i));
                            // The curve leaving the point before this one belongs to that point (stored on this one as c1).
                            let from: Option<usize> = if i == 0 { if sp.get("closed").and_then(Value::as_bool).unwrap_or(false) { n.checked_sub(1) } else { None } } else { Some(i - 1) };
                            let before = from.is_some_and(|fi| keys.contains(&key_of(si, fi)));
                            if !own && !before {
                                return p.clone();
                            }
                            let mut out = json!({"x": f(p, "x"), "y": f(p, "y")});
                            if own {
                                let q = apply(m, f(p, "x"), f(p, "y"));
                                out["x"] = json!(q.0);
                                out["y"] = json!(q.1);
                            }
                            if let Some(c1) = p.get("c1").filter(|c| !c.is_null()) {
                                out["c1"] = if before { moved_handle(c1, m) } else { c1.clone() };
                            }
                            if let Some(c2) = p.get("c2").filter(|c| !c.is_null()) {
                                out["c2"] = if own { moved_handle(c2, m) } else { c2.clone() };
                            }
                            out
                        })
                        .collect();
                    let mut o = sp.clone();
                    o["points"] = Value::Array(points);
                    o
                })
                .collect();
            let mut out = fl_doc::shape_geom::without_axes(sh);
            out["paths"] = Value::Array(paths);
            out
        }
        _ => transform_shape_turning(doc, kinds, sh, m),
    }
}

/// A shape with its picked points removed (the points of a Delete). None when nothing usable is left of it.
pub fn remove_points(sh: &Value, keys: &BTreeSet<String>) -> Option<Value> {
    match s(sh, "type") {
        Some("stroke") => {
            let points: Vec<Value> = list(sh, "points").iter().enumerate().filter(|(i, _)| !keys.contains(&key_of(0, *i))).map(|(_, p)| p.clone()).collect();
            (points.len() >= 2).then(|| {
                let mut out = fl_doc::shape_geom::without_axes(sh);
                out["points"] = Value::Array(points);
                out
            })
        }
        Some("fill" | "path") => {
            let paths: Vec<Value> = list(sh, "paths")
                .iter()
                .enumerate()
                .map(|(si, sp)| {
                    let mut o = sp.clone();
                    o["points"] = Value::Array(list(sp, "points").iter().enumerate().filter(|(i, _)| !keys.contains(&key_of(si, *i))).map(|(_, p)| p.clone()).collect());
                    o
                })
                .filter(|sp| list(sp, "points").len() >= if sp.get("closed").and_then(Value::as_bool).unwrap_or(false) { 3 } else { 2 })
                .collect();
            (!paths.is_empty()).then(|| {
                let mut out = fl_doc::shape_geom::without_axes(sh);
                out["paths"] = Value::Array(paths);
                out
            })
        }
        _ => None,
    }
}

/// The box round the picked points (or the whole shape when it is picked whole).
pub fn picked_bounds<'a>(doc: &Value, kinds: &ShapeKinds, shapes: impl IntoIterator<Item = &'a Value>, parts: &PartMap) -> Option<ShapeBox> {
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut take = |x: f64, y: f64| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    };
    for sh in shapes {
        match parts.get(s(sh, "id").unwrap_or("")) {
            None => {
                let b = shape_bounds(doc, kinds, sh);
                take(b.x, b.y);
                take(b.x + b.w, b.y + b.h);
            }
            Some(keys) => {
                for p in shape_points(sh) {
                    if keys.contains(&p.0) {
                        take(p.1, p.2);
                    }
                }
            }
        }
    }
    (x0 != f64::INFINITY).then_some(ShapeBox { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
}

/// A shape taken through the matrix the way the selection says: only its picked points, or all of it.
pub fn transform_picked(doc: &Value, kinds: &ShapeKinds, sh: &Value, m: &Matrix, parts: &PartMap) -> Value {
    match parts.get(s(sh, "id").unwrap_or("")) {
        Some(keys) => move_points(doc, kinds, sh, m, keys),
        None => {
            let out = transform_shape_turning(doc, kinds, sh, m);
            // A plain slide keeps each stroke's box (shifted), so a big move's boxes are not worked out again from the outlines.
            if m[0] == 1.0 && m[1] == 0.0 && m[2] == 0.0 && m[3] == 1.0 {
                fl_doc::shape_geom::note_slid(sh, &out, m[4], m[5]);
            }
            out
        }
    }
}
