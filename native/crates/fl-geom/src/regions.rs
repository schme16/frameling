//! The Shape builder's maths: cut a set of overlapping shapes into the separate regions they make, find the region under
//! a point, and build a new set of shapes from the regions a drag crossed (`src/geometry/regions.ts`). It adds no clipping
//! of its own: every area comes from the same calls Join and Cut out use.

use crate::boolean::{combinable, cover_of, geom_to_sub_paths, looks_differ, wear_look, SubPathOptions};
use crate::js;
use crate::merge::*;
use crate::shape_util::*;
use fl_format::types::{Id, Shape};
use std::collections::{HashMap, HashSet};

/// Whose colours and outline the joined shape wears: the region you started the drag in, or the lowest shape in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildLook {
    /// The region you started in.
    Dragged,
    /// The lowest shape.
    Bottom,
}

/// More shapes than this and the regions stop being worth working out one by one: pick fewer first.
pub const MAX_SHAPES: usize = 40;
const MIN: f64 = 0.75;

/// One separate piece with one set of shapes over it.
#[derive(Debug, Clone)]
pub struct Region {
    /// Its place in the arrangement's list, and what a plan refers to it by.
    pub id: usize,
    /// The shapes (indices into `shapes`, back to front) that cover it. The last one is the one you see.
    pub members: Vec<usize>,
    /// One polygon, with its holes.
    pub geom: Geom,
    /// The box round it.
    pub bbox: BBox,
    /// Its area.
    pub area: f64,
}

/// The shapes that went in, and the regions they make.
pub struct Arrangement {
    /// The shapes that went in, back to front.
    pub shapes: Vec<Item>,
    /// The regions.
    pub regions: Vec<Region>,
}

fn boxes_touch(a: &BBox, b: &BBox) -> bool {
    a.x0 <= b.x1 && b.x0 <= a.x1 && a.y0 <= b.y1 && b.y0 <= a.y1
}

#[derive(Clone)]
struct Cell {
    members: Vec<usize>,
    geom: Geom,
    bbox: BBox,
}

fn cell_of(members: Vec<usize>, geom: Geom) -> Option<Cell> {
    let bbox = geom_box(&geom)?;
    if geom_area(&geom) >= MIN { Some(Cell { members, geom, bbox }) } else { None }
}

/// The regions a set of shapes makes between them. Shapes that cannot be combined are left out, and so are any past
/// [`MAX_SHAPES`].
pub fn build_regions(shapes: &[Item], env: &mut Env) -> Arrangement {
    let kept: Vec<Item> = shapes.iter().filter(|s| combinable(&s.shape)).take(MAX_SHAPES).cloned().collect();
    let mut cells: Vec<Cell> = Vec::new();
    for (i, s) in kept.iter().enumerate() {
        let cover = cover_of(s, env);
        let Some(cb) = geom_box(&cover) else { continue };
        let mut next: Vec<Cell> = Vec::new();
        let mut inside: Vec<Geom> = Vec::new();
        for c in &cells {
            if !boxes_touch(&c.bbox, &cb) {
                next.push(c.clone());
                continue;
            }
            let hit = intersection(&c.geom, &[cover.clone()]);
            let in_part = hit.filter(|h| !h.is_empty()).and_then(|h| {
                let mut m = c.members.clone();
                m.push(i);
                cell_of(m, h)
            });
            let out = if in_part.is_some() { difference(&c.geom, &[cover.clone()]) } else { Some(c.geom.clone()) };
            let had_in_part = in_part.is_some();
            if let Some(ip) = in_part {
                inside.push(ip.geom.clone());
                next.push(ip);
            }
            if let Some(out) = out.filter(|o| !o.is_empty()) {
                let rest = if had_in_part { cell_of(c.members.clone(), out) } else { Some(c.clone()) };
                if let Some(r) = rest {
                    next.push(r);
                }
            }
        }
        // What the new shape covers that no earlier shape did.
        let fresh = if inside.is_empty() { Some(cover.clone()) } else { difference(&cover, &inside) };
        let own = fresh.filter(|f| !f.is_empty()).and_then(|f| cell_of(vec![i], f));
        if let Some(o) = own {
            next.push(o);
        }
        cells = next;
    }
    // One region per separate piece, in a steady order (top to bottom, then left to right) so ids don't jump about.
    let mut regions: Vec<Region> = Vec::new();
    for c in &cells {
        for poly in &c.geom {
            let geom: Geom = vec![poly.clone()];
            let area = geom_area(&geom);
            if let Some(bbox) = geom_box(&geom) {
                if area >= MIN {
                    regions.push(Region { id: 0, members: c.members.clone(), geom, bbox, area });
                }
            }
        }
    }
    regions.sort_by(|a, b| {
        let d1 = a.bbox.y0 - b.bbox.y0;
        if d1 != 0.0 {
            return d1.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal);
        }
        let d2 = a.bbox.x0 - b.bbox.x0;
        if d2 != 0.0 {
            return d2.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal);
        }
        (a.area - b.area).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    for (i, r) in regions.iter_mut().enumerate() {
        r.id = i;
    }
    Arrangement { shapes: kept, regions }
}

