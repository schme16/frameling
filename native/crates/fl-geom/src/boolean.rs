//! Combining shapes you have already made: Join (union), Cut out (subtract), Keep the overlap (intersect) and Punch a
//! hole (exclude) (`src/geometry/boolean.ts`). Every operand is turned into the area it covers, the operation is run on
//! those areas, and the result is written back as one path shape with the curves fitted again.

use crate::bezier::{fit_curve, rdp, sub_path, Cubic, V};
use crate::clip::Pair;
use crate::js;
use crate::merge::*;
use crate::shape_util::*;
use fl_format::types::{Id, PathPoint, PathShape, Shape, SubPath, Vec2};
use std::collections::{HashMap, HashSet};

/// What to do with the shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineOp {
    /// Union.
    Join,
    /// Subtract.
    Cut,
    /// Intersect.
    Overlap,
    /// Exclude.
    Punch,
}

/// Whose colours and outline the result wears when shapes of different looks go in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LookFrom {
    /// The lowest shape.
    Bottom,
    /// The highest shape.
    Top,
}

/// Every operation, in the order the menus show them.
pub const COMBINE_OPS: [CombineOp; 4] = [CombineOp::Join, CombineOp::Cut, CombineOp::Overlap, CombineOp::Punch];

impl CombineOp {
    /// The word the document uses.
    pub fn key(self) -> &'static str {
        match self {
            CombineOp::Join => "join",
            CombineOp::Cut => "cut",
            CombineOp::Overlap => "overlap",
            CombineOp::Punch => "punch",
        }
    }
    /// Plain words first, the industry term second: (label, term, did).
    pub fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            CombineOp::Join => ("Join", "union", "Joined"),
            CombineOp::Cut => ("Cut out", "subtract", "Cut out"),
            CombineOp::Overlap => ("Keep the overlap", "intersect", "Kept the overlap of"),
            CombineOp::Punch => ("Punch a hole", "exclude", "Punched a hole through"),
        }
    }
}

/// Pieces smaller than this (square document pixels) are slivers, not shapes.
const MIN: f64 = 0.75;
/// Closed outlines are simplified this much before fitting.
const FLAT: f64 = 0.02;
/// How far (document pixels) a fitted curve may stray from the clipped outline.
const FIT: f64 = 0.12;
/// A turn sharper than this many degrees is a corner and stays sharp.
const CORNER: f64 = 38.0;
/// An edge longer than this (document pixels) is a straight side, not a piece of a flattened curve.
const LONG: f64 = 3.2;

/// Shapes that can be combined: lines, fills and outlined shapes.
pub fn combinable(s: &Shape) -> bool {
    matches!(s, Shape::Stroke(_) | Shape::Fill(_) | Shape::Path(_))
}

// ---------------------------------------------------------------- the area a shape covers

/// What a shape covers when it is combined. A fill is its area and a brush line its outline. A path is its inside, except
/// an open line, which has no inside, so it is the strip it draws.
pub fn cover_of(it: &Item, env: &mut Env) -> Geom {
    match &it.shape {
        Shape::Fill(_) | Shape::Stroke(_) => shape_parts(it, env).first().map(|p| p.geom.clone()).unwrap_or_default(),
        Shape::Path(s) => {
            let closed_all = truthy_str(s.fill.as_deref());
            let inside: Vec<SubPath> = s.paths.iter().filter(|sp| (closed_all || sp.closed) && crate::bezier::sp_points(sp).len() >= 3).cloned().collect();
            let mut parts: Vec<Geom> = Vec::new();
            let a = area_of_paths(&inside, true);
            if !a.is_empty() {
                parts.push(a);
            }
            if let Some(st) = s.stroke.as_ref().filter(|st| !closed_all && st.width > 0.0) {
                for sp in &s.paths {
                    if sp.closed || crate::bezier::sp_points(sp).len() < 2 {
                        continue;
                    }
                    let g = line_area(&flatten_ring_as(sp, false), false, st.width, &st.join, &st.cap);
                    if !g.is_empty() {
                        parts.push(g);
                    }
                }
            }
            if parts.is_empty() {
                return Vec::new();
            }
            if parts.len() == 1 {
                parts.remove(0)
            } else {
                union(&parts[0], &parts[1..]).unwrap_or_else(|| parts[0].clone())
            }
        }
        _ => Vec::new(),
    }
}

// ---------------------------------------------------------------- polygons back to a path with curves

fn sub(a: V, b: V) -> V {
    V { x: a.x - b.x, y: a.y - b.y }
}
fn unit(a: V) -> V {
    let l = js::hypot(a.x, a.y);
    if l < 1e-12 { V { x: 0.0, y: 0.0 } } else { V { x: a.x / l, y: a.y / l } }
}
fn turn_deg(a: V, b: V, c: V) -> f64 {
    let u = sub(b, a);
    let v = sub(c, b);
    let lu = js::hypot(u.x, u.y);
    let lv = js::hypot(v.x, v.y);
    if lu < 1e-9 || lv < 1e-9 {
        return 0.0;
    }
    js::max(-1.0, js::min(1.0, (u.x * v.x + u.y * v.y) / (lu * lv))).acos() * (180.0 / std::f64::consts::PI)
}

/// A clipped outline (a closed ring of points) as a subpath with the curves put back: runs of short edges are fitted
/// with beziers, long edges stay straight, and sharp turns stay sharp. None when the ring is too small to be a shape.
pub fn ring_to_sub_path(ring: &[Pair], fit: Option<f64>, flat: Option<f64>) -> Option<SubPath> {
    let fit = fit.unwrap_or(FIT);
    let flat = flat.unwrap_or(FLAT);
    let mut p: Vec<V> = Vec::new();
    for &[x, y] in ring {
        if p.last().is_none_or(|l| (l.x - x).abs() > 1e-9 || (l.y - y).abs() > 1e-9) {
            p.push(V { x, y });
        }
    }
    while p.len() > 1 && (p[0].x - p[p.len() - 1].x).abs() < 1e-9 && (p[0].y - p[p.len() - 1].y).abs() < 1e-9 {
        p.pop();
    }
    if p.len() < 3 {
        return None;
    }
    // Closed simplify: run it round the loop and drop the repeated start.
    let mut looped = p.clone();
    looped.push(p[0]);
    let mut closed = rdp(&looped, flat);
    closed.pop();
    let p = closed;
    let n = p.len();
    if n < 3 {
        return None;
    }

    let at = |i: i64| p[(((i % n as i64) + n as i64) % n as i64) as usize];
    let edge = |i: i64| js::hypot(at(i + 1).x - at(i).x, at(i + 1).y - at(i).y);
    let mut knot = vec![false; n];
    let mut sharp = vec![false; n];
    for i in 0..n {
        let ii = i as i64;
        let t = turn_deg(at(ii - 1), at(ii), at(ii + 1));
        if t >= CORNER {
            knot[i] = true;
            sharp[i] = true;
        }
        if edge(ii) > LONG {
            knot[i] = true;
            knot[(i + 1) % n] = true;
        }
    }
    let mut knots: Vec<usize> = knot.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect();
    // A smooth loop with no sharp turns or straight sides: cut it in two places, opposite each other.
    if knots.is_empty() {
        knots = vec![0, n / 2];
    } else if knots.len() == 1 {
        knots.push((knots[0] + n / 2) % n);
    }

    // Each piece, and whether it is the plain straight one made by hand (the same point object three times over in the
    // TypeScript, which is how it tells a straight side from a fitted curve).
    let mut segs: Vec<(Cubic, bool)> = Vec::new();
    for k in 0..knots.len() {
        let a = knots[k];
        let b = knots[(k + 1) % knots.len()];
        let rem = (b as i64 - a as i64 + n as i64) % n as i64;
        let count = (if rem == 0 { n as i64 } else { rem }) + 1;
        let run: Vec<V> = (0..count).map(|j| at(a as i64 + j)).collect();
        if run.len() == 2 {
            segs.push(([run[0], run[0], run[1], run[1]], true));
            continue;
        }
        // Tangents run along the curve; a smooth knot uses the line through its neighbours so the two sides agree.
        let (ai, bi) = (a as i64, b as i64);
        let t1 = if sharp[a] { unit(sub(run[1], run[0])) } else { unit(sub(at(ai + 1), at(ai - 1))) };
        let t2 = if sharp[b] { unit(sub(run[run.len() - 2], run[run.len() - 1])) } else { unit(sub(at(bi - 1), at(bi + 1))) };
        let fitted = fit_curve(&run, fit, t1, t2);
        if !fitted.is_empty() {
            segs.extend(fitted.into_iter().map(|c| (c, false)));
        } else {
            let last = run[run.len() - 1];
            segs.push(([run[0], run[0], last, last], true));
        }
    }
    if segs.is_empty() {
        return None;
    }

    let mut pts: Vec<PathPoint> = vec![crate::bezier::path_point(segs[0].0[0].x, segs[0].0[0].y)];
    let count = segs.len();
    for (i, (c, straight)) in segs.iter().enumerate() {
        let last = i == count - 1;
        let mut target = if last { pts[0].clone() } else { crate::bezier::path_point(c[3].x, c[3].y) };
        if !straight {
            target.c1 = Some(Vec2 { x: c[1].x, y: c[1].y, rest: Default::default() });
            target.c2 = Some(Vec2 { x: c[2].x, y: c[2].y, rest: Default::default() });
        }
        if last {
            // The TypeScript hands the same object back as the first point, so the closing curve lands on it.
            pts[0] = target;
        } else {
            pts.push(target);
        }
    }
    Some(sub_path(pts, true))
}