// ---------------------------------------------------------------- what is under a point

/// Is the point inside the polygon's outline and outside all its holes?
pub fn point_in_geom(g: &Geom, x: f64, y: f64) -> bool {
    let in_ring = |ring: &[[f64; 2]]| {
        let mut hit = false;
        if ring.is_empty() {
            return hit;
        }
        let mut j = ring.len() - 1;
        for i in 0..ring.len() {
            let [xi, yi] = ring[i];
            let [xj, yj] = ring[j];
            if (yi > y) != (yj > y) && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi {
                hit = !hit;
            }
            j = i;
        }
        hit
    };
    for poly in g {
        if !poly.is_empty() && in_ring(&poly[0]) && !poly[1..].iter().any(|r| in_ring(r)) {
            return true;
        }
    }
    false
}

/// The region at a point, or None. `near` is the region the last point was in: tried first.
pub fn region_at(a: &Arrangement, x: f64, y: f64, near: Option<usize>) -> Option<usize> {
    let try_one = |r: Option<&Region>| r.filter(|r| x >= r.bbox.x0 && x <= r.bbox.x1 && y >= r.bbox.y0 && y <= r.bbox.y1 && point_in_geom(&r.geom, x, y)).map(|r| r.id);
    if let Some(first) = near.and_then(|n| try_one(a.regions.get(n))) {
        return Some(first);
    }
    a.regions.iter().find_map(|r| try_one(Some(r)))
}

/// Points along a move from a to b, about `step` apart, so a quick drag can't skip over a thin region. Ends at b.
pub fn along(a: (f64, f64), b: (f64, f64), step: f64, cap: usize) -> Vec<(f64, f64)> {
    let d = js::hypot(b.0 - a.0, b.1 - a.1);
    let n = js::max(1.0, js::min(cap as f64, (d / js::max(step, 0.01)).ceil())) as usize;
    (1..=n).map(|i| (a.0 + ((b.0 - a.0) * i as f64) / n as f64, a.1 + ((b.1 - a.1) * i as f64) / n as f64)).collect()
}

// ---------------------------------------------------------------- which shapes to work on

/// With nothing picked, the shapes to cut into regions for a point: whatever is under it, and then whatever those touch
/// (by their boxes, which is quick), and so on outward, up to [`MAX_SHAPES`]. Back to front, as they are in the drawing.
pub fn cluster_at(shapes: &[Item], x: f64, y: f64, env: &mut Env) -> Vec<Item> {
    let mut cand: Vec<(Item, BBox)> = Vec::new();
    for s in shapes.iter().filter(|s| combinable(&s.shape)) {
        if let Some(b) = shape_box(s, env) {
            cand.push((s.clone(), b));
        }
    }
    let mut seeds: Vec<usize> = Vec::new();
    for (k, (s, b)) in cand.iter().enumerate() {
        if x >= b.x0 && x <= b.x1 && y >= b.y0 && y <= b.y1 && point_in_geom(&cover_of(s, env), x, y) {
            seeds.push(k);
        }
    }
    if seeds.is_empty() {
        return Vec::new();
    }
    let mut chosen: HashSet<String> = seeds.iter().map(|&k| shape_id(&cand[k].0.shape).to_string()).collect();
    let mut frontier = seeds;
    while !frontier.is_empty() && chosen.len() < MAX_SHAPES {
        let mut next: Vec<usize> = Vec::new();
        for (k, (s, b)) in cand.iter().enumerate() {
            if chosen.contains(shape_id(&s.shape)) || chosen.len() >= MAX_SHAPES {
                continue;
            }
            if frontier.iter().any(|&f| boxes_touch(&cand[f].1, b)) {
                chosen.insert(shape_id(&s.shape).to_string());
                next.push(k);
            }
        }
        frontier = next;
    }
    cand.into_iter().filter(|(s, _)| chosen.contains(shape_id(&s.shape))).map(|(s, _)| s).collect()
}

// ---------------------------------------------------------------- building from a drag

/// What the drag decided.
#[derive(Debug, Clone, Default)]
pub struct BuildPlan {
    /// Regions to make into one shape, in the order the drag crossed them.
    pub join: Vec<usize>,
    /// Regions to take away.
    pub remove: Vec<usize>,
}

/// What building gives back.
pub struct BuildResult {
    /// The new list.
    pub shapes: Vec<Item>,
    /// The joined shape, when there was one.
    pub made: Option<Id>,
    /// What to leave selected afterwards.
    pub ids: Vec<Id>,
    /// How many regions went into the joined shape.
    pub joined: usize,
    /// How many were taken away.
    pub removed: usize,
}

fn top_of<'a>(a: &'a Arrangement, r: &Region) -> &'a Item {
    &a.shapes[r.members[r.members.len() - 1]]
}

/// The shape whose colours and outline the joined regions wear.
pub fn look_for<'a>(a: &'a Arrangement, join: &[usize], look: BuildLook) -> &'a Item {
    let rs: Vec<&Region> = join.iter().map(|&id| &a.regions[id]).collect();
    if look == BuildLook::Dragged {
        return top_of(a, rs[0]);
    }
    let mut low = usize::MAX;
    for r in &rs {
        low = low.min(r.members[0]);
    }
    &a.shapes[low]
}

/// Would "the one you dragged from" and "the lowest shape" give the joined shape different colours? Only then is it worth asking.
pub fn look_matters(a: &Arrangement, join: &[usize]) -> bool {
    if join.len() < 2 {
        return false;
    }
    let one = look_for(a, join, BuildLook::Dragged);
    let other = look_for(a, join, BuildLook::Bottom);
    let (i1, i2) = (shape_id(&one.shape), shape_id(&other.shape));
    i1 != i2 && looks_differ(&[one.clone(), other.clone()], &[i1.to_string(), i2.to_string()].into_iter().collect())
}

/// True when the plan would leave the drawing as it is: a single region that is a whole shape already, being joined.
pub fn plans_nothing(a: &Arrangement, plan: &BuildPlan) -> bool {
    if !plan.remove.is_empty() {
        return false;
    }
    if plan.join.len() != 1 {
        return plan.join.is_empty();
    }
    let Some(r) = a.regions.get(plan.join[0]) else { return false };
    r.members.len() == 1 && a.regions.iter().filter(|x| x.members.contains(&r.members[0])).count() == 1
}