/// What [`geom_to_sub_paths`] may be told.
#[derive(Debug, Clone, Copy, Default)]
pub struct SubPathOptions {
    /// Pieces smaller than this are left out.
    pub min_area: Option<f64>,
    /// How far curves may stray.
    pub fit: Option<f64>,
    /// How much the outline is simplified first.
    pub flat: Option<f64>,
}

/// The subpaths of a geometry: every outline and every hole, as curves. Slivers are left out.
pub fn geom_to_sub_paths(g: &Geom, opts: &SubPathOptions) -> Vec<SubPath> {
    let min = opts.min_area.unwrap_or(MIN);
    let mut out: Vec<SubPath> = Vec::new();
    for poly in g {
        if poly.is_empty() || ring_area(&poly[0]).abs() < min {
            continue;
        }
        for ring in poly {
            if ring.len() < 4 || ring_area(ring).abs() < min {
                continue;
            }
            if let Some(sp) = ring_to_sub_path(ring, opts.fit, opts.flat) {
                out.push(sp);
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the look of the result

/// Makes the result: `look`'s colours and outline, wearing `paths`. Keeps its id, lineage and extras; leaves its group.
pub fn wear_look(look: &Shape, paths: Vec<SubPath>) -> PathShape {
    let mut out = PathShape { id: String::new(), origin: None, group: None, ext: None, repeat: None, effects: None, paths, fill: None, stroke: None, opacity: 1.0, fill_gradient: None, stroke_gradient: None, rest: Default::default() };
    match look {
        Shape::Path(l) => {
            let has_inside = truthy_str(l.fill.as_deref()) || l.paths.iter().any(|sp| sp.closed);
            out.id = l.id.clone();
            out.opacity = l.opacity;
            if has_inside {
                out.fill = l.fill.clone();
                out.stroke = l.stroke.clone();
                out.fill_gradient = l.fill_gradient.clone();
                out.stroke_gradient = l.stroke_gradient.clone();
            } else {
                // An open line has no inside: the strip it drew becomes a filled shape in the line's colour.
                out.fill = Some(l.stroke.as_ref().map(|s| s.color.clone()).unwrap_or_else(|| "#000000".to_string()));
                out.stroke = None;
                out.fill_gradient = l.stroke_gradient.clone();
            }
        }
        Shape::Fill(l) => {
            out.id = l.id.clone();
            out.opacity = l.opacity;
            out.fill = Some(l.color.clone());
            out.fill_gradient = l.gradient.clone();
        }
        Shape::Stroke(l) => {
            out.id = l.id.clone();
            out.opacity = l.opacity;
            out.fill = Some(l.color.clone());
        }
        other => {
            out.id = shape_id(other).to_string();
        }
    }
    if let Some(o) = shape_origin(look).filter(|o| !o.is_empty()) {
        out.origin = Some(o.clone());
    }
    if let Some(e) = shape_ext(look) {
        out.ext = Some(e.clone());
    }
    // The effects are part of the look: the result wears them like it wears the colours.
    if has_effects(look) {
        out.effects = clone_effects(shape_effects(look));
    }
    out
}

fn same_look(a: &Shape, b: &Shape) -> bool {
    // Effects are part of the look too.
    let fx = |x: &Shape| -> String {
        let v: Vec<serde_json::Value> = shape_effects(x).map(|l| l.iter().map(|e| serde_json::json!([e.kind.as_str(), e.on != Some(false), e.values])).collect()).unwrap_or_default();
        serde_json::to_string(&v).unwrap()
    };
    if fx(a) != fx(b) {
        return false;
    }
    let key = |s: &Shape| -> String {
        let v = match s {
            Shape::Path(s) => serde_json::json!([s.fill, s.fill_gradient, s.stroke, s.stroke_gradient, s.opacity]),
            Shape::Fill(s) => serde_json::json!([s.color, s.gradient, s.opacity]),
            Shape::Stroke(s) => serde_json::json!([s.color, s.opacity]),
            other => serde_json::json!(match other {
                Shape::Instance(_) => "instance",
                Shape::Text(_) => "text",
                _ => "particles",
            }),
        };
        serde_json::to_string(&v).unwrap()
    };
    key(a) == key(b)
}

/// Do the shapes that would go in disagree about colour or outline, so that choosing whose to keep matters?
pub fn looks_differ(shapes: &[Item], ids: &HashSet<Id>) -> bool {
    let picked: Vec<&Item> = shapes.iter().filter(|s| ids.contains(shape_id(&s.shape)) && combinable(&s.shape)).collect();
    match picked.first() {
        Some(first) => picked.iter().any(|s| !same_look(&s.shape, &first.shape)),
        None => false,
    }
}

// ---------------------------------------------------------------- the operation

/// Why nothing sensible could be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombineProblem {
    /// Fewer than two shapes.
    Few,
    /// They do not touch.
    Apart,
    /// Nothing would be left.
    NothingLeft,
}

impl CombineProblem {
    /// The word the document uses.
    pub fn key(self) -> &'static str {
        match self {
            CombineProblem::Few => "few",
            CombineProblem::Apart => "apart",
            CombineProblem::NothingLeft => "nothing-left",
        }
    }
}

/// What combining gives back.
pub struct CombineResult {
    /// The new shape list.
    pub shapes: Vec<Item>,
    /// Ids to leave selected afterwards.
    pub ids: Vec<Id>,
    /// How many shapes went in.
    pub used: usize,
    /// How many were left out (symbols, text, particles).
    pub skipped: usize,
}

struct Operand {
    /// Members in drawing order (back to front). A group is one operand.
    members: Vec<Item>,
    cover: Geom,
}

/// The selected shapes as operands, back to front: a group counts once, however many shapes it has.
fn operands_of(shapes: &[Item], ids: &HashSet<Id>, env: &mut Env) -> (Vec<Operand>, usize) {
    let mut by_group: HashMap<Id, usize> = HashMap::new();
    let mut list: Vec<Operand> = Vec::new();
    let mut skipped = 0;
    for s in shapes {
        if !ids.contains(shape_id(&s.shape)) {
            continue;
        }
        if !combinable(&s.shape) {
            skipped += 1;
            continue;
        }
        let cover = cover_of(s, env);
        let g = shape_group(&s.shape).filter(|g| !g.is_empty());
        if let Some(&at) = g.and_then(|g| by_group.get(g)) {
            let found = &mut list[at];
            found.members.push(s.clone());
            found.cover = union(&found.cover, &[cover]).unwrap_or_else(|| found.cover.clone());
            continue;
        }
        if let Some(g) = g {
            by_group.insert(g.clone(), list.len());
        }
        list.push(Operand { members: vec![s.clone()], cover });
    }
    (list.into_iter().filter(|o| !o.cover.is_empty()).collect(), skipped)
}

/// Runs `op` on the selected shapes of a drawing's shape list.
///
/// Join, Keep the overlap and Punch a hole make one shape from everything that goes in. It wears the look of the bottom
/// shape, or the top one with `look: Top`, and takes its place in the stack. Cut out is different: the top shape is the
/// cutter and goes, and every shape under it keeps its own colours and outline with the cutter's area taken out.
pub fn combine_shapes(shapes: &[Item], ids: &HashSet<Id>, op: CombineOp, look: LookFrom, env: &mut Env) -> Result<CombineResult, CombineProblem> {
    let (list, skipped) = operands_of(shapes, ids, env);
    if list.len() < 2 {
        return Err(CombineProblem::Few);
    }
    if op == CombineOp::Cut {
        return cut_out_op(shapes, &list, skipped, env);
    }

    let areas: Vec<&Geom> = list.iter().map(|o| &o.cover).collect();
    let rest: Vec<Geom> = areas[1..].iter().map(|g| (*g).clone()).collect();
    let result = match op {
        CombineOp::Join => union(areas[0], &rest),
        CombineOp::Overlap => intersection(areas[0], &rest),
        _ => xor(areas[0], &rest),
    };
    let Some(result) = result else { return Err(CombineProblem::NothingLeft) };
    if op == CombineOp::Overlap && geom_area(&result) < MIN {
        return Err(CombineProblem::Apart);
    }
    let paths = geom_to_sub_paths(&result, &SubPathOptions::default());
    if paths.is_empty() {
        return Err(CombineProblem::NothingLeft);
    }

    let look_op = if look == LookFrom::Top { &list[list.len() - 1] } else { &list[0] };
    let look_shape = if look == LookFrom::Top { &look_op.members[look_op.members.len() - 1] } else { &look_op.members[0] };
    let made = wear_look(&look_shape.shape, paths);
    let made_id = made.id.clone();
    let made_item = item(Shape::Path(made));
    let gone: HashSet<&str> = list.iter().flat_map(|o| o.members.iter().map(|m| shape_id(&m.shape))).collect();
    let mut out: Vec<Item> = Vec::new();
    for s in shapes {
        if shape_id(&s.shape) == shape_id(&look_shape.shape) {
            out.push(made_item.clone());
        } else if !gone.contains(shape_id(&s.shape)) {
            out.push(s.clone());
        }
    }
    Ok(CombineResult { shapes: out, ids: vec![made_id], used: gone.len(), skipped })
}

fn cut_out_op(shapes: &[Item], list: &[Operand], skipped: usize, env: &mut Env) -> Result<CombineResult, CombineProblem> {
    let cutter = &list[list.len() - 1];
    let below = &list[..list.len() - 1];
    // Some(item) replaces the shape, None takes it away.
    let mut replaced: HashMap<Id, Option<Item>> = HashMap::new();
    let mut ids: Vec<Id> = Vec::new();
    let mut touched = 0;
    for o in below {
        for m in &o.members {
            let mine = cover_of(m, env);
            let hit = if mine.is_empty() { None } else { intersection(&mine, &[cutter.cover.clone()]) };
            if hit.as_ref().is_none_or(|h| geom_area(h) < MIN / 4.0) {
                ids.push(shape_id(&m.shape).to_string());
                continue;
            }
            touched += 1;
            let Some(left) = difference(&mine, &[cutter.cover.clone()]) else {
                ids.push(shape_id(&m.shape).to_string());
                continue;
            };
            let paths = geom_to_sub_paths(&left, &SubPathOptions::default());
            if paths.is_empty() {
                replaced.insert(shape_id(&m.shape).to_string(), None);
                continue;
            }
            let made = item(Shape::Path(wear_look(&m.shape, paths)));
            ids.push(shape_id(&made.shape).to_string());
            replaced.insert(shape_id(&m.shape).to_string(), Some(made));
        }
    }
    if touched == 0 {
        return Err(CombineProblem::Apart);
    }
    let gone: HashSet<&str> = cutter.members.iter().map(|m| shape_id(&m.shape)).collect();
    let mut out: Vec<Item> = Vec::new();
    for s in shapes {
        let id = shape_id(&s.shape);
        if gone.contains(id) {
            continue;
        }
        match replaced.get(id) {
            Some(Some(r)) => out.push(r.clone()),
            Some(None) => {}
            None => out.push(s.clone()),
        }
    }
    if ids.is_empty() {
        return Err(CombineProblem::NothingLeft);
    }
    let used = below.iter().map(|o| o.members.len()).sum::<usize>() + cutter.members.len();
    Ok(CombineResult { shapes: out, ids, used, skipped })
}