/// Looks the plan up in the shape list and makes the new one: the joined shape, the other regions as shapes of their own,
/// the removed ones gone. `new_id` makes ids for pieces that can't keep one.
pub fn apply_build(shapes: &[Item], a: &Arrangement, plan: &BuildPlan, look: BuildLook, new_id: &mut dyn FnMut() -> Id) -> Option<BuildResult> {
    let mut join: Vec<usize> = Vec::new();
    for &id in &plan.join {
        if a.regions.get(id).is_some() && !join.contains(&id) {
            join.push(id);
        }
    }
    let mut remove: Vec<usize> = Vec::new();
    for &id in &plan.remove {
        if a.regions.get(id).is_some() && !join.contains(&id) && !remove.contains(&id) {
            remove.push(id);
        }
    }
    if join.is_empty() && remove.is_empty() {
        return None;
    }
    if plans_nothing(a, &BuildPlan { join: join.clone(), remove: remove.clone() }) {
        return None;
    }

    let touched: HashSet<usize> = join.iter().chain(remove.iter()).copied().collect();
    // A shape that overlaps nothing and isn't touched stays exactly as it was, not rebuilt as a path.
    let mut regions_of: HashMap<usize, Vec<&Region>> = HashMap::new();
    for r in &a.regions {
        for &m in &r.members {
            regions_of.entry(m).or_default().push(r);
        }
    }
    let mut alone: HashSet<usize> = HashSet::new();
    for i in 0..a.shapes.len() {
        let rs = regions_of.get(&i).map(|v| v.as_slice()).unwrap_or(&[]);
        if !rs.is_empty() && rs.iter().all(|r| r.members.len() == 1 && !touched.contains(&r.id)) {
            alone.insert(i);
        }
    }

    let mut used: HashSet<Id> = HashSet::new();
    let mut take = |preferred: &str, new_id: &mut dyn FnMut() -> Id| -> Id {
        if !used.contains(preferred) {
            used.insert(preferred.to_string());
            return preferred.to_string();
        }
        let id = new_id();
        used.insert(id.clone());
        id
    };
    let mut emit: HashMap<usize, Vec<Item>> = HashMap::new();
    let mut pieces: Vec<Id> = Vec::new();

    let mut made: Option<Id> = None;
    if join.len() > 1 {
        let rs: Vec<&Region> = join.iter().map(|&id| &a.regions[id]).collect();
        let rest: Vec<Geom> = rs[1..].iter().map(|r| r.geom.clone()).collect();
        let merged = union(&rs[0].geom, &rest);
        let Some(merged) = merged.filter(|m| !m.is_empty()) else { return None };
        let paths = geom_to_sub_paths(&merged, &SubPathOptions::default());
        if paths.is_empty() {
            return None;
        }
        let from = look_for(a, &join, look);
        let mut shape = wear_look(&from.shape, paths);
        shape.id = take(&shape.id.clone(), new_id);
        shape.group = None;
        made = Some(shape.id.clone());
        pieces.push(shape.id.clone());
        let at = rs.iter().map(|r| r.members[r.members.len() - 1]).max().unwrap();
        emit.entry(at).or_default().push(item(Shape::Path(shape)));
    }
    for r in &a.regions {
        if remove.contains(&r.id) || (join.len() > 1 && join.contains(&r.id)) {
            continue;
        }
        let top = r.members[r.members.len() - 1];
        if r.members.len() == 1 && alone.contains(&top) {
            continue;
        }
        let paths = geom_to_sub_paths(&r.geom, &SubPathOptions::default());
        if paths.is_empty() {
            continue;
        }
        let mut s = wear_look(&top_of(a, r).shape, paths);
        s.id = take(&s.id.clone(), new_id);
        s.group = None;
        if join.len() == 1 && join[0] == r.id {
            made = Some(s.id.clone());
        }
        pieces.push(s.id.clone());
        emit.entry(top).or_default().push(item(Shape::Path(s)));
    }

    let mut in_set: HashMap<&str, usize> = HashMap::new();
    for (i, s) in a.shapes.iter().enumerate() {
        in_set.insert(shape_id(&s.shape), i);
    }
    let mut out: Vec<Item> = Vec::new();
    for s in shapes {
        match in_set.get(shape_id(&s.shape)) {
            None => out.push(s.clone()),
            Some(i) if alone.contains(i) => out.push(s.clone()),
            Some(i) => {
                if let Some(list) = emit.get(i) {
                    out.extend(list.iter().cloned());
                }
            }
        }
    }
    let ids = match &made {
        Some(m) => vec![m.clone()],
        None => pieces,
    };
    Some(BuildResult { shapes: out, made, ids, joined: join.len(), removed: remove.len() })
}
